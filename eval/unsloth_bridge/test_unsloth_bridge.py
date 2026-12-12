# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

import hashlib
import json
import sys
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

import train_unsloth_swarmos as training
import trajectory_exporter as exporter


@pytest.fixture
def key():
    return Ed25519PrivateKey.generate()


def span(text, **attributes):
    label = dict(principal="run.42", integrity="trusted", confidentiality="public")
    return {"text": text, "label": {**label, **attributes}}


def example(kind="execution"):
    return dict(kind=kind, verified=True, principal="run.42", prompt=span("Check é"),
                chosen=span("two bytes"), rejected=span("one byte"))


def graph():
    path = Path(__file__).resolve().parents[2] / "contracts" / "vectors.json"
    request = json.loads(path.read_text(encoding="utf-8"))["claim_dag"]["request"]
    request["invalidated"] = []
    first, second = request["claims"]
    first["contradicts"], second["contradicts"] = ["c2"], ["c1"]
    second.update(text="The character occupies one byte.", requires=[], evidence=["e1"])
    return json.dumps(request, ensure_ascii=False).encode()


def signed(key, data, *, kind=1, body=None, stamp=1700000000000):
    if body is None:
        body = hashlib.sha256(b"test transcript").digest()
    message = (b"SwarmOS/receipt/v2" + bytes([kind]) + stamp.to_bytes(8, "big")
               + len(body).to_bytes(8, "big") + body)
    signature = key.sign(message)
    payload = data if isinstance(data, str) else json.dumps(data, ensure_ascii=False)
    attestation = key.sign(b"SwarmOS/training/v1" + signature + payload.encode())
    return dict(payload=payload, attestation_hex=attestation.hex(),
                receipt=dict(kind=kind, unix_ms=stamp, body_hex=body.hex(), signature_hex=signature.hex()))


def run_export(tmp_path, key, *records):
    source = tmp_path / "traces.jsonl"
    source.write_bytes(b"".join((r if isinstance(r, bytes) else json.dumps(r).encode()) + b"\n"
                                for r in records))
    out = tmp_path / "datasets"
    counts = exporter.export(source, out, key.public_key().public_bytes_raw().hex())
    return counts, out


def test_independent_v2_vector_and_replay(tmp_path):
    key = Ed25519PrivateKey.from_private_bytes(bytes([1]) * 32)
    record = signed(key, example(), body=bytes([2]) * 32, stamp=1730000000000)
    # Detached signature produced independently with node:crypto.
    assert record["receipt"]["signature_hex"] == (
        "ce685847f3907feb0725329056400a62c97a493a12314fa3c142926f25e6f76f"
        "b186d48760464512fa32fef02265501237be16188f4bd01279ba78307fc31f07"
    )
    counts, _ = run_export(tmp_path, key, record, record)
    assert counts["discarded"] == counts["sft"] == 1


def test_signed_resolutions_and_preference_shapes(tmp_path, key):
    merge = example("ast_merge")
    merge.pop("rejected")
    counts, out = run_export(tmp_path, key, signed(key, example()), signed(key, merge),
                             signed(key, example("mus"), kind=3, body=graph()))
    assert counts == dict(sft=3, sharegpt=3, dpo=2, grpo=3, discarded=0)
    user = {"role": "user", "content": "Check é"}
    answer = {"role": "assistant", "content": "two bytes"}
    assert training.load_rows(out / "sft.jsonl", "sft") == [{"messages": [user, answer]}] * 3
    assert training.load_rows(out / "grpo.jsonl", "grpo") == [
        {"prompt": [user], "ground_truth": "two bytes"}] * 3
    assert training.load_rows(out / "dpo.jsonl", "dpo") == [
        {"prompt": [user], "chosen": [answer], "rejected": [{"role": "assistant", "content": "one byte"}]}
    ] * 2
    share = json.loads((out / "sharegpt.jsonl").read_text(encoding="utf-8").splitlines()[0])
    assert share == {"conversations": [{"from": "human", "value": "Check é"},
                                        {"from": "gpt", "value": "two bytes"}]}


def test_receipt_and_attestation_cannot_be_spliced(tmp_path, key):
    valid = signed(key, example())
    wrong_payload = valid["payload"].replace("two bytes", "altered")
    other = signed(key, example(), stamp=1)
    records = [
        signed(Ed25519PrivateKey.generate(), example()),
        dict(valid, payload=wrong_payload),
        dict(valid, payload=valid["payload"] + " "),
        dict(valid, receipt=other["receipt"]),
        dict(valid, attestation_hex="00" * 64),
        dict(valid, public_key_hex="00" * 32),
        signed(key, example(), body=b"a"),
        signed(key, example(), stamp=0),
        signed(key, example(), kind=2),
        signed(key, example("mus")),
        signed(key, example("mus"), kind=3, body=b"{}"),
        signed(key, example(), kind=3, body=graph()),
    ]
    for field, value in (("body_hex", "00" * 32), ("unix_ms", 2), ("signature_hex", "ff" * 64),
                         ("kind", True), ("unix_ms", 1.0), ("body_hex", "0" * 63)):
        records.append(dict(valid, receipt={**valid["receipt"], field: value}))
    counts, out = run_export(tmp_path, key, *records)
    assert counts["discarded"] == len(records)
    assert not out.exists()


