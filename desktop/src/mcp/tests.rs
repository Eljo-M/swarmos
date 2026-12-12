// SPDX-License-Identifier: MIT
use super::*;
use crate::{chat::Conversation, dispatch, proof};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

const LEGACY_REPLY: &str = "2025-06-18";
const TOOL: &str = "lookup";
static RUN: AtomicBool = AtomicBool::new(false);

// Fresh local signing identity and workspace, never the user's configuration.
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("mcp-test-{}", crate::audit::token()));
        fs::create_dir(&base).unwrap();
        Self(base)
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        // Remove only known artifacts. Never recursively traverse fixture output.
        let _ = fs::remove_file(self.0.join("device.dpapi"));
        for d in fs::read_dir(&self.0).unwrap().flatten() {
            if !d.file_name().to_string_lossy().starts_with("work-")
                || !d.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            if let Ok(files) = fs::read_dir(d.path()) {
                for f in files.flatten() {
                    let n = f.file_name();
                    if matches!(
                        n.to_str(),
                        Some("plan.json" | "receipts.jsonl" | "anchor.json")
                    ) || n.to_string_lossy().ends_with("-mcp.json")
                    {
                        let _ = fs::remove_file(f.path());
                    }
                }
            }
            let _ = fs::remove_dir(d.path());
        }
        let _ = fs::remove_dir(&self.0);
    }
}

