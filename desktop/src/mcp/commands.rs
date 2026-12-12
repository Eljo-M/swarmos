// SPDX-License-Identifier: MIT
use super::*;
use crate::{permissions::approve, root, work, Session};
use tauri::{AppHandle, State};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    label: String,
    transport: String,
    endpoint: String,
    args: Vec<String>,
    modern: bool,
}
fn acceptable(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    s.chars().all(safe_char)
        && ![
            "--key",
            "token",
            "authorization",
            "password",
            "api_key",
            "api-key",
            "apikey",
            "secret",
            "bearer ",
            "sk-",
            "ghp_",
            "github_pat_",
            "-----begin",
        ]
        .iter()
        .any(|bad| lower.contains(bad))
}
#[tauri::command]
pub async fn mcp_discover(
    app: AppHandle,
    state: State<'_, Session>,
    request: Request,
) -> Result<Connection> {
    work(state,move |task,stop|{
        let Request{label,transport,endpoint,args,modern}=request;
        if label.trim()!=label||label.is_empty()||label.len()>48||!label.chars().all(|c|c.is_alphanumeric()||" -._".contains(c)){
            return Err("Choose a short, distinct connection name.".into())
        }
        if task.connections.0.values().any(|c|c.label.eq_ignore_ascii_case(&label)){
            return Err("A connection already has this name.".into())
        }
        let (target,notice)=match transport.as_str(){
            "http" if args.is_empty()=>{
                if !acceptable(&endpoint){return Err("Use an MCP URL without secrets or access keys.".into())}
                let url=http::validate(&endpoint).map_err(|_|"Use a loopback HTTP or public HTTPS address without login details, query or fragment.")?;
                (Target::Http(url),"Contact only this server for its MCP tool list. No model, chat, file or authentication data will be sent. A local service can forward requests.")
            }
            "stdio" if endpoint.is_empty() && args.iter().all(|s|acceptable(s))=>{
                let program=crate::windows::focus::pick(stop,||rfd::FileDialog::new().set_title("Choose a trusted MCP server application").add_filter("Windows program",&["exe"]).pick_file())?.ok_or("Program selection cancelled.")?;
                let spec=stdio::Spec{program,args};
                let pin=stdio::inspect(&spec).map_err(|_|"Choose an installed MCP server executable on a fixed local drive. Shells and script hosts are unsupported.")?;
                (Target::Program(spec,pin),"This launches a program with your Windows user rights. It can access files, other apps and the network. Resource limits do not sandbox it. Only run a server and arguments you trust. SwarmOS will ask for its tool list.")
            }
            _=>return Err("Use an MCP URL or a program with non-secret arguments.".into())
        };
        let destination=target.summary()?;
        if destination.len()>1500||!destination.chars().all(|c|c=='\n'||safe_char(c)){return Err("Choose a shorter, plain-text connection.".into())}
        let protocol=if modern{protocol::MODERN}else{protocol::LEGACY};
        approve(&app,"Connect an MCP server?", &format!("{label} · {protocol}\n{destination}\n\n{notice}\n\nConnect once?"),stop)?;
        task.desk.pending=None;
        task.connections.add(&root(&app)?,label,target,modern,stop)
    }).await
}

#[tauri::command]
pub async fn mcp_catalog(state: State<'_, Session>) -> Result<Vec<Connection>> {
    work(state, |task, _| {
        Ok(task.connections.0.values().cloned().collect())
    })
    .await
}
#[tauri::command]
pub async fn mcp_remove(state: State<'_, Session>, id: String) -> Result<()> {
    work(state, move |task, _| {
        task.desk.pending = None;
        task.connections
            .0
            .remove(&id)
            .ok_or("This connection is no longer active.")?;
        Ok(())
    })
    .await
}
pub fn confirm(
    app: &AppHandle,
    calls: &BTreeMap<usize, Bound>,
    catalog: &Catalog,
    jobs: &[Lane],
    stop: &AtomicBool,
) -> Result<()> {
    // Obtain every approval before any worker is released. No partial execution
    // when an operator declines the last of several proposed external actions.
    for (slot, call) in calls {
        call.check_current(catalog)?;
        let c = &call.summary;
        let role = &jobs.get(*slot).ok_or("Invalid connected job.")?.role;
        let serialized = serde_json::to_string(&c.arguments).map_err(|_| "Invalid arguments.")?;
        let detail = if serialized.encode_utf16().count() <= 1000 {
            serialized
        } else {
            format!(
                "{} UTF-8 bytes · SHA-256 {}\nReview the full JSON in the plan before approving.",
                serialized.len(),
                hash(&serialized)
            )
        };
        let warning = if matches!(call.target, Target::Program(..)) {
            "Starts this trusted program as your Windows user. It is not sandboxed."
        } else {
            "This sends arguments to the selected service, which can forward them."
        };
        approve(app,"Allow this agent’s MCP action?", &format!(
            "Task {} · {role} → {}\n{}\n\nTool    {}\n{}\n\n{warning} The app may change files, send data or incur charges. Actions may finish even after Stop and are not automatically reversible.\n\nAllow this exact call once?",slot+1,c.label,c.destination,c.tool,detail
        ),stop)?;
    }
    Ok(())
}
