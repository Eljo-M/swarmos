// SPDX-License-Identifier: MIT
use super::*;

#[test]
fn external_peer_key_pins_curve_and_algorithm_for_every_envelope() {
    let pin: Anchor = serde_json::from_slice(include_bytes!(
        "../../../eval/receipt_verifier/vectors/anchor.json"
    ))
    .unwrap();
    let log = include_bytes!("../../../eval/receipt_verifier/vectors/receipt.jsonl");
    assert_eq!(verify(log, &pin).unwrap().len(), 1);
    for mode in ["Ed25519-SW", "ES256", "ES256-TPM-PCP ", ""] {
        let mut env: Envelope = serde_json::from_slice(log).unwrap();
        env.alg = mode.into();
        let mut bytes = bytes(&env).unwrap();
        bytes.push(10);
        assert!(verify(&bytes, &pin).is_err());
    }
    for value in [
        pin.public_key.to_uppercase(),
        format!("02{}", &pin.public_key[2..]),
        pin.public_key[..64].into(),
        format!("04{}", "0".repeat(128)),
    ] {
        let mut changed = pin.clone();
        changed.public_key = value;
        assert!(verify(log, &changed).is_err());
    }
}

#[test]
fn software_receipts_remain_readable_without_any_platform_provider() {
    let key = SigningKey::from_bytes(&[9; 32]);
    let tmp = std::env::temp_dir().join(format!("swarm-ed-{}.jsonl", crate::audit::token()));
    let mut log = Chain::new(&tmp, "interop", &hash("independent challenge"), key).unwrap();
    for i in 0..3 {
        log.record(
            &hash("test"),
            &hash("policy"),
            &hash([i]),
            &hash([i + 1]),
            "test.bytes",
            "verified",
            "none",
        )
        .unwrap();
    }
    let original = fs::read(&tmp).unwrap();
    let pin = log.anchor.clone();
    assert_eq!(pin.public_key.len(), 64);
    assert_eq!(verify(&original, &pin).unwrap().len(), 3);
    let changed = String::from_utf8(original).unwrap().replacen(ED, PCP, 1);
    assert!(verify(changed.as_bytes(), &pin).is_err());
    log.failed = true;
    assert!(log
        .record(
            &hash("test"),
            &hash("policy"),
            &hash([3]),
            &hash([4]),
            "test.bytes",
            "verified",
            "none"
        )
        .is_err());
    assert_eq!(pin.final_hash, log.anchor.final_hash);
    drop(log);
    fs::remove_file(tmp).unwrap();
}

#[test]
#[ignore = "one nonpersistent TPM 2.0 session key, signing only verifier source hashes"]
fn platform_chain_round_trip() {
    let dir = std::env::temp_dir().join(format!("swarm-platform-{}", crate::audit::token()));
    fs::create_dir(&dir).unwrap();
    let key = Identity(Private::Platform(platform_session().unwrap()));
    let before = key.public_key();
    let mut log = Chain::new(
        &dir.join("receipts.jsonl"),
        &crate::audit::token(),
        &hash(rand::random::<[u8; 32]>()),
        key.clone(),
    )
    .unwrap();
    let started = std::time::Instant::now();
    let policy = hash("local/compiled-source-probe/v1");
    let data: &[(&str, &[u8])] = &[
        ("receipt.rust", include_bytes!("../proof.rs")),
        ("receipt.provider", include_bytes!("pcp.rs")),
        (
            "receipt.python",
            include_bytes!("../../../eval/receipt_verifier/verify.py"),
        ),
    ];
    let plan = hash(bytes(&data.iter().map(|(v, _)| v).collect::<Vec<_>>()).unwrap());
    let mut previous = plan.clone();
    for &(name, payload) in data {
        let state = hash(payload);
        log.record(&plan, &policy, &previous, &state, name, "observed", "none")
            .unwrap();
        previous = state;
    }
    let duration = started.elapsed();
    let pin = log.anchor.clone();
    drop(log);
    let raw = fs::read(dir.join("receipts.jsonl")).unwrap();
    assert_eq!(pin.public_key, before);
    assert_eq!(pin.public_key.len(), 130);
    assert_eq!(verify(&raw, &pin).unwrap().len(), 3);
    assert!(std::str::from_utf8(&raw)
        .unwrap()
        .lines()
        .all(|s| s.contains(PCP)));
    create(&dir.join("anchor.json"), &bytes(&pin).unwrap()).unwrap();
    println!(
        "TPM probe {} | {} | {} | {} ms",
        dir.display(),
        pin.nonce,
        pin.final_hash,
        duration.as_millis()
    );
}