// A bounded rendezvous. Neither server may return until BOTH tools/call POSTs
// are inside their respective handlers. No timing threshold substitutes for it.
#[derive(Default)]
struct Overlap {
    arrivals: Mutex<BTreeSet<String>>,
    ready: Condvar,
}
impl Overlap {
    fn meet(&self, server: &str) -> bool {
        let mut entered = self.arrivals.lock().unwrap();
        assert!(entered.insert(server.into()), "duplicate call");
        self.ready.notify_all();
        let (arrived, _) = self
            .ready
            .wait_timeout_while(entered, Duration::from_secs(6), |set| set.len() < 2)
            .unwrap();
        arrived.len() == 2
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Fault {
    #[default]
    None,
    Drift,
    MissingCapability,
    WrongVersion,
    NoResultType,
    WrongId,
    DuplicateName,
    CursorCycle,
    EmptyCursor,
    Unbounded,
    InvalidList,
    Callback,
    ToolFailed,
    NonText,
}
#[derive(Default)]
struct Trace {
    fault: Fault,
    methods: Vec<String>,
    calls: Vec<Value>,
    pages: usize,
    met: bool,
}
struct Server {
    target: Target,
    trace: Arc<Mutex<Trace>>,
    finish: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Server {
    fn start(name: &'static str, modern: bool, pair: Option<Arc<Overlap>>) -> Self {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint =
            http::validate(&format!("http://{}/mcp", socket.local_addr().unwrap())).unwrap();
        socket.set_nonblocking(true).unwrap();
        let trace = Arc::new(Mutex::new(Trace::default()));
        let finish = Arc::new(AtomicBool::new(false));
        let (shared, stop) = (trace.clone(), finish.clone());
        let worker = thread::spawn(move || {
            let until = Instant::now() + Duration::from_secs(35);
            while !stop.load(Ordering::SeqCst) && Instant::now() < until {
                match socket.accept() {
                    Ok((stream, _)) => serve(stream, name, modern, &shared, pair.as_deref()),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1))
                    }
                    Err(e) => panic!("local fixture failed {e}"),
                }
            }
        });
        Self {
            target: Target::Http(endpoint),
            trace,
            finish,
            worker: Some(worker),
        }
    }
    fn fault(&self, f: Fault) {
        self.trace.lock().unwrap().fault = f
    }
    fn connect(
        &self,
        root: &Root,
        catalog: &mut Catalog,
        label: &str,
        modern: bool,
    ) -> Result<Connection> {
        catalog.add(&root.0, label.into(), self.target.clone(), modern, &RUN)
    }
    fn calls(&self) -> usize {
        self.trace.lock().unwrap().calls.len()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.finish.store(true, Ordering::SeqCst);
        if self.worker.take().unwrap().join().is_err() && !thread::panicking() {
            panic!("loopback server failed");
        }
    }
}
fn expected(name: &str, code: &str) -> Value {
    json!({"text":[format!("{name} returned {code}")],"structuredContent":{"source":name,"code":code}})
}
fn serve(
    mut stream: TcpStream,
    name: &str,
    modern: bool,
    trace: &Mutex<Trace>,
    pair: Option<&Overlap>,
) {
    stream.set_nonblocking(false).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let mut reader = BufReader::new(&stream);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(headers.len() < 8192 && reader.read_line(&mut headers).unwrap() > 0)
    }
    let headers = headers.to_ascii_lowercase();
    assert!(headers.starts_with("post /mcp http/1.1\r\n"));
    let n = headers
        .lines()
        .find_map(|l| l.strip_prefix("content-length: "))
        .unwrap()
        .parse::<usize>()
        .unwrap();
    assert!(n <= 512 * 1024);
    let mut body = vec![0; n];
    reader.read_exact(&mut body).unwrap();
    let req: Value = serde_json::from_slice(&body).unwrap();
    let method = req["method"].as_str().unwrap();
    let params = &req["params"];
    let fault = {
        let mut state = trace.lock().unwrap();
        state.methods.push(method.to_owned());
        state.fault
    };
    if modern {
        assert!(headers.contains(&format!("mcp-method: {method}\r\n")));
        assert!(headers.contains(&format!("mcp-protocol-version: {}\r\n", protocol::MODERN)));
        assert_eq!(
            params["_meta"]["io.modelcontextprotocol/protocolVersion"],
            protocol::MODERN
        );
        assert!(!headers.contains("mcp-session-id:"));
        if method == "tools/call" {
            assert!(headers.contains("mcp-name: lookup\r\n"))
        }
    } else if method != "initialize" {
        assert!(headers.contains(&format!("mcp-session-id: {name}-only\r\n")));
        assert!(headers.contains(&format!("mcp-protocol-version: {LEGACY_REPLY}\r\n")));
    }
    let server = json!({"name":name,"version":"1.0.0"});
    let mut capability = json!({"tools":{}});
    if fault == Fault::MissingCapability {
        capability = json!({})
    }
    let mut extra = String::new();
    let mut result = match method {
        "initialize" if !modern => {
            assert_eq!(params["protocolVersion"], protocol::LEGACY);
            extra = format!("Mcp-Session-Id: {name}-only\r\n");
            let v = if fault == Fault::WrongVersion {
                "unsupported"
            } else {
                LEGACY_REPLY
            };
            json!({"protocolVersion":v,"capabilities":capability,"serverInfo":server})
        }
        "notifications/initialized" if !modern => {
            assert!(req.get("id").is_none());
            stream
                .write_all(
                    b"HTTP/1.1 202 Accepted\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .unwrap();
            return;
        }
        "server/discover" if modern => {
            let v = if fault == Fault::WrongVersion {
                LEGACY_REPLY
            } else {
                protocol::MODERN
            };
            json!({"supportedVersions":[v],"capabilities":capability,"_meta":{"io.modelcontextprotocol/serverInfo":server}})
        }
        "tools/list" => {
            let mut t = trace.lock().unwrap();
            t.pages += 1;
            let mut schema = json!({"type":"object","properties":{"code":{"type":"string","enum":[name,"shared"]}},"required":["code"],"additionalProperties":false});
            if fault == Fault::Drift {
                // Version, tool name and previously selected arguments stay valid.
                schema["properties"]["flag"] = json!({"type":"boolean"});
            }
            let entry =
                json!({"name":TOOL,"description":"Read local fixture data","inputSchema":schema});
            if fault == Fault::Unbounded {
                json!({"tools":[],"nextCursor":format!("page-{}",t.pages)})
            } else if params.get("cursor").is_none() {
                let first = json!({"name":"unsupported","inputSchema":{"type":"object","properties":{"x":{"type":"string","x-mcp-header":"X"}}}});
                json!({"tools":[first],"nextCursor":if fault==Fault::EmptyCursor{""}else{"next"}})
            } else {
                assert_eq!(params["cursor"], "next");
                match fault {
                    Fault::DuplicateName => {
                        json!({"tools":[entry,{"name":"LOOKUP","inputSchema":{"type":"object"}}]})
                    }
                    Fault::CursorCycle => json!({"tools":[entry],"nextCursor":"next"}),
                    Fault::InvalidList => json!({"tools":{}}),
                    _ => json!({"tools":[entry]}),
                }
            }
        }
        "tools/call" => {
            assert_eq!(params["name"], TOOL);
            let args = &params["arguments"];
            trace.lock().unwrap().calls.push(args.clone());
            let code = args["code"].as_str().unwrap();
            let exact = expected(name, code);
            let met = pair.is_none_or(|gate| gate.meet(name));
            trace.lock().unwrap().met = met;
            match fault {
                Fault::Callback => {
                    json!({"inputRequests":{"x":{"method":"sampling/createMessage"}}})
                }
                Fault::NonText => json!({"content":[{"type":"image","data":"fixture"}]}),
                _ => {
                    json!({"content":[{"type":"text","text":exact["text"][0]}],"structuredContent":exact["structuredContent"],"isError":!met || fault==Fault::ToolFailed})
                }
            }
        }
        _ => panic!("unexpected method for selected protocol"),
    };
    if modern && fault != Fault::NoResultType {
        result["resultType"] = json!("complete");
    }
    let id = req["id"].as_u64().unwrap() + u64::from(fault == Fault::WrongId);
    let body = json!({"jsonrpc":"2.0","id":id,"result":result}).to_string();
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
}
fn jobs() -> Vec<Lane> {
    ["Analyst", "Reviewer"]
        .into_iter()
        .map(|role| Lane {
            role: role.into(),
            tool: "mcp".into(),
            task: format!("Look up {role} data"),
            after: None,
        })
        .collect()
}
fn grant(c: &Connection, slot: usize, code: &str) -> Binding {
    Binding {
        slot,
        connection: c.id.clone(),
        tool: TOOL.into(),
        arguments: json!({"code":code}).to_string(),
    }
}
fn plan(root: &Root, jobs: Vec<Lane>, calls: BTreeMap<usize, Bound>) -> Result<dispatch::Plan> {
    dispatch::prepare(
        &root.0,
        &Conversation::default(),
        None,
        "Collect independent results".into(),
        "",
        jobs,
        "",
        "",
        calls,
    )
}
fn run(root: &Root, plan: dispatch::Plan) -> Result<dispatch::Done> {
    let approval = plan.preview.plan_hash.clone();
    dispatch::run(&root.0, plan, &approval, &RUN, |_| {})
}

