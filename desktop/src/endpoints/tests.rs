// SPDX-License-Identifier: MIT
//! All connections terminate on listeners owned by these synthetic tests.
//! No discovery of installed services, provider credentials or model runs.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};
static SERIAL: Mutex<()> = Mutex::new(());

#[test]
fn stop_drops_stalled_transfers_and_never_publishes_a_late_reply() {
    // A loopback peer has received a real HTTP request. Stall before headers
    // or halfway through the body. Only the operator's Stop can let the
    // test advance. A new request must never pick up the old result.
    use std::sync::mpsc;
    let _lock = single();
    for partial in [false, true] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let ep = Endpoint::new("openai", listener.local_addr().unwrap().port()).unwrap();
        listener.set_nonblocking(true).unwrap();
        let (entered, ready) = mpsc::sync_channel(1);
        let (finished, received) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let consumer = thread::spawn(move || {
            let answer = transport::request(ep, "", transport::Resource::Catalog, &flag);
            finished.send(answer).unwrap()
        });
        let server = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut socket = loop {
                if let Ok((s, _)) = listener.accept() {
                    break s;
                }
                assert!(Instant::now() < deadline, "missing client");
                thread::sleep(Duration::from_millis(3));
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(6)))
                .unwrap();
            socket
                .set_write_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut input = BufReader::new(&socket);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(head.len() < 4096 && input.read_line(&mut head).unwrap() > 0);
            }
            assert!(head.starts_with("GET /v1/models HTTP/1.1\r\n"));
            drop(input);
            if partial {
                socket
                    .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 55\r\n\r\n{\"data\":")
                    .unwrap();
            }
            entered.send(()).unwrap();
            // A successful abort closes the client half without requiring
            // this slow provider to finish writing the response.
            let mut buf = [0; 1];
            match socket.read(&mut buf) {
                Ok(0) => (),
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted
                    ) =>
                {
                    ()
                }
                other => panic!("client kept a canceled operation open: {other:?}"),
            }
            let _ = socket.write_all(b"{\"data\":[{\"id\":\"late\"}]}");
        });
        ready.recv_timeout(Duration::from_secs(10)).unwrap();
        stop.store(true, Ordering::SeqCst);
        assert_eq!(
            received
                .recv_timeout(Duration::from_secs(3))
                .unwrap()
                .unwrap_err(),
            STOPPED
        );
        consumer.join().unwrap();
        server.join().unwrap();
        assert!(received.try_recv().is_err());
        stop.store(false, Ordering::SeqCst);
        let expected = json!({"data":[{"id":"next"}]});
        let (new_ep, peer) = listen("openai", vec![ok(expected.clone())]);
        assert_eq!(
            transport::request(new_ep, token("openai"), transport::Resource::Catalog, &stop)
                .unwrap(),
            expected
        );
        assert_eq!(peer.join().unwrap().len(), 1);
    }
}
const SECRET: &str = "sk-unsloth-synthetic-token-123";
const LOCAL: &str = "local_fixture_token_002";
const LABEL: &str = "example/model-v1";
fn token(kind: &str) -> &'static str {
    match kind {
        "unsloth" => SECRET,
        "ollama" => "",
        _ => LOCAL,
    }
}
fn ok(v: Value) -> String {
    let body = v.to_string();
    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",body.len())
}
fn listen(
    kind: &str,
    replies: Vec<String>,
) -> (Endpoint, thread::JoinHandle<Vec<(String, Value)>>) {
    let srv = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let ep = Endpoint::new(kind, srv.local_addr().unwrap().port()).unwrap();
    let expected = token(kind);
    srv.set_nonblocking(true).unwrap();
    let join = thread::spawn(move || {
        let mut captured = Vec::new();
        for reply in replies {
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut tcp = loop {
                if let Ok((socket, _)) = srv.accept() {
                    break socket;
                }
                assert!(Instant::now() < deadline, "request missing");
                thread::sleep(Duration::from_millis(5));
            };
            // Accepted Windows sockets inherit FIONBIO. Wait for each HTTP
            // header even when the client thread was preempted after connect.
            tcp.set_nonblocking(false).unwrap();
            tcp.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            tcp.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut input = BufReader::new(&mut tcp);
            let mut first = String::new();
            input.read_line(&mut first).unwrap();
            let mut auth = false;
            let mut size = 0;
            loop {
                let mut line = String::new();
                assert!(input.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                let (header, value) = line.split_once(':').unwrap();
                match header.to_lowercase().as_str() {
                    "content-length" => size = value.trim().parse::<usize>().unwrap(),
                    "authorization" => {
                        assert!(!auth);
                        assert_eq!(value.trim(), format!("Bearer {expected}"));
                        auth = true
                    }
                    "host" => assert_eq!(value.trim(), format!("127.0.0.1:{}", ep.port)),
                    "cookie" | "proxy-authorization" | "referer" => panic!("unexpected header"),
                    _ => {}
                }
            }
            assert_eq!(auth, !expected.is_empty());
            assert!(size < 99000);
            let mut bytes = vec![0; size];
            input.read_exact(&mut bytes).unwrap();
            if auth {
                assert!(!String::from_utf8_lossy(&bytes).contains(expected))
            }
            let data = if size == 0 {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap()
            };
            captured.push((first.trim_end_matches(" HTTP/1.1\r\n").to_string(), data));
            tcp.write_all(reply.as_bytes()).unwrap();
        }
        captured
    });
    (ep, join)
}
fn input(ollama: bool) -> Value {
    let mut r = json!({"model":LABEL,"stream":false,"messages":[{"role":"system","content":"Use a short answer."},{"role":"user","content":"Test only."}]});
    if ollama {
        r["options"] = json!({"num_predict":128,"temperature":0.2})
    } else {
        r["max_tokens"] = json!(128);
        r["temperature"] = json!(0.2)
    }
    r
}
fn answer(ollama: bool) -> Value {
    let msg = json!({"role":"assistant","content":"Synthetic text."});
    if ollama {
        json!({"done":true,"done_reason":"stop","message":msg})
    } else {
        json!({"choices":[{"message":msg,"finish_reason":"stop"}]})
    }
}
fn models(loaded: bool) -> Value {
    json!({"data":[{"id":LABEL,"loaded":loaded,"quant":"Q4_K_M","display_name":"private metadata","template":"not instructions"}]})
}
fn go() -> AtomicBool {
    AtomicBool::new(false)
}
fn begin(kind: &str, ep: Endpoint) -> Probe {
    register(ep, kind, Zeroizing::new(token(kind).to_owned()), &go()).unwrap()
}
fn route(m: &Model, limit: usize) -> Route {
    let s = locate(m).unwrap();
    authorize(m, limit, &s).unwrap();
    connect(m, &go()).unwrap()
}
fn single() -> std::sync::MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    clear().unwrap();
    guard
}

