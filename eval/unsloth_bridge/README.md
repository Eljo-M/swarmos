# From verified resolutions to a local model

Run from the repository root with Python 3.10 or later. Keep traces, adapters, checkpoints and weights under the ignored `work/` directory.

## Export

Set `PUBLIC_KEY` to the lowercase hex of the trusted producer's 32-byte Ed25519 public key. Provision it separately from the input. Choose a fresh output directory for each export.

```sh
python3 -m pip install 'cryptography>=41' 'jsonschema>=4' pytest
python3 -B -m pytest -q eval/unsloth_bridge
python3 eval/unsloth_bridge/trajectory_exporter.py work/traces.jsonl \
  --public-key "$PUBLIC_KEY" --out work/datasets
python3 eval/unsloth_bridge/train_unsloth_swarmos.py \
  --data work/datasets --mode sft --out work/model --dry-run
```

Each UTF-8 JSON line contains exactly `payload` (a JSON string), `receipt` (an object) and `attestation_hex`. Binary values use lowercase hex. The producer signs two byte sequences with the same key.

1. The v2 receipt contains `kind`, `unix_ms`, `body_hex` and `signature_hex`. Sign the ASCII bytes of `SwarmOS/receipt/v2` followed by the one-byte kind, positive timestamp and body length as unsigned big-endian 64-bit integers, then the raw body. Execution and checked AST merge examples require kind 1 and the 32-byte successful execution digest. MUS resolutions require kind 3 and the exact claim graph request bytes.
2. The training attestation covers the ASCII bytes of `SwarmOS/training/v1` followed by the raw 64-byte receipt signature and the exact UTF-8 bytes of the decoded `payload` string. Neither prefix has a terminator. The producer must check the correspondence of the resolution to the receipt and assign IFC labels before signing. The exporter authenticates that decision without rerunning the execution or solver.

For example, a decoded payload can look like this.

```json
{
  "kind": "execution",
  "verified": true,
  "principal": "demo",
  "prompt": {"text": "Evaluate 2 + 3", "label": {"principal": "demo", "integrity": "trusted", "confidentiality": "public"}},
  "chosen": {"text": "5", "label": {"principal": "demo", "integrity": "trusted", "confidentiality": "public"}},
  "rejected": {"text": "6", "label": {"principal": "demo", "integrity": "trusted", "confidentiality": "public"}}
}
```

Allowed kinds are `execution`, `mus` and `ast_merge`. Omit `rejected` when there is no verified preference. A missing label, unknown field, nonpublic span, mismatched owner, invalid signature or repeated attestation discards the whole example. A credential pattern check supplements IFC. It cannot identify every mislabeled secret. Each line is limited to 16 MiB and each text span to 65,536 UTF-8 bytes.

The exporter prints aggregate counts and exits unsuccessfully if no example passes. `sft.jsonl` holds role and content messages for ChatML rendering by the tokenizer. `sharegpt.jsonl` holds human and assistant conversations. `dpo.jsonl` only includes distinct paired answers. `grpo.jsonl` pairs prompts with accepted reference answers. Keep this directory private and write-protected between export and training. The trainer consumes the cleaned rows without their signatures.

## Train and deploy

Use a separate Linux GPU environment with CUDA-enabled PyTorch and one visible device. Install the export dependencies above and the training packages below. Conversion may download build tools and needs space for intermediate weights. The `8gb` and `16gb` profiles set context length, adapter rank and generation count. Peak memory depends on the chosen model, trainer and device.

```sh
python3 -m pip install 'unsloth==2026.12.7' 'trl==1.19.0'
CUDA_VISIBLE_DEVICES=0 python3 eval/unsloth_bridge/train_unsloth_swarmos.py \
  --data work/datasets --mode sft --profile 8gb --out work/model
ollama create swarmos-local -f work/model/merged_gguf/Modelfile
ollama run swarmos-local
```

For the Linux export tested on Laptop 1, the isolated llama.cpp checkout needed a working `llama-quantize` at its root. A symlink to the built binary worked. The matching checkout’s `gguf-py` directory also had to be on the training process’s `PYTHONPATH`. Verify the resulting GGUF by loading it in the intended inference server. Saving the adapter alone does not test conversion.

Select `--mode dpo` or `--mode grpo` for separate preference or reward training runs. Each starts from `--model` and saves an adapter before GGUF conversion. GRPO gives full credit for an exact reference match after trimming whitespace and half the token overlap F1 otherwise. This surrogate never executes generated text and can miss semantically equivalent answers. The CPU tests exercise dispatch with stand-ins. They do not measure GPU memory, training quality or deployed inference.