#[test]
fn parallel_same_name_calls_are_scoped_and_signed() {
    let root = Root::new();
    let gate = Arc::new(Overlap::default());
    let a = Server::start("alpha", false, Some(gate.clone()));
    let b = Server::start("bravo", true, Some(gate.clone()));
    let mut catalog = Catalog::default();
    let left = a.connect(&root, &mut catalog, "Library", false).unwrap();
    let right = b.connect(&root, &mut catalog, "Index", true).unwrap();
    assert_eq!(left.discovery.version, LEGACY_REPLY);
    assert_eq!(right.discovery.version, protocol::MODERN);
    for c in [&left, &right] {
        assert_eq!(c.discovery.skipped, 1);
        assert_eq!(c.discovery.tools.len(), 1);
        assert_eq!(c.discovery.tools[0].name, TOOL);
    }
    let lanes = jobs();
    // Intentionally reverse the user's binding order. Slot, never list order,
    // determines the dispatch target and the file receiving each response.
    let calls = catalog
        .bind(
            &lanes,
            vec![grant(&right, 1, "bravo"), grant(&left, 0, "alpha")],
        )
        .unwrap();
    assert_ne!(calls[&0].lock, calls[&1].lock);
    let p = plan(&root, lanes, calls).unwrap();
    assert_eq!(p.preview.mcp[0].connection, left.id);
    assert_eq!(p.preview.mcp[1].connection, right.id);
    let approved = p.preview.plan_hash.clone();
    let files = p.preview.files.clone();
    let steps = Mutex::new(Vec::new());
    let done = dispatch::run(&root.0, p, &approved, &RUN, |s| {
        steps.lock().unwrap().push((s.slot, s.stage))
    })
    .unwrap();
    assert!(
        done.complete,
        "{}",
        serde_json::to_string(&done.issues).unwrap()
    );
    assert_eq!(gate.arrivals.lock().unwrap().len(), 2);
    let folder = Path::new(&done.folder);
    let outputs = done.validated_outputs(&root.0).unwrap();
    let rows = proof::verify(
        &fs::read(folder.join("receipts.jsonl")).unwrap(),
        &done.anchor,
    )
    .unwrap();
    assert_eq!(outputs.len(), 2);
    let manifest = fs::read(folder.join("plan.json")).unwrap();
    assert_eq!(hash(&manifest), approved);
    let plan: Value = serde_json::from_slice(&manifest).unwrap();
    assert_ne!(
        plan["nodes"][0]["actions"][0]["arguments_hash"],
        plan["nodes"][1]["actions"][0]["arguments_hash"]
    );
    for (slot, (service, name)) in [(&a, "alpha"), (&b, "bravo")].into_iter().enumerate() {
        let t = service.trace.lock().unwrap();
        assert_eq!(t.calls, vec![json!({"code":name})]);
        assert!(t.met);
        assert_eq!(t.pages, 4);
        let mut methods = if slot == 0 {
            vec![
                "initialize",
                "notifications/initialized",
                "tools/list",
                "tools/list",
            ]
        } else {
            vec!["server/discover", "tools/list", "tools/list"]
        }
        .repeat(2);
        methods.push("tools/call");
        assert_eq!(t.methods, methods);
        assert_eq!(plan["nodes"][slot]["actions"][0]["critical"], true);
        assert!(steps.lock().unwrap().contains(&(slot, "verified")));
        let result = &outputs[slot];
        assert_eq!(result.slot, slot);
        assert_eq!(result.file, files[slot]);
        assert_eq!(result.role, ["Analyst", "Reviewer"][slot]);
        let saved = fs::read(folder.join(&result.file)).unwrap();
        assert_eq!(hash(&saved), result.hash);
        let expected = expected(name, name);
        assert_eq!(serde_json::from_slice::<Value>(&saved).unwrap(), expected);
        assert_eq!(
            serde_json::from_str::<Value>(&result.text).unwrap(),
            expected
        );
        let mut response = json!({"content":[{"type":"text","text":expected["text"][0]}],"structuredContent":expected["structuredContent"],"isError":false});
        if slot == 1 {
            response["resultType"] = json!("complete");
        }
        for (stage, digest) in [
            ("response", hash(bytes(&response).unwrap())),
            ("readback", result.hash.clone()),
        ] {
            let event = format!("work.{slot}.mcp.{stage}");
            assert_eq!(
                rows.iter()
                    .filter(|r| r.tool_invocations == [event.as_str()]
                        && r.post_state_hash == digest
                        && r.plan_hash == approved)
                    .count(),
                1
            );
        }
    }
    let mut swapped = done.clone();
    swapped.results.swap(0, 1);
    assert!(swapped.validated_outputs(&root.0).is_err());
    fs::write(
        folder.join(&files[0]),
        fs::read(folder.join(&files[1])).unwrap(),
    )
    .unwrap();
    assert!(done.validated_outputs(&root.0).is_err());
}

