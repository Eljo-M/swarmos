# Two local models, four requests

The private Windows preview at 05f2596cc65fbe459f08f4568ac34b000c3157a9 ran a synthetic community event request on real bundled models. No source documents or credentials were involved. The test invoked the native conversation command. Nothing was sent or scheduled. The assignment pair was chosen by the planner. A smaller worker repeated some of its draft. The final answer differs from the drafts and should be read separately.

| Phase | Selected model | Calls |
|---|---|---:|
| Plan | Qwen3.5 4B Q4_K_M | 1 |
| Two assignments | Qwen2.5 0.5B Instruct Q4_K_M | 2 |
| Final reply | Qwen3.5 4B Q4_K_M | 1 |

In this run the app observed 20.918 seconds to return. Worker requests were pending together for approximately 4.7 seconds. This is a timing observation from the test, outside the signed data. It does not measure simultaneous GPU kernels.

## Recheck

From the repository root with the verifier dependencies installed, run

```text
python eval/desktop_examples/check_roles.py eval/desktop_examples/roles26/evidence eval/desktop_examples/roles26/pin.json --algorithm ES256-TPM-PCP
python eval/desktop_examples/test_check_roles.py
```

Pin the trusted revision and signing profile independently before verifying a copy. The pin was assembled from the IPC result, original user request, coordinator instructions and a separate local catalog lookup for the same bundled files. The app generated the challenge. This fixture is for reproducibility. It is not an external challenge issued by a relying party.

The independent checks cover all twelve signatures, hashes, Merkle commitments, policy and approved route identifiers, exact prompt, accepted assignments, per-role call counts, both returned worker drafts and the final answer. They do not certify what weights a model host loaded, the contents of every private prompt, hardware origin or factual correctness. The labels and observed request totals are signed application reports.

Both file digests were also checked locally against the release inputs.

| File | SHA-256 |
|---|---|
| Qwen3.5-4B-Q4_K_M.gguf | 00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4 |
| Qwen2.5-0.5B-Instruct-Q4_K_M.gguf | 74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db |
| SwarmOS.exe | 00db6d50edaedc5e3464a4ad7d8f67cc52a845959af7d2c349a9d9b1d955cdca |
