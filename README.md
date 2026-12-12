# SwarmOS

[![SwarmOS verification](https://github.com/Eljo-M/swarmos/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Eljo-M/swarmos/actions/workflows/ci.yml) · [Paper (PDF)](paper/swarmos_paper.pdf) · [Read on GitHub](paper/PAPER.md) · [Architecture](ARCHITECTURE.md) · [Benchmarks](BENCHMARKS.md) · [Postmortem](POSTMORTEM.md)

SwarmOS runs cooperating agents on one machine. Use the [Windows application](desktop/) for tasks and the [daemon inspector](web/index.html) to explore kernel events. A Go daemon schedules work and a C++20 Linux kernel can sign execution results, check claims and restore a workspace.

**Try the daemon inspector offline.** Open [web/index.html](web/index.html) from your checkout in a recent browser. It starts paused at the end of a [44-event demonstration](results/e2e_benchmarks.json). Press Play to read the log, filter by task, or drag the timeline to event 19. Two records claim approval and a correction disputes it. The verifier returns `CONTESTED`. The outbox commits the audit digest while the release remains disputed.

Choose **View graph** for the claim graph, the blocked credential export and the execution receipt. From event 39 onward, select **Check signature**, then **Change one byte** to check an altered copy. Compare the signing key with the one from your trusted producer before relying on a signature. Playback advances at reading speed and shows the recorded timestamps. Scrubbing changes only the view. To inspect a running daemon, serve the page through swarmd and choose **Connect live** in the graph view.

## Start the local desktop

The Windows app and portable Go daemon support replay and live local tasks. Choose Linux to run the signed demonstration from scratch. Run source commands from the repository root with Go 1.22 or newer.

### Windows app

Open **Workspace** to run a local project handoff. Select **Try example** for three notes and a time sheet, or **Choose files** to select your own local text files. Review the exact destination and proposed report, then confirm **Create files** in the Windows dialog. The app creates a fresh folder next to the inputs. It compares the copies against the original hashes and can open the result in Explorer and Notepad. See the [Windows guide](native/app/README.md) for supported inputs, stop behavior and tests.

**Ask the swarm** opens six-role drafting. **Models** selects a local server or GGUF. **Dock** toggles a floating Windows control strip. **Ctrl+K** finds commands. Browser replay stays available in **Inspect a signed run**.

Extract the Windows app bundle and open **SwarmOS.exe**. Keep its companion files together. The app requires 64-bit Windows, .NET Framework 4.8 and the WebView2 Runtime. It starts a portable daemon on loopback and supplies the private desktop code automatically. Continue to [New task](#run-a-live-local-task) to use a local model.

From a source checkout, use Windows PowerShell. The first build downloads and checks the pinned WebView2 package, builds the launcher and compiles the Go daemon with `-tags=nocgo`.

```powershell
.\Start-SwarmOS.ps1
```

For optional Windows editor integration, launch `.\SwarmOS.exe --native` from the app bundle or `.\Start-SwarmOS.ps1 -NativeMode` from source. Run as a regular user. In the companion choose **Open scratch**, hover over the text field, press **F8** and select **Arm**. After a live task, open **Results** and choose **Request Windows approval**. Read the exact excerpt in the companion and choose **Append once** or **Deny**.

Keep the editor still and unchanged. **Disarm** releases it. **STOP** or **Esc** ends the companion session and discards the scratch editor. Use a disposable document if trying a compatible, unelevated Notepad control. The [companion guide](native/windows/README.md) explains target restrictions and uncertain writes.

### Linux or WSL2 with native verification

Use a Linux filesystem and a non-root account. The kernel needs seccomp, Landlock ABI 3 or later, `openat2`, `renameat2` and directory exchange. On Ubuntu 24.04, install the build and test dependencies once.

```sh
sudo apt-get update
sudo apt-get install -y golang-go cmake ninja-build g++ make pkg-config libssl-dev libseccomp-dev nlohmann-json3-dev python3-cryptography python3-jsonschema python3-pytest nodejs
```

```sh
make demo
```

This builds the Linux kernel and daemon and runs the [demonstration](controlplane/internal/router/showcase/demo.go) in a fresh temporary workspace. Watch two fixed Go edits merge, a prompt injection fail the information-flow check and an isolated arithmetic assertion receive an Ed25519 receipt. The daemon verifies the signed snapshot root, restores `grid.go` and checks its bytes. The browser plays back the completed run. No model is required.

Open the printed address, normally [127.0.0.1:8787](http://127.0.0.1:8787/). Keep the terminal open and the private desktop code to yourself. Stop the daemon with Ctrl+C.

The [original kernel guide](docs/KERNEL_SPEC.md) describes the base v1 interface. The [current header](contracts/swarmos_abi.h) adds v2 Ed25519 signatures and online adaptive conformal inference (ACI) while preserving the v1 entry points. See the [Linux SDK and signed calls](ARCHITECTURE.md#linux-sdk-and-signed-calls) for build and trust boundaries.

### Portable Go launch

```sh
go -C controlplane run -tags=nocgo ./cmd/swarmd -desktop -web ../web/index.html
```

Open the URL printed by the daemon. Use its private desktop code for live tasks. This mode skips the C++ build. It can verify a recorded receipt but cannot run the confined assertion. Portable snapshots live in memory until the handle closes. A restore still replaces workspace files.

## Run a live local task

1. Use a trusted local chat server with remote forwarding disabled. The Windows app can use an optional CPU runtime at `runtime/llama-server.exe` alongside `models/*.gguf`. When both are present the launcher loads the first local model in filename order. In **New task**, select **Choose a GGUF file** to switch models. A source checkout needs a separately installed server or a runtime and model placed alongside the built app under `work/app/`.
2. Select **New task**. In a browser, enter the private desktop code from the terminal. If you configured `SWARMOS_TOKEN` yourself, use it in place of the generated code. The Windows app handles the desktop code for you.
3. Select a local server and check its loopback origin. Enter a server API key in the masked field only if that server requires one. This key goes to the selected server for discovery and inference. Keep it separate from the desktop code. Select **Find models** and pick a local model.
4. Try “Design an integer range check, show a boundary case and write a test.” Select **Start swarm**. Follow the six roles through planning, two drafts, a critique, an example and a final review. Read the drafts in **Results**. All roles share one model. Their text is unverified and they have no tools or web access.

| Protocol | Example origin | Discovery | Streaming chat |
| --- | --- | --- | --- |
| Studio API (SSE) | `http://127.0.0.1:8888` | `GET /v1/models` | `POST /v1/chat/completions` with usage |
| NDJSON | `http://127.0.0.1:11434` | `GET /api/tags` | `POST /api/chat` |
| SSE | `http://127.0.0.1:8080` | `GET /v1/models` | `POST /v1/chat/completions` with usage |

For a separately installed server, run one of the following commands in a second terminal. Choose a model with a chat template and space for the session's 8,192-token context budget. Replace the example paths with your own weights.

```sh
OLLAMA_NO_CLOUD=1 OLLAMA_HOST=127.0.0.1:11434 ollama serve
```

```sh
llama-server -m /path/to/model.gguf --alias local --host 127.0.0.1 --port 8080 -c 8192
```

```sh
vllm serve /path/to/model-directory --served-model-name local --host 127.0.0.1 --port 8080 --max-model-len 8192
```

If discovery fails, check the origin, protocol and catalog from the daemon's environment. The [live session](controlplane/internal/router/session/) sends prompts and responses over a private request stream, outside public event history. An unavailable model fails the job. Only the fixed Linux demo can substitute a recorded arithmetic answer. To try live arithmetic at startup, run `SWARMOS_PROTOCOL=sse SWARMOS_ORIGIN=http://127.0.0.1:8080 SWARMOS_MODEL=local make demo`. The model's prediction never becomes executable code.

## From a signed example to a local model

For a CPU-only walkthrough on Linux, start a fresh demo with an unused trace path. The optional export contains a curated arithmetic example with a verified answer and a known wrong alternative. It excludes model output and desktop conversations.

```sh
mkdir -p work
SWARMOS_TRACE_OUT=work/demo.jsonl make demo
```

In another shell at the repository root, run the following line, paste the **demo Ed25519 public key** printed by that invocation and press Enter. Keep it separate from the desktop access code.

```sh
read -r PUBLIC_KEY
```

The exporter checks the receipt, the signed training payload and every span's integrity, confidentiality and owner. Use a fresh dataset directory.

```sh
python3 eval/unsloth_bridge/trajectory_exporter.py work/demo.jsonl \
  --public-key "$PUBLIC_KEY" --out work/datasets
for mode in sft dpo grpo; do
  python3 eval/unsloth_bridge/train_unsloth_swarmos.py \
    --data work/datasets --mode "$mode" --out "work/$mode" --dry-run
done
```

The [training guide](eval/unsloth_bridge/README.md) covers execution, conflict and merge examples, trust labels and the optional single-GPU workflow. Use a reviewed dataset for real training. Install the documented GPU dependencies separately, choose `sft`, `dpo` or `grpo` and run without `--dry-run`. This example trains a low-rank adapter on a 4-bit base and registers its converted GGUF with a local server.

```sh
CUDA_VISIBLE_DEVICES=0 python3 eval/unsloth_bridge/train_unsloth_swarmos.py \
  --data work/datasets --mode sft --profile 8gb --out work/model
ollama create swarmos-local -f work/model/merged_gguf/Modelfile
```

Refresh the model picker and select the new local model. Hardware profiles tune training settings. Peak memory depends on the model and trainer. The [recorded walkthrough](results/e2e_benchmarks.json) covers export and dry-run loading only. GPU optimization, conversion and the quality of a tuned model remain unmeasured.

## What the measurements establish

| Experiment | Observed result | Scope |
| --- | --- | --- |
| Native workflows | 456.473582 ms median for coding and 12.896272 ms for research | Ten paired fixtures without inference |
| Local routing | 8 of 12 exact answers, 108.248113 ms median live latency | One CPU model and a short integer-answer panel |
| Signed receipts | 1,000 valid signatures accepted and 1,000 altered inputs rejected | Synthetic digest checks through the bridge |
| Distribution shift | 10,842 false accepts in 120,000 shifted trials at a 0.09 adaptive target | Immediate labels, with 20,347 supported probes accepted |
| Asynchronous prefetch | 1.645890x elapsed speedup at 10 ms simulated tool delay | Opt-in kernel experiment with overlapping review time |

[Control-plane data](results/e2e_benchmarks.json) and [kernel data](results/kernel_benchmarks.json) come from different machines. The [full matrix and reproduction commands](BENCHMARKS.md) include the slower serial prewarming result and the cost of stricter calibration.

Run `make test-portable` for the Go mirror. On the Linux setup above, `make verify` runs the race suites, kernel tests, sanitizers, Python checks, reference comparisons and inline JavaScript parsing. The [CPU CI workflow](.github/workflows/ci.yml) uses local HTTP fixtures and excludes model weights.

| CI configuration | Checks |
| --- | --- |
| Portable | Contract vectors, Go race tests, HTTP mocks, research and export tests, inline JavaScript |
| Linux Release | Unit tests and simulations, native Go race tests, ACI comparison and kernel reference checks |
| Linux Debug | Unit tests and simulations with address and undefined behavior sanitizers |

## Local API and tools

Use a separate daemon for API experiments. Stop the demo first to release its port. Local clients can read retained events at `GET /api/events?after=0` and subscribe at `/api/ws?after=0`. The sequence number lets clients resume after a disconnect. Treat claim text, quotes and other published telemetry as visible to local readers.

To enable control requests, start the daemon with a fresh secret. This shell example keeps the generated value out of the command history.

```sh
export SWARMOS_TOKEN="$(python3 -c 'import secrets; print(secrets.token_hex(32))')"
go -C controlplane run -tags=nocgo ./cmd/swarmd -web ../web/index.html &
```

Send `Authorization: Bearer` followed by the token and use `Content-Type: application/json` on control requests. Keep the token out of URLs and replay files.

| Route | JSON body or protocol |
| --- | --- |
| `POST /api/research` | Runs a local research job from supporting records, challenges and calibration data. |
| `POST /api/verify` | `graph`, `target` and `gate` containing `alpha`, `calibration` and `score` |
| `POST /api/checkpoint` | `{}` returns a snapshot root |
| `POST /api/restore` | `root` selects a previously saved snapshot |
| `/mcp` | Authenticated MCP session for the `conformal_gate` tool |

The daemon creates a temporary workspace by default. For native recovery tests, give `-workspace` a dedicated directory. Restoring can replace its contents. Keep unrelated files outside it.

For MCP over standard input and output, run `go -C controlplane run -tags=nocgo ./cmd/swarmd -stdio`. Use `-unix` with a private socket path for Unix domain sockets. Each mode runs separately from HTTP.

### Submit a local research job

Run the following in the same shell with the daemon listening. Open **Inspector** to watch the graph. This small synthetic example deliberately supplies opposing statements. A successful response contains a `CONTESTED` verdict, the SHA-256 digest of the local audit record and a snapshot root.

```sh
python3 - <<'PY'
import hashlib
import json
import os
import urllib.request

def record(key, text):
    raw = text.encode("utf-8")
    return dict(id=key, source_url=f"https://{key}.example.invalid/log",
                fetch_timestamp="2026-01-01T00:00:00Z",
                source=text, sha256=hashlib.sha256(raw).hexdigest(),
                byte_start=0, byte_end=len(raw), quote=text)

question = "The gate is open."
job = dict(text=question, supporting=[record("log", question)],
           challenges=[record("inspection", "The gate is not open.")],
           alpha=0.25, calibration=[0.25, 0.5, 0.75])
req = urllib.request.Request("http://127.0.0.1:8787/api/research",
    data=json.dumps(job).encode(), headers={
        "Authorization": "Bearer " + os.environ["SWARMOS_TOKEN"],
        "Content-Type": "application/json"})
with urllib.request.urlopen(req, timeout=15) as response:
    print(json.load(response))
PY
```

Supply only material suitable for local readers. The API publishes identifiers, quotes, timestamps, source origins and digests. It never retrieves the URLs. A supporting statement must be the whole source and exactly match the claim. A challenge can quote a complete line of a larger source. Use independent unsupported examples and a frozen scoring rule for actual calibration. The three scores above only exercise the interface.

## Contributors and license

Eljo Mustafaj <mustafajeljo@gmail.com> and [Frensis (Frensissss)](https://github.com/Frensissss). [MIT](LICENSE), copyright 2026 Eljo Mustafaj.