#[test]
fn five_real_loopback_protocols_have_separate_probe_and_bounded_chat() {
    let _guard = single();
    for kind in ["unsloth", "openai", "llamacpp", "lmstudio", "ollama"] {
        let ollama = kind == "ollama";
        let mut expected = vec![];
        let mut replies = vec![];
        for _ in 0..2 {
            match kind {
                "ollama" => {
                    expected.extend(["GET /api/tags", "GET /api/ps"]);
                    replies.push(ok(json!({"models":[{"name":LABEL,"digest":"a".repeat(64),"details":{"quantization_level":"Q4_K_M"}}]})));
                    replies.push(ok(json!({"models":[]})));
                }
                "lmstudio" => {
                    expected.push("GET /api/v1/models");
                    replies.push(ok(json!({"models":[{"type":"llm","key":LABEL,"quantization":{"name":"Q4_K_M"},"loaded_instances":[{"id":LABEL,"config":{"context_length":4096}}],"max_context_length":32768,"capabilities":{"vision":true,"trained_for_tool_use":true}},{"type":"embedding","key":"some-embed"}]})));
                }
                _ => {
                    expected.push("GET /v1/models");
                    replies.push(ok(models(true)));
                    if kind == "llamacpp" {
                        expected.push("GET /props");
                        replies.push(ok(json!({"modalities":{"vision":true},"default_generation_settings":{"n_ctx":4096}})))
                    }
                }
            }
        }
        if ollama {
            expected.extend(["POST /api/show", "POST /api/chat"]);
            replies.push(ok(json!({"capabilities":["completion","vision"],"details":{"quantization_level":"Q4_K_M"}})));
        } else {
            expected.push("POST /v1/chat/completions")
        }
        replies.push(ok(answer(ollama)));
        let (ep, join) = listen(kind, replies);
        let r = begin(kind, ep);
        let rendered = serde_json::to_string(&r).unwrap();
        for s in [SECRET, LOCAL, "not instructions", "private metadata"] {
            assert!(!rendered.contains(s))
        }
        assert_eq!(r.facts.len(), 1);
        assert_eq!(r.facts[0].loaded, Some(!ollama));
        if matches!(kind, "lmstudio" | "llamacpp") {
            assert_eq!(r.facts[0].context, Some(4096));
            assert_eq!(r.facts[0].vision, Some(true));
        }
        let m = &r.models[0];
        assert!(connect(m, &go()).is_err());
        let bound = route(m, 1);
        assert!(connect(m, &go()).is_err());
        assert_eq!(
            call(&bound, input(ollama), &go()).unwrap(),
            "Synthetic text."
        );
        assert!(call(&bound, input(ollama), &go()).is_err());
        let requests = join.join().unwrap();
        assert_eq!(
            requests.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            expected
        );
        let mut body = input(ollama);
        if kind == "unsloth" {
            body["enable_tools"] = json!(false);
            for selected in [None, Some(LABEL)] {
                let notice = ep.detail(true, selected, "Synthetic review", 1);
                assert!(notice.contains("--disable-tools") && notice.contains("override"));
                assert!(!notice.contains(SECRET));
            }
        }
        let sent = &requests.last().unwrap().1;
        assert_eq!(sent, &body);
        assert!(sent.get("tools").is_none() && sent.get("tool_choice").is_none());
        if ollama {
            assert_eq!(requests[4].1, json!({"model":LABEL,"verbose":false}))
        }
        clear().unwrap();
    }
}

