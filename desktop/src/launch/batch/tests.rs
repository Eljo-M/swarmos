// SPDX-License-Identifier: MIT
// Only synthetic registrations, generated signing keys and a recording callback.
use super::*;

fn fixture() -> Plan {
    let choices = ["Paint", "Word", "Excel", "Blender"]
        .iter()
        .map(|name| {
            let target = Target::new(
                name,
                Destination::Packaged {
                    aumid: format!("Test{name}!Fixture"),
                    full: format!("Test{name}_1.0"),
                },
            )
            .unwrap();
            Choice {
                pin: target.entry.id.clone(),
                target,
            }
        })
        .collect();
    Plan {
        run: token(),
        start: Instant::now(),
        expires: now().unwrap() + TTL,
        choices,
    }
}

#[test]
fn strict_registered_set_and_order() {
    let p = fixture();
    let mut targets = p
        .choices
        .iter()
        .map(|c| c.target.clone())
        .collect::<Vec<_>>();
    let ids = targets
        .iter()
        .map(|t| t.entry.id.clone())
        .rev()
        .collect::<Vec<_>>();
    assert_eq!(selected(&ids, &targets).unwrap()[0].entry.name, "Blender");
    for bad in [
        vec![],
        vec![ids[0].clone()],
        vec![ids[0].clone(); 2],
        vec![ids[0].clone(); 5],
        vec![ids[0].clone(), "Paint.exe --debug".into()],
        vec![ids[0].clone(), "f".repeat(64)],
    ] {
        assert!(selected(&bad, &targets).is_err());
    }
    targets[0].entry.name = "WORD".into();
    assert!(selected(&ids, &targets).is_err());
}

#[test]
fn review_binds_order_content_and_both_clocks() {
    let mut p = fixture();
    let stop = AtomicBool::new(false);
    let before = p.preview().unwrap();
    assert!(p.validate(&before.approval, &stop).is_ok());
    assert!(p
        .validate(&before.approval, &AtomicBool::new(true))
        .is_err());
    p.choices.swap(0, 1);
    assert!(p.validate(&before.approval, &stop).is_err());
    p.choices.swap(0, 1);
    p.choices[0].pin = hash("drift");
    assert!(p.validate(&before.approval, &stop).is_err());
    p.expires = now().unwrap() - 1;
    assert!(p.validate(&p.preview().unwrap().approval, &stop).is_err());
    p.expires = now().unwrap() + TTL;
    p.start = Instant::now() - Duration::from_secs(91);
    assert!(p.validate(&p.preview().unwrap().approval, &stop).is_err());
    assert!(!String::from_utf8(p.document().unwrap())
        .unwrap()
        .contains("!Fixture"));
    assert!(p.prompt().unwrap().contains("TestPaint!Fixture"));
}

#[test]
fn stop_on_uncertainty_and_verify_receipts_without_launching() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("batch-{}", token()));
    fs::create_dir(&dir).unwrap();
    for mode in ["ok", "blocked", "unknown", "cancel", "tampered"] {
        let p = fixture();
        let stop = AtomicBool::new(false);
        let approval = p.preview()?.approval;
        let mut count = 0;
        let result = execute(&dir, &p, &approval, &stop, |c, attempted| {
            assert_eq!(p.choices[count].target.entry.id, c.target.entry.id);
            count += 1;
            if count == 2 && mode == "blocked" {
                return Err(MISSING.into());
            }
            attempted.store(true, Ordering::SeqCst);
            if count == 2 {
                match mode {
                    "unknown" => return Err(FAILED.into()),
                    "cancel" => stop.store(true, Ordering::SeqCst),
                    "tampered" => {
                        fs::write(dir.join(format!("launch-{}/plan.json", p.run)), b"changed")
                            .unwrap()
                    }
                    _ => {}
                }
            }
            Ok(100 + count as u32)
        });
        assert_eq!(count, if mode == "ok" { 4 } else { 2 });
        if mode == "tampered" {
            assert!(matches!(result,Err(msg) if msg==UNVERIFIED));
            continue;
        }
        let out = result?;
        let expected = match mode {
            "ok" => ["accepted"; 4],
            "cancel" => ["accepted", "accepted", "blocked", "not_requested"],
            _ => ["accepted", mode, "not_requested", "not_requested"],
        };
        assert_eq!(
            out.results.iter().map(|r| r.status).collect::<Vec<_>>(),
            expected
        );
        let file = dir.join(format!("launch-{}/receipts.jsonl", p.run));
        let chain = verify(&fs::read(file).unwrap(), &out.anchor)?;
        assert_eq!(chain.len(), 5);
        assert!(chain.iter().all(|b| b.plan_hash == approval));
        assert!(chain
            .windows(2)
            .all(|pair| pair[0].post_state_hash == pair[1].pre_state_hash));
        assert!(
            execute(&dir, &p, &approval, &AtomicBool::new(false), |_, _| panic!(
                "replayed"
            ))
            .is_err()
        );
    }
    fs::remove_dir_all(&dir).unwrap();
    Ok(())
}
