// SPDX-License-Identifier: MIT
//! External communication and credential state are independent of model discovery.
//! Only the native command surface can grant network access for the current goal.
use super::*;
use crate::library::Model;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
};

pub fn approve(app: &tauri::AppHandle, title: &str, detail: &str, stop: &AtomicBool) -> Result<()> {
    let focus = crate::windows::focus::acquire(stop)?;
    approve_leased(&focus, app, title, detail, stop)
}

/// Keep the same guard while an approved foreground action runs. Other
/// callers use approve() and release their modal guard before background work.
pub(crate) fn approve_leased(
    _focus: &crate::windows::focus::Lease,
    app: &tauri::AppHandle,
    title: &str,
    detail: &str,
    stop: &AtomicBool,
) -> Result<()> {
    if stop.load(Ordering::SeqCst) || detail.contains('\0') || detail.encode_utf16().count() > 3600
    {
        return Err("Approval unavailable. Shorten the action and review again.".into());
    }
    let window = app
        .get_webview_window("main")
        .ok_or("No SwarmOS window for approval.")?;
    let owner = window.hwnd().map_err(|_| "No approval window.")?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let message = wide(detail);
    let caption = wide(&format!("SwarmOS · {title}"));
    // Native modal owner, explicit Yes required. Enter/Escape never accept.
    let choice = unsafe {
        MessageBoxW(
            owner.0,
            message.as_ptr(),
            caption.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    };
    if choice != IDYES || stop.load(Ordering::SeqCst) {
        return Err("Approval declined or interrupted.".into());
    }
    Ok(())
}

pub fn confirm_model(
    app: &tauri::AppHandle,
    model: &Model,
    purpose: &str,
    limit: usize,
    stop: &AtomicBool,
) -> Result<()> {
    if crate::endpoints::is_server(model) {
        return crate::endpoints::confirm(app, model, purpose, limit, stop);
    }
    if !online::is_online(&model.provider) {
        return Ok(());
    }
    online::connect(model)?;
    let provider = &model.provider;
    let destination = online::domain(provider)?;
    let routing = if provider == "OpenRouter" {
        " OpenRouter also routes these requests to a model provider."
    } else {
        ""
    };
    approve(app,"Allow online inference?", &format!(
        "{provider} · {}\n{destination}\n\n{purpose}\n\nUp to {limit} text requests for this action. Your account may be billed. SwarmOS does not cap the price. No chat history, file attachments, tool credentials or desktop screenshots are included.{routing}\n\nAllow this once?",model.label
    ),stop)
}

pub fn selected(
    app: &tauri::AppHandle,
    t: &Task,
    id: &str,
    purpose: &str,
    limit: usize,
    stop: &AtomicBool,
) -> Result<()> {
    let model = t
        .chat
        .library
        .iter()
        .find(|m| m.id == id)
        .ok_or("Choose a model first.")?;
    confirm_model(app, model, purpose, limit, stop)
}

fn vault(app: &tauri::AppHandle) -> Result<PathBuf> {
    let p = app
        .path()
        .app_local_data_dir()
        .map_err(|_| "App storage unavailable.")?
        .join("Connections");
    fs::create_dir_all(&p).map_err(|_| "Cannot open private connection storage.")?;
    audit::directory(&p)?;
    Ok(p)
}

fn prepare_key(
    app: &tauri::AppHandle,
    t: &Task,
    provider: &str,
    key: zeroize::Zeroizing<String>,
    save: bool,
    use_saved: bool,
) -> Result<online::PendingKey> {
    // A session-only key does not require access to the Windows vault.
    let base = if save || use_saved {
        Some(vault(app)?)
    } else {
        None
    };
    let staged = online::stage(base, provider, key, save, use_saved)?;
    for m in &t.chat.library {
        staged.check_label(&m.label)?;
    }
    Ok(staged)
}
fn credential_note(
    provider: &str,
    save: bool,
    use_saved: bool,
    listing: bool,
    replacing: bool,
) -> Result<String> {
    let host = online::domain(provider)?;
    let source = if use_saved {
        "the saved Windows key"
    } else {
        "the selected API key"
    };
    let action = if listing {
        format!("Send one model-list request to {provider} at {host} using {source}?\n\nThis sends the key in an authentication header and ordinary connection metadata. No model runs and no conversation is sent. A successful listing does not guarantee access to every model.")
    } else {
        let notice = if replacing {
            "This will replace an existing credential."
        } else {
            "This will store a new credential."
        };
        format!("Configure {provider} for {host} with {source}?\n\n{notice} The key and model are untested. This step sends nothing. Use List models first if you want to check the key.")
    };
    let storage = if save {
        "Save the key with Windows account protection, replacing any existing saved key for this provider."
    } else {
        "Use the key for this session only. Any saved key stays unchanged."
    };
    let when = if listing {
        "Only after a successful listing"
    } else {
        "If you agree"
    };
    Ok(format!("{action}\n\n{when}, this will update the provider session for all its configured models.\n{storage}"))
}

#[tauri::command]
pub async fn online_saved(app: tauri::AppHandle, state: State<'_, Session>) -> Result<Vec<String>> {
    work(state, move |_t, _| online::saved(&vault(&app)?)).await
}
#[tauri::command]
pub async fn online_connect(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    provider: String,
    model: String,
    key: String,
    save: bool,
    use_saved: bool,
) -> Result<Model> {
    let key = zeroize::Zeroizing::new(key);
    work(state, move |t, stop| {
        let staged = prepare_key(&app, t, &provider, key, save, use_saved)?;
        let selected = staged.manual(&model, stop, |replacing| {
            let detail = credential_note(&provider, save, use_saved, false, replacing)?;
            approve(&app, "Use an untested credential?", &detail, stop)
        })?;
        t.desk.pending = None;
        t.chat.pin(vec![selected.clone()]);
        Ok(selected)
    })
    .await
}
#[tauri::command]
pub async fn online_models(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    provider: String,
    key: String,
    save: bool,
    use_saved: bool,
) -> Result<Vec<String>> {
    let key = zeroize::Zeroizing::new(key);
    work(state, move |t, stop| {
        let staged = prepare_key(&app, t, &provider, key, save, use_saved)?;
        let detail = credential_note(&provider, save, use_saved, true, false)?;
        approve(&app, "List online models?", &detail, stop)?;
        let names = staged.list(stop)?;
        t.desk.pending = None;
        Ok(names)
    })
    .await
}
#[tauri::command]
pub async fn online_forget(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    provider: String,
) -> Result<()> {
    work(state, move |t, stop| {
        online::domain(&provider)?;
        let base = vault(&app)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Cancelled.".into());
        }
        online::forget_key(&base, &provider)?;
        t.desk.pending = None;
        t.chat.library.retain(|m| m.provider != provider);
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn online_lock(state: State<'_, Session>) -> Result<()> {
    work(state, move |t, _| {
        online::lock_all()?;
        t.desk.pending = None;
        t.chat.library.retain(|m| !online::is_online(&m.provider));
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credential_disclosures_match_the_exact_transport_and_save_mode() {
        for p in ["OpenAI", "Anthropic", "OpenRouter", "Gemini"] {
            let listing = credential_note(p, true, false, true, false).unwrap();
            assert!(
                listing.contains(online::domain(p).unwrap())
                    && listing.contains("one model-list request")
                    && listing.contains("authentication header")
                    && listing.contains("replacing any existing saved key")
            );
            let manual = credential_note(p, false, true, false, true).unwrap();
            assert!(
                manual.contains("untested")
                    && manual.contains("sends nothing")
                    && manual.contains("saved Windows key")
                    && manual.contains("saved key stays unchanged")
                    && manual.contains("replace an existing credential")
            );
        }
        assert!(credential_note("fake-key-in-provider-name", false, false, true, false).is_err());
    }
}
