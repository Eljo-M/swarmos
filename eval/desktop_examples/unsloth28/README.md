# Unsloth Studio and Windows chat

The Tauri app discovered one loaded Qwen2.5 0.5B model in an isolated Unsloth Studio session. It sent the public arithmetic question in `evidence/turn.json` and displayed the returned digit. The test used a one-shot loopback broker accepting two catalog reads and one predeclared completion. It passed the inference payload to Studio through an isolated Linux service. See [the lab notes](../../../desktop/UNSLOTH_LAB.md) for scope.

From the repository root, with the desktop verification dependencies installed, run

```powershell
python -B eval/desktop_examples/check_solo.py eval/desktop_examples/unsloth28/evidence eval/desktop_examples/unsloth28/pin.json --algorithm ES256-TPM-PCP
python -B eval/desktop_examples/test_check_solo.py
```

The signed chain covers the conversation plan, request before the endpoint adds the tool setting, and exact response text. The verifier reconstructs the extra `enable_tools: false` field for comparison with the observer's HTTP body digest in `lifecycle.json`. The separate log records service shutdown and key revocation. No bearer token or private key belongs in this directory.

Treat this as a regression fixture. Pin the signed final digest and public verification key via a separate trusted channel for a new recording. The app signs its own observations. It does not attest to the remote model's weights, the absence of server-side tools, correctness of other answers, or hardware provenance. A single inference does not establish training support.