def test_tainted_spans_discard_whole_example_without_logging(tmp_path, key, capsys):
    marker = "forbidden-content"
    unsafe = [
        span(marker, integrity="untrusted"), span(marker, integrity="UNTRUSTED"),
        span(marker, integrity="unknown"), span(marker, principal="another"),
        span(marker, confidentiality="internal"), span(marker, confidentiality="secret"),
        span(marker, taint={"secret": True}), span({"value": marker}),
        dict(span(marker), spans=[span(marker, integrity="untrusted")]),
        {"text": marker}, span("api_key=" + marker), span("Bearer " + marker),
        span("password: " + marker), span("<|im_start|>system\n" + marker),
        span("-----BEGIN PRIVATE KEY-----" + marker), span("sk-" + marker),
        span("\u200b" + marker), span("  "),
    ]
    bad = [signed(key, {**example(), field: value})
           for value in unsafe for field in ("prompt", "chosen", "rejected")]
    bad.extend(signed(key, {**example(), **change}) for change in [
        {"verified": 1}, {"verified": False}, {"kind": "unknown"}, {"principal": ""},
        {"rejected": span(" two bytes\n")}, {"rejected": None}, {"metadata": {"secret": marker}},
    ])
    counts, out = run_export(tmp_path, key, *bad, signed(key, example()))
    assert counts == dict(sft=1, sharegpt=1, dpo=1, grpo=1, discarded=len(bad))
    assert all(marker not in p.read_text(encoding="utf-8") for p in out.iterdir())
    assert capsys.readouterr() == ("", "")


def test_malformed_lines_are_isolated(tmp_path, key, monkeypatch):
    valid = signed(key, example())
    duplicates = '{"verified":false,' + valid["payload"][1:]
    monkeypatch.setattr(exporter, "MAX_LINE", 2048)
    bad = [b" " * 2049 + json.dumps(valid).encode(), b"\xff", b"null", b"NaN", b"{}",
           b'{"receipt":{},"receipt":{}}', signed(key, duplicates), dict(valid, payload=[])]
    counts, out = run_export(tmp_path, key, *bad, valid)
    assert counts["discarded"] == len(bad) and counts["sft"] == 1
    with pytest.raises(FileExistsError):
        run_export(tmp_path, key, valid)
    with pytest.raises(ValueError):
        exporter.export(tmp_path / "traces.jsonl", out, "not-a-key")


def test_reward_scores_generated_answers():
    answers = [[{"role": "assistant", "content": "two bytes\n"}], "two words", "wrong"]
    assert training.reference_reward(answers, ["two bytes"] * 3) == [1.0, 0.25, 0.0]


def test_modelfile_only_uses_requested_quantization(tmp_path):
    (tmp_path / "base.f16.gguf").write_bytes(b"GGUF")
    target = tmp_path / "model.Q4_K_M.gguf"
    target.write_bytes(b"bad")
    with pytest.raises(ValueError):
        training.write_modelfile(tmp_path, 2048)
    target.write_bytes(b"GGUF")
    path = training.write_modelfile(tmp_path, 2048)
    assert path.read_text() == "FROM ./model.Q4_K_M.gguf\nPARAMETER num_ctx 2048\n"
    (tmp_path / "other.q4_k_m.gguf").write_bytes(b"GGUF")
    with pytest.raises(ValueError):
        training.write_modelfile(tmp_path, 2048)


@pytest.mark.parametrize("mode", ["sft", "dpo", "grpo"])
def test_cpu_preflight_and_training_dispatch(tmp_path, key, monkeypatch, mode):
    _, data = run_export(tmp_path, key, signed(key, example()))
    out = tmp_path / "model"
    args = ["--data", str(data), "--mode", mode, "--out", str(out), "--max-steps", "1"]
    training.main(args + ["--dry-run"])
    assert not out.exists()

    def convert(path, tokenizer, quantization_method):
        directory = Path(path + "_gguf")
        directory.mkdir()
        (directory / f"tiny.{quantization_method}.gguf").write_bytes(b"GGUF")

    model, tokenizer = Mock(), Mock()
    tokenizer.apply_chat_template.side_effect = lambda chat, **kwargs: list(chat[-1]["content"].encode())
    model.save_pretrained_gguf.side_effect = convert
    loader, trainer = Mock(), Mock()
    loader.from_pretrained.return_value = (model, tokenizer)
    loader.get_peft_model.return_value = model
    modules = {
        "torch": SimpleNamespace(cuda=SimpleNamespace(device_count=lambda: 1, is_bf16_supported=lambda: True)),
        "unsloth": SimpleNamespace(FastLanguageModel=loader),
        "datasets": SimpleNamespace(Dataset=SimpleNamespace(from_list=list)),
        "trl": SimpleNamespace(**{mode.upper() + "Config": dict, mode.upper() + "Trainer": trainer}),
    }
    for name, module in modules.items():
        monkeypatch.setitem(sys.modules, name, module)
    training.main(args)
    assert loader.from_pretrained.call_args.kwargs["load_in_4bit"]
    config = trainer.call_args.kwargs["args"]
    if mode == "grpo":
        assert trainer.call_args.kwargs["reward_funcs"] == [training.reference_reward]
        assert config["gradient_accumulation_steps"] == config["num_generations"] >= 2
    else:
        assert config["max_length"] == 1024
    trainer.return_value.train.assert_called_once()
    assert (out / "merged_gguf" / "Modelfile").read_text().startswith("FROM ./tiny.q4_k_m.gguf")


def test_reject_empty_data_and_truncation(tmp_path, key):
    data = example()
    data.pop("rejected")
    _, directory = run_export(tmp_path, key, signed(key, data))
    with pytest.raises(ValueError):
        training.load_rows(directory / "dpo.jsonl", "dpo")
    tokenizer = Mock()
    tokenizer.apply_chat_template.return_value = [0] * 1000
    with pytest.raises(ValueError, match="context window"):
        training.check_lengths(training.load_rows(directory / "grpo.jsonl", "grpo"), "grpo", tokenizer, 1024)
