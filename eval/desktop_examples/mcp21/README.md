# Two independent, connected agents

Captured on Windows with the SwarmOS desktop UI and two local test servers.
Both agents chose the same MCP tool name on distinct destinations. Alpine
returned three readings totaling 45. Harbor returned four totaling 63. The
servers required both handlers to enter before either returned. One spoke
the 2025 handshake protocol and the other used 2026 per-request metadata.

The test operator scripted only four exact synthetic prompts inside the new
test process. No provider or model was used. The local client signed ten
observations with a software Ed25519 key. The separate measurement file
reports server timing without a signature. This capture does not attest to
hardware, prove a human approved the calls, or verify any external effect.

## Recheck the pinned capture

Use a trusted checkout with Python, cryptography and jsonschema. From the
repository root, run

```sh
python eval/desktop_examples/check_mcp.py eval/desktop_examples/mcp21/run eval/desktop_examples/mcp21/pin.json
```

The plan was captured before approval. The pin adds the resulting anchor,
the two independent local server responses, and server timing. Preserve
the pin digest independently of the files when verifying a transfer.

| Binding | SHA-256 |
| --- | --- |
| Approved plan | `498928e02f9892609f486929670509db288b9af6a6ac403e32b0a6d72eb299ef` |
| Independent test pin | `0a642260bc52f350619d96363886ee98635476e0b463e8a3544f15a38b493ece` |
| Tested desktop executable | `f13b02f9a9c87265c83207ac5c906dfd9a8294872880ce2124fae80c164fe73c` |

The executable hash identifies this test build. A new run assigns fresh
connection IDs, ports, signing identity, nonce and approval hash. The
servers do not need to be running to verify this saved capture.