#[test]
fn duplicates_scope_changes_and_mutated_approvals_cannot_dispatch() {
    let root = Root::new();
    let a = Server::start("alpha", false, None);
    let b = Server::start("bravo", true, None);
    let mut catalog = Catalog::default();
    let left = a.connect(&root, &mut catalog, "Alpha", false).unwrap();
    let right = b.connect(&root, &mut catalog, "Bravo", true).unwrap();
    let alias = a.connect(&root, &mut catalog, "Other", false).unwrap();
    let lanes = jobs();
    for invalid in [
        vec![grant(&left, 0, "alpha")],
        vec![grant(&left, 0, "alpha"), grant(&right, 0, "bravo")],
        vec![grant(&left, 0, "alpha"), grant(&right, 2, "bravo")],
        vec![grant(&left, 0, "bravo"), grant(&right, 1, "alpha")],
        vec![grant(&left, 0, "alpha"), grant(&left, 1, "alpha")],
        vec![grant(&left, 0, "shared"), grant(&alias, 1, "shared")],
        vec![
            grant(&left, 0, "alpha"),
            Binding {
                tool: "unsupported".into(),
                ..grant(&right, 1, "bravo")
            },
        ],
        vec![
            grant(&left, 0, "alpha"),
            Binding {
                arguments: r#"{"code":"alpha","code":"bravo"}"#.into(),
                ..grant(&right, 1, "bravo")
            },
        ],
    ] {
        assert!(catalog.bind(&lanes, invalid).is_err())
    }
    let calls = catalog
        .bind(
            &lanes,
            vec![grant(&left, 0, "shared"), grant(&right, 1, "shared")],
        )
        .unwrap();
    let same = catalog
        .bind(
            &lanes,
            vec![grant(&left, 0, "alpha"), grant(&alias, 1, "shared")],
        )
        .unwrap();
    assert_eq!(same[&0].lock, same[&1].lock);
    assert!(calls[&0].invoke(&root.0, 1, &RUN, || Ok(())).is_err());
    assert!(plan(
        &root,
        lanes.clone(),
        BTreeMap::from([(0, calls[&1].clone()), (1, calls[&0].clone())])
    )
    .is_err());
    let p = plan(&root, lanes, calls.clone()).unwrap();
    let mut display = p.clone();
    display.preview.mcp.swap(0, 1);
    assert!(run(&root, display).is_err());
    let mut changed = p.clone();
    changed.calls.get_mut(&0).unwrap().summary.arguments = json!({"code":"alpha"});
    changed.preview.mcp[0].arguments = json!({"code":"alpha"});
    assert!(run(&root, changed).is_err());
    let mut changed = p.clone();
    changed.calls.insert(0, calls[&1].clone());
    assert!(run(&root, changed).is_err());
    assert!(dispatch::run(&root.0, p, &"0".repeat(64), &RUN, |_| {}).is_err());
    calls[&0].check_current(&catalog).unwrap();
    catalog.0.get_mut(&left.id).unwrap().target = b.target.clone();
    assert!(calls[&0].check_current(&catalog).is_err());
    catalog.0.remove(&right.id);
    assert!(calls[&1].check_current(&catalog).is_err());
    assert_eq!((a.calls(), b.calls()), (0, 0));
}

