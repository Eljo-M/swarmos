// SPDX-License-Identifier: MIT
//! Local copy comparison. Only a per-comparison MAC and sizes cross the native
//! boundary. No selected text or MAC is recorded or returned to the webview.
use super::*;
use zeroize::Zeroize;
#[cfg(test)]
mod tests;

const PROFILE: &str = "windows.selection.compare.v1";
const UNAVAILABLE: &str =
    "Choose two identifiable Notepad or Notepad++ windows with different titles or apps.";
const NOT_READ:&str="Selection unavailable. Keep one short, non-sensitive text selection fully visible in each supported editor.";
const PROOF: &str = "The local comparison could not be verified. No result is available.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fingerprint {
    id: String,
    mac: String,
    bytes: usize,
    lines: usize,
}
impl Drop for Fingerprint {
    fn drop(&mut self) {
        self.mac.zeroize();
    }
}
#[derive(Serialize)]
struct Summary {
    id: String,
    bytes: usize,
    lines: usize,
}
#[derive(Serialize)]
struct Comparison {
    left: Summary,
    right: Summary,
    equal: bool,
}
#[derive(Serialize)]
pub struct Report {
    anchor: Anchor,
    #[serde(flatten)]
    result: Comparison,
}
fn eligible(w: &Target) -> bool {
    w.valid()
        && ["notepad.exe", "notepad++.exe"]
            .iter()
            .any(|name| w.image.eq_ignore_ascii_case(name))
}
fn pair<'a>(c: &'a Catalog, left: &str, right: &str) -> Result<[&'a Target; 2]> {
    let a = c.target(left)?;
    let b = c.target(right)?;
    if left == right || a.hwnd == b.hwnd || a.id == b.id {
        return Err(UNAVAILABLE.into());
    }
    for w in [a, b] {
        let title = w.public("").title;
        if !eligible(w)
            || c.targets.iter().any(|(_, other)| {
                other.id != w.id
                    && other.image.eq_ignore_ascii_case(&w.image)
                    && other.public("").title.eq_ignore_ascii_case(&title)
            })
        {
            return Err(UNAVAILABLE.into());
        }
    }
    Ok([a, b])
}
fn summary(w: &Target, id: &str, f: &Fingerprint) -> Result<Summary> {
    if f.id != w.id
        || !digest(&f.mac)
        || !(1..=4096).contains(&f.bytes)
        || !(1..=32.min(f.bytes)).contains(&f.lines)
    {
        return Err(INVALID.into());
    }
    Ok(Summary {
        id: id.into(),
        bytes: f.bytes,
        lines: f.lines,
    })
}
fn compare(left: Summary, right: Summary, a: &Fingerprint, b: &Fingerprint) -> Result<Comparison> {
    let equal = a.mac == b.mac;
    if equal && (left.bytes != right.bytes || left.lines != right.lines) {
        return Err(INVALID.into());
    }
    Ok(Comparison { left, right, equal })
}
fn prompt(d: &Display, w: &Target, slot: usize) -> String {
    let title = w.public("").title;
    let shown = if title.is_empty() {
        "Title withheld"
    } else {
        &title
    };
    format!("Compare the current text selection in editor {} of 2?\n\nApp  {}\nWindow  {}\nDisplay  {}\n\nOnly approve a non-sensitive selection. After Yes, switch to this editor within 10 seconds. Keep exactly one selection fully visible and unchanged. Maximum 4 KiB and 32 lines.\n\nThe comparison uses the selection at each handoff. It checks exact text, including spaces and line endings. Only sizes and the comparison result are recorded locally. No clipboard, files, model or network access to the text. Press Esc to cancel.",slot+1,w.image,shown,d.id)
}
fn record(mut audit: Audit, result: Comparison) -> Result<Report> {
    let data = bytes(&result)?;
    directory(&audit.dir)?;
    let path = audit.dir.join("selection.json");
    create(&path, &data)?;
    if read_output(&path, 2048)? != data {
        return Err(PROOF.into());
    }
    audit.step("selection.compare", "verified", hash(data))?;
    Ok(Report {
        anchor: audit.finish()?,
        result,
    })
}

#[tauri::command]
pub async fn selection_compare(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    left: String,
    right: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        // Consume the catalog even on decline. No authority to retry or act on
        // the observed text or controls survives the comparison.
        let c = std::mem::take(&mut t.access).catalog.ok_or(STALE)?;
        let windows = pair(&c, &left, &right)?;
        c.current(&t.displays)?;
        let run = token();
        let manifest = bytes(&serde_json::json!({
            "schema":PROFILE, "run":run, "display":c.display,
            "inventory":hash(bytes(&c.inventory)?),"listing_anchor_hash":c.listing,
            "targets":[hash(bytes(windows[0])?),hash(bytes(windows[1])?)],
            "expires_utc_ms":c.lifetime.expires,"companion":option_env!("SWARM_HOST_SHA256")
        }))?;
        let mut audit = Audit::new(&root(&app)?, &run, &manifest)?;
        audit.policy = hash(bytes(&(
            PROFILE,
            "foreground-manual",
            "visible-one-range",
            "ephemeral-hmac",
            "no-input",
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        audit.step("selection.review", "prepared", hash(&manifest))?;
        let prepare = (|| -> Result<Comparison> {
            let lease = super::super::focus::acquire(stop)?;
            let nonce = Zeroizing::new(rand::random::<[u8; 32]>());
            let key = Zeroizing::new(hex::encode(*nonce));
            let mut check = |slot: usize, id: &str| -> Result<(Summary, Fingerprint)> {
                let w = windows[slot];
                c.current(&t.displays)?;
                permissions::approve_leased(
                    &lease,
                    &app,
                    "Compare selected text?",
                    &prompt(&c.display, w, slot),
                    stop,
                )?;
                c.current(&t.displays)?;
                if !list(&c.display, stop)?.contains(w)
                    || read_output(&audit.dir.join("plan.json"), 65536)? != manifest
                {
                    return Err(STALE.into());
                }
                c.lifetime.check()?;
                let f: Fingerprint = exchange(
                    "access-selection",
                    &c.display,
                    format!("{}\n{}\n{}\n", w.id, key.as_str(), c.display.id),
                    stop,
                )?;
                c.current(&t.displays)?;
                let observed = summary(w, id, &f)?;
                audit.step(
                    if slot == 0 {
                        "selection.first"
                    } else {
                        "selection.second"
                    },
                    "observed",
                    hash(bytes(&observed)?),
                )?;
                Ok((observed, f))
            };
            let (a, fa) = check(0, &left)?;
            let (b, fb) = check(1, &right)?;
            if stop.load(Ordering::SeqCst) {
                return Err(STOP.into());
            }
            compare(a, b, &fa, &fb)
        })();
        match prepare {
            Ok(data) => record(audit, data).map_err(|_| PROOF.into()),
            Err(error) => {
                audit.step(
                    "selection.blocked",
                    "blocked",
                    hash("selection unavailable"),
                )?;
                audit.finish()?;
                Err(
                    if error == STOP || error == STALE || error.contains("declined") {
                        error
                    } else {
                        NOT_READ.into()
                    },
                )
            }
        }
    })
    .await
}
