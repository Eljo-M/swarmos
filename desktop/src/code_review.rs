// SPDX-License-Identifier: MIT
//! Separate comparison of user-selected UTF-8 text. Neither the model nor
//! the webview supplies a file path or a command line.
use crate::{code_diff as diff, permissions, proof::Result, root, work, Session};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, State};

#[derive(Default)]
pub(super) struct Editor {
    pub(super) pending: Option<diff::Plan>,
    last: Option<diff::Handoff>,
}

const STALE: &str = "The selected file or review changed. Prepare the comparison again.";

#[tauri::command]
pub async fn code_status() -> Result<diff::Status> {
    tauri::async_runtime::spawn_blocking(diff::status)
        .await
        .map_err(|_| "Editor check interrupted.")?
}

#[tauri::command]
pub async fn code_preview(
    app: AppHandle,
    state: State<'_, Session>,
    source: String,
    find: String,
    replace: String,
    open: bool,
) -> Result<diff::Preview> {
    work(state, move |t, stop| {
        t.code.pending = None;
        let selected = t
            .desk
            .source
            .as_ref()
            .ok_or("Choose a source file in Work first.")?;
        if source != selected.preview.plan_hash {
            return Err(STALE.into());
        }
        let changed = selected.with_edit(Some((&find, &replace)))?;
        let plan = diff::prepare(&root(&app)?, &changed, open)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Comparison stopped.".into());
        }
        let preview = plan.preview.clone();
        t.code.pending = Some(plan);
        Ok(preview)
    })
    .await
}

#[tauri::command]
pub async fn code_approve(
    app: AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<diff::Handoff> {
    work(state,move|t,stop|{
        let plan=t.code.pending.take().ok_or(STALE)?;
        let p=&plan.preview;
        if approval!=p.approval || !t.desk.source.as_ref().is_some_and(|s|s.preview.digest==p.original_hash) {
            return Err(STALE.into())
        }
        let focus=p.open.then(||crate::windows::focus::acquire(stop)).transpose()?;
        if let Some(focus)=focus.as_ref() {
            let prompt=format!(
                "Compare two local text copies of {}?\n\nSwarmOS will save Before.txt and Proposed.txt and request a separate Visual Studio Code window with extensions disabled. It may take focus and use its own network services. The original file is not opened in the editor. No code will run from these text files.\n\nReviewed change   {}\n\nAllow this editor request once?",
                p.name,p.approval);
            permissions::approve_leased(focus,&app,"Open a VS Code comparison?",&prompt,stop)?;
        }
        let base=root(&app)?;
        let handoff=diff::run(&base,plan,&approval,stop)?;
        let label=format!("code-{}",handoff.run);
        t.chat.exports.insert(label.clone(),base.join(label));
        t.code.last=Some(handoff.clone());
        Ok(handoff)
    }).await
}

#[tauri::command]
pub async fn code_collect(
    app: AppHandle,
    state: State<'_, Session>,
    run: String,
) -> Result<diff::Review> {
    work(state, move |t, stop| {
        let h = t.code.last.as_ref().filter(|h| h.run == run).ok_or(STALE)?;
        let base = root(&app)?;
        let review = diff::collect(&base, h, stop)?;
        let label = format!("code-{}", review.run);
        t.chat.exports.insert(label.clone(), base.join(label));
        Ok(review)
    })
    .await
}