#[test]
fn one_origin_serializes_aliases_and_an_approval_cannot_run_twice() {
    let root = Root::new();
    let server = Server::start("alpha", false, None);
    let mut c = Catalog::default();
    let first = server.connect(&root, &mut c, "One", false).unwrap();
    let alias = server.connect(&root, &mut c, "Two", false).unwrap();
    let lanes = jobs();
    let calls = c
        .bind(
            &lanes,
            vec![grant(&first, 0, "alpha"), grant(&alias, 1, "shared")],
        )
        .unwrap();
    let pending = plan(&root, lanes, calls).unwrap();
    let done = run(&root, pending.clone()).unwrap();
    assert_eq!(done.validated_outputs(&root.0).unwrap().len(), 2);
    let ledger = fs::read(Path::new(&done.folder).join("receipts.jsonl")).unwrap();
    let rows = proof::verify(&ledger, &done.anchor).unwrap();
    let position = |event: &str| {
        rows.iter()
            .position(|r| r.tool_invocations == [event])
            .unwrap()
    };
    assert!(position("work.0.mcp.readback") < position("work.1.mcp.prepare"));
    assert_eq!(
        server.trace.lock().unwrap().calls,
        vec![json!({"code":"alpha"}), json!({"code":"shared"})]
    );
    let before = server.trace.lock().unwrap().methods.len();
    assert!(run(&root, pending).is_err());
    assert_eq!(server.trace.lock().unwrap().methods.len(), before);
}