#[test]
fn stale_unloaded_or_aliased_models_are_rejected_before_inference() {
    let _guard = single();
    for changed in [
        models(false),
        json!({"data":[{"id":LABEL,"loaded":true,"quant":"Q8_0"}]}),
        json!({"data":[{"id":LABEL,"alias_of":"other-model","loaded":true}]}),
    ] {
        let (ep, recv) = listen("unsloth", vec![ok(models(true)), ok(changed)]);
        let m = begin("unsloth", ep).models.remove(0);
        authorize(&m, 3, &locate(&m).unwrap()).unwrap();
        assert!(connect(&m, &go()).is_err());
        assert!(connect(&m, &go()).is_err());
        assert_eq!(recv.join().unwrap().len(), 2);
        clear().unwrap();
    }
}
#[test]
fn untrusted_cloud_metadata_stale_digest_and_unsupported_ollama_are_refused() {
    let _guard = single();
    let data = |d: &str| ok(json!({"models":[{"name":LABEL,"digest":d.repeat(64)}]}));
    let ps = ok(json!({"models":[]}));
    for detail in [
        None,
        Some(json!({"capabilities":["embedding"]})),
        Some(json!({"remote_host":"host","capabilities":["completion"]})),
    ] {
        let mut replies = vec![
            data("a"),
            ps.clone(),
            data(if detail.is_some() { "a" } else { "b" }),
            ps.clone(),
        ];
        if let Some(v) = detail {
            replies.push(ok(v))
        }
        let n = replies.len();
        let (ep, recv) = listen("ollama", replies);
        let m = begin("ollama", ep).models.remove(0);
        authorize(&m, 1, &locate(&m).unwrap()).unwrap();
        assert!(connect(&m, &go()).is_err());
        assert_eq!(recv.join().unwrap().len(), n);
        clear().unwrap();
    }
}
#[test]
fn reject_key_misuse_before_any_network_and_keep_previous_session_on_errors() {
    let _guard = single();
    let (ep, join) = listen(
        "unsloth",
        vec![
            ok(models(true)),
            format!(
                "HTTP/1.1 401 Unauthorized\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{}",
                SECRET.len(),
                SECRET
            ),
            ok(models(true)),
        ],
    );
    let m = begin("unsloth", ep).models.remove(0);
    assert!(online::sensitive(SECRET));
    assert!(online::model("OpenAI", SECRET).is_err());
    let invalid = |k: &str| register(ep, "unsloth", Zeroizing::new(k.into()), &go());
    for key in [
        "",
        "sk-not-this-api-synthetic",
        "ghp_synthetic_fake",
        "x\r\nCookie: test",
        "sk-unsloth-x",
    ] {
        assert!(invalid(key).is_err())
    }
    let error = invalid(SECRET).err().unwrap();
    assert!(!error.contains(SECRET));
    assert!(locate(&m).is_ok());
    let again = begin("unsloth", ep);
    assert!(again.removed.contains(&m.id));
    assert!(locate(&m).is_err());
    assert_ne!(again.models[0].id, m.id);
    assert_eq!(join.join().unwrap().len(), 3);
    clear().unwrap();
}
#[test]
fn no_redirect_or_unsafe_private_response() {
    let _guard = single();
    let target = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    target.set_nonblocking(true).unwrap();
    for reply in [format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: http://{}/v1/models\r\nContent-Length: 0\r\n\r\n",target.local_addr().unwrap()),
        "HTTP/1.1 200 OK\r\nContent-Length: 90000000\r\n\r\n".into(),
        ok(json!({"data":[{"id":SECRET}]})),
        ok(json!({"data":[{"id":"model"},{"id":"Model"}]})),
        ok(json!({"data":[{"id":"x\u{202e}ok"}]})),
        ok(json!({"data":[{"id":"secret","remote_host":"cloud"}]}))]{
        let (ep,j)=listen("unsloth",vec![reply]);
        let error=register(ep,"unsloth",Zeroizing::new(SECRET.into()),&go()).err().unwrap();
        assert!(!error.contains(SECRET));
        assert_eq!(j.join().unwrap().len(),1);
        assert!(target.accept().is_err());
    }
}
#[test]
fn refuse_added_history_images_tools_duplicates_and_reused_or_cancelled_permissions() {
    let _guard = single();
    let (ep, j) = listen("unsloth", vec![ok(models(true)), ok(models(true))]);
    let m = begin("unsloth", ep).models.remove(0);
    let bound = route(&m, 1);
    let mut requests = Vec::new();
    for k in [
        "tools",
        "enable_tools",
        "tool_choice",
        "functions",
        "function_call",
        "previous_response_id",
        "file",
        "system",
        "images",
        "provider_id",
        "bypass_permissions",
    ] {
        let mut r = input(false);
        r[k] = json!(true);
        requests.push(r)
    }
    let mut r = input(false);
    r["messages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"role":"user","content":"prior turn"}));
    requests.push(r);
    let mut r = input(false);
    r["messages"][1]["content"] = json!(SECRET);
    requests.push(r);
    let mut r = input(false);
    r["model"] = json!("swapped");
    requests.push(r);
    let mut r = input(false);
    r["max_tokens"] = json!(4097);
    requests.push(r);
    for x in requests {
        assert!(call(&bound, x, &go()).is_err())
    }
    assert!(call(&bound, input(false), &AtomicBool::new(true)).is_err());
    assert_eq!(bound.remaining.load(Ordering::SeqCst), 1);
    clear().unwrap();
    assert!(call(&bound, input(false), &go()).is_err());
    assert_eq!(j.join().unwrap().len(), 2);
}
#[test]
fn identity_and_credential_rules_are_exact() {
    let _guard = single();
    for kind in ["openai", "ollama", "llamacpp", "lmstudio", "unsloth"] {
        let e = Endpoint::new(kind, 18000).unwrap();
        assert!(e.check_key("sk-attached-to-remote-service").is_err());
        if kind != "unsloth" {
            assert!(e.check_key(SECRET).is_err())
        }
        if kind == "ollama" {
            assert!(e.check_key(LOCAL).is_err())
        }
        let detail = e.detail(true, Some(LABEL), "Question.", 3);
        for s in [
            LABEL,
            e.name(),
            "127.0.0.1:18000",
            "3 text",
            "forward",
            "header",
        ] {
            assert!(detail.contains(s))
        }
        assert!(!detail.contains(SECRET));
        assert!(Endpoint::new(kind, 443).is_err())
    }
    assert!(Endpoint::new("evil", 1234).is_err());
    for s in [
        "x?y",
        "http://host",
        "\u{202e}id",
        "x\nx",
        "a/../b",
        "sk-test-creds-synthetic",
        "/local",
    ] {
        assert!(!catalog::safe_id(s))
    }
}

#[test]
fn split_role_bindings_send_each_text_only_to_its_reserved_local_fixture() {
    use crate::{
        chat,
        roles::{fixture_gate, Role, Routes},
    };
    let _guard = single();
    let mut conversation = chat::Conversation::default();
    let mut joins = vec![];
    for (i, kind) in ["unsloth", "ollama", "openai"].into_iter().enumerate() {
        let name = format!("fixture/model-{}", i + 1);
        let ollama = kind == "ollama";
        let catalog = if ollama {
            ok(json!({"models":[{"name":name,"digest":"a".repeat(64)}]}))
        } else {
            ok(json!({"data":[{"id":name,"loaded":true}]}))
        };
        let mut replies = vec![];
        for _ in 0..2 {
            replies.push(catalog.clone());
            if ollama {
                replies.push(ok(json!({"models":[]})))
            }
        }
        if ollama {
            replies.push(ok(json!({"capabilities":["completion"]})))
        }
        replies.push(ok(answer(ollama)));
        let (ep, recv) = listen(kind, replies);
        conversation.pin(begin(kind, ep).models);
        joins.push(recv);
    }
    let models = &conversation.library;
    let plan = Routes {
        planner: models[0].id.clone(),
        worker: models[1].id.clone(),
        reviewer: models[2].id.clone(),
    };
    let team = plan.resolve(&conversation, &models[0].id, true).unwrap();
    let roles = [
        (&team.planner, Role::Planner),
        (&team.worker, Role::Worker),
        (&team.reviewer, Role::Reviewer),
    ];
    for ((model, role), recv) in roles.into_iter().zip(joins) {
        authorize(model, 1, &locate(model).unwrap()).unwrap();
        let (mut connection, host) = chat::connect(model, false, &go()).unwrap();
        assert!(host.is_none());
        connection.role_gate = Some(fixture_gate(model, role));
        let mut body = input(connection.ollama);
        body["model"] = json!(connection.model);
        body["messages"][1]["content"] = json!(role.name());
        assert_eq!(
            chat::call(&connection, body.clone(), &go()).unwrap(),
            "Synthetic text."
        );
        assert!(chat::call(&connection, body.clone(), &go()).is_err());
        let log = recv.join().unwrap();
        let sent = &log.last().unwrap().1;
        if locate(model).unwrap().ep.kind == Kind::Unsloth {
            body["enable_tools"] = json!(false);
        }
        assert_eq!(sent, &body);
        assert_eq!(sent["model"], model.label);
    }
    clear().unwrap()
}

#[test]
fn secret_in_a_turn_or_returned_in_text_is_blocked_without_blocking_url_examples() {
    let _guard = single();
    for case in ["credential", "plain"] {
        let mut answer = answer(false);
        if case == "credential" {
            answer["choices"][0]["message"]["content"] = json!(format!("Here is {LOCAL}."))
        }
        let (ep, j) = listen(
            "openai",
            vec![ok(models(true)), ok(models(true)), ok(answer)],
        );
        let m = begin("openai", ep).models.remove(0);
        let approved = route(&m, 1);
        let mut req = input(false);
        req["messages"][1]["content"] = json!(format!("Take {LOCAL} as input"));
        assert!(call(&approved, req.clone(), &go()).is_err());
        assert_eq!(approved.remaining.load(Ordering::SeqCst), 1);
        req["messages"][1]["content"] = json!(format!(
            "How do I test http://127.0.0.1:{}/status?",
            ep.port
        ));
        let result = call(&approved, req, &go());
        if case == "credential" {
            assert!(!result.unwrap_err().contains(LOCAL))
        } else {
            assert_eq!(result.unwrap(), "Synthetic text.")
        }
        assert_eq!(j.join().unwrap().len(), 3);
        clear().unwrap();
    }
    assert!(safe_model_id(&"m".repeat(180)));
    for invalid in [
        "m".repeat(181),
        "private\tlabel".into(),
        "127.0.0.1:1234".into(),
        "m  label".into(),
    ] {
        assert!(!safe_model_id(&invalid));
    }
}