#[test]
fn catalog_drift_without_a_version_bump_blocks_call_and_dependents() {
    let root = Root::new();
    let a = Server::start("alpha", false, None);
    let b = Server::start("bravo", true, None);
    let mut c = Catalog::default();
    let left = a.connect(&root, &mut c, "A", false).unwrap();
    let right = b.connect(&root, &mut c, "B", true).unwrap();
    let mut lanes = jobs();
    lanes[1].after = Some(0);
    let calls = c
        .bind(
            &lanes,
            vec![grant(&left, 0, "alpha"), grant(&right, 1, "bravo")],
        )
        .unwrap();
    let approved = plan(&root, lanes, calls).unwrap();
    a.fault(Fault::Drift);
    let done = run(&root, approved).unwrap();
    assert!(!done.complete && done.results.is_empty() && done.validated_outputs(&root.0).is_err());
    assert_eq!(
        done.issues.iter().map(|i| i.slot).collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!((a.calls(), b.calls()), (0, 0));
    assert_eq!(a.trace.lock().unwrap().pages, 4);
    assert_eq!(b.trace.lock().unwrap().pages, 2);
}
#[test]
fn invalid_handshakes_and_pagination_fail_without_a_catalog_entry() {
    let root = Root::new();
    for modern in [false, true] {
        let s = Server::start("alpha", modern, None);
        let mut c = Catalog::default();
        for f in [
            Fault::MissingCapability,
            Fault::WrongVersion,
            Fault::WrongId,
            Fault::DuplicateName,
            Fault::CursorCycle,
            Fault::EmptyCursor,
            Fault::InvalidList,
            Fault::Unbounded,
            Fault::NoResultType,
        ] {
            if !modern && f == Fault::NoResultType {
                continue;
            }
            let before = s.trace.lock().unwrap().pages;
            s.fault(f);
            assert!(s.connect(&root, &mut c, "Fixture", modern).is_err());
            assert!(c.0.is_empty());
            if f == Fault::Unbounded {
                assert_eq!(s.trace.lock().unwrap().pages - before, 8)
            }
        }
        assert_eq!(s.calls(), 0);
    }
}
#[test]
fn no_retry_or_verified_file_for_callback_error_or_non_text() {
    let root = Root::new();
    let s = Server::start("alpha", true, None);
    let mut c = Catalog::default();
    let entry = s.connect(&root, &mut c, "Fixture", true).unwrap();
    for (attempt, f) in [Fault::Callback, Fault::ToolFailed, Fault::NonText]
        .into_iter()
        .enumerate()
    {
        let mut lanes = jobs();
        lanes.truncate(1);
        let calls = c.bind(&lanes, vec![grant(&entry, 0, "alpha")]).unwrap();
        let pending = plan(&root, lanes, calls).unwrap();
        s.fault(f);
        let done = run(&root, pending).unwrap();
        assert!(!done.complete && done.results.is_empty() && done.issues.len() == 1);
        assert_eq!(s.calls(), attempt + 1);
        assert!(!Path::new(&done.folder).join("01-Analyst-mcp.json").exists());
    }
}

#[test]
#[ignore = "requires a manually reviewed, locally compiled and pinned ReferenceTools.exe"]
fn approved_stdio_tools_end_to_end() {
    let root = Root::new();
    let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("work/devbuild/ReferenceTools.exe");
    let expected = std::env::var("SWARM_MCP_FIXTURE_SHA256")
        .unwrap()
        .to_ascii_lowercase();
    let mut catalog = Catalog::default();
    let mut connect = |mode: &str| {
        let spec = stdio::Spec {
            program: exe.clone(),
            args: vec![mode.into()],
        };
        let pin = stdio::inspect(&spec).unwrap();
        assert!(fs::metadata(&exe).unwrap().len() < 1024 * 1024);
        assert_eq!(hash(fs::read(&exe).unwrap()), expected);
        catalog
            .add(
                &root.0,
                mode.to_owned(),
                Target::Program(spec, pin),
                false,
                &RUN,
            )
            .unwrap()
    };
    let stats = connect("stats");
    let math = connect("math");
    let lanes = jobs();
    let stats_grant = || Binding {
        slot: 0,
        connection: stats.id.clone(),
        tool: "text_stats".into(),
        arguments: json!({"text":"Café 世界 swarm"}).to_string(),
    };
    let math_grant = || Binding {
        slot: 1,
        connection: math.id.clone(),
        tool: "calculate".into(),
        arguments: json!({"operation":"multiply","left":6,"right":7}).to_string(),
    };
    assert!(catalog
        .bind(
            &lanes,
            vec![
                Binding {
                    connection: math.id.clone(),
                    ..stats_grant()
                },
                math_grant()
            ]
        )
        .is_err());
    let calls = catalog
        .bind(&lanes, vec![stats_grant(), math_grant()])
        .unwrap();
    assert_ne!(calls[&0].handle(), calls[&1].handle());
    let done = run(&root, plan(&root, lanes, calls).unwrap()).unwrap();
    assert!(
        done.complete,
        "{}",
        serde_json::to_string(&done.issues).unwrap()
    );
    let products = done.validated_outputs(&root.0).unwrap();
    let first: Value = serde_json::from_str(&products[0].text).unwrap();
    let second: Value = serde_json::from_str(&products[1].text).unwrap();
    let stats: Value = serde_json::from_str(first["text"][0].as_str().unwrap()).unwrap();
    assert_eq!(stats, json!({"words":3,"lines":1,"utf16":13}));
    assert_eq!(second["text"][0], "42");
}
