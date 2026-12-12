# SwarmOS

SwarmOS runs cooperating agents on one machine and records the evidence behind their decisions. A Go control plane schedules tasks, checks claims and coordinates side effects. A C++20 kernel supplies native storage, policy checks and isolated execution through a [versioned C interface](contracts/swarmos_abi.h).

The simplest way to see the distinction between completing a task and proving a claim is to run the Observatory. In the included case, two records say a release was approved. A correction disputes them. All seven tasks succeed, the verifier returns **CONTESTED**, and the outbox commits the digest of that decision. The release itself stays disputed.

## Run the Observatory

For offline playback, open [web/index.html](web/index.html) directly in a browser. Select **Claim graph**, inspect the correction and compare its quoted bytes with the source. Use the timeline to replay the decision. Moving through the timeline leaves the workspace unchanged.

For a live session, install Go 1.22 or newer and run these commands from the repository root.

```sh
go -C controlplane test -tags=nocgo ./...
go -C controlplane run -tags=nocgo ./cmd/swarmd -scenario -web ../web/index.html
```

Open [127.0.0.1:8787](http://127.0.0.1:8787/). The daemon runs the synthetic case once at startup and streams its recorded events to the page. Stop it with Ctrl+C. This example needs no model account or external service.

The portable build implements the wire protocol in Go. It snapshots regular files and directories into bounded memory for the lifetime of a handle. Restore replaces the workspace contents. Use the native build for crash-atomic workspace exchange and confined execution receipts.

## What gets checked

| Workflow | Failure the check addresses | SwarmOS behavior |
| --- | --- | --- |
| Parallel tasks | Two workers modify the same resource | The scheduler checks dependencies. Cooperating workers can lease ports, schemas, files and symbols. |
| Evidence synthesis | Scouts repeat a shared source | Each scout submits privately. The collector waits for every submission and the auditor caps the influence of related sources. |
| Claim review | A quote changes or a correction contradicts a claim | The verifier checks source hashes and byte spans, propagates invalidations and checks a minimal conflict witness. |
| Statistical acceptance | A weak score ties the cutoff | A score must strictly exceed the calibrated threshold. Ties and insufficient calibration yield **ABSTAIN**. |
| Code integration | Edits merge cleanly but break behavior | The merge coordinator requires both compile and test gates before it returns a successful candidate. |
| Side effects | A retry repeats a mutation | Signed intents bind the ordered batch. Participants receive deterministic keys and must persist deduplication across restarts. |

**VERIFIED** describes a decision under the supplied graph, scoring rule and calibration data. A correct byte span establishes what a source said. Source accuracy and calibration quality still require independent review.

## Build the native kernel

Use a checkout containing both `engine/` and `controlplane/`. The following commands target Ubuntu 24.04 with Go 1.22 or newer. Execution tests require Linux with Landlock ABI 3 or newer, seccomp and `/usr/bin/python3`. Build on a Linux filesystem, including when using WSL.

```sh
sudo apt-get update
sudo apt-get install -y cmake g++ make pkg-config libssl-dev libseccomp-dev nlohmann-json3-dev python3-jsonschema python3-pytest nodejs
python3 contracts/verify.py
cmake -S engine -B engine/build -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=ON
cmake --build engine/build --parallel 2
ctest --test-dir engine/build --output-on-failure --no-tests=error
python3 -B eval/kernel_formal/run.py --build-dir engine/build --verify-only
CGO_ENABLED=1 go -C controlplane test -tags=nocgo -race ./...
CGO_ENABLED=1 go -C controlplane test -race ./...
CGO_ENABLED=1 go -C controlplane run ./cmd/swarmd -scenario -web ../web/index.html
```

The native bridge links `engine/build/libswarmos_kernel.a`. Rebuild the archive after kernel changes. When retesting a changed archive, use `go -C controlplane test -a -race -count=1 ./...` to force a fresh link.

Run `make verify` from a combined checkout for all local checks, including the separate sanitizer build, both Go race suites, Python tests, formal kernel checks and inline JavaScript parsing. The formal runner requires Python 3.10 or newer and leaves the recorded benchmark results unchanged.

## Local API and tools

The daemon listens on loopback. Local clients can read retained events at `GET /api/events?after=0` and subscribe at `/api/ws?after=0`. The sequence number lets clients resume after a disconnect. Treat claim text, quotes and other published telemetry as visible to local readers.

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

Run the following in the same shell with the daemon listening. Watch the live graph while it processes the records. This small synthetic example deliberately supplies opposing statements. A successful response contains a `CONTESTED` verdict, the SHA-256 digest of the local audit record and a snapshot root.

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

## Reproduce the measurements

In [ten native runs](results/e2e_benchmarks.json), the median time to merge, compile and test three edits was **255.904 ms**. The seven-task research case took **10.517 ms** at the median, including a checkpoint. Both workloads ran locally in Linux under WSL2 without inference or network retrieval. See [benchmark methodology](BENCHMARKS.md), [system design](ARCHITECTURE.md) and [failure analysis](POSTMORTEM.md).

On a separate 16-CPU system, the [kernel workload](results/kernel_benchmarks.json) processed **11,295.3 jobs/s**. Demand-only caching took 13.875 ms for 2,688 requests. Speculative prewarming took 15.986 ms including preparation, and uncached execution took 26.428 ms.

The benchmark merges three independent Go edits, compiles the result, runs its tests and executes the research case. The replay comes from a separate untimed execution. Open it with **Open replay** in the Observatory.

```sh
go -C controlplane run -tags=nocgo ./cmd/bench -runs 10 -output ../results/portable.json -replay ../results/replay.json
python3 -m pytest -q eval/research_ablation
python3 eval/research_ablation/hidden_profile_eval.py --seed 20261211 --cases 2000 --calibration 1000 --output results/hidden_profile.json
```

After building the native archive, use `CGO_ENABLED=1 go -C controlplane run ./cmd/bench -runs 10 -output ../results/native.json` to measure the linked build. Each report records the build mode and raw timings.

The Python experiment gives five scouts a common observation and a private observation each. Every method gets one audit read. Adversarial review retrieves two additional observations when the first check disagrees with the provisional answer. The experiment uses two independent calibration sets of 1,000 cases each and evaluates all four methods on the same 2,000 synthetic cases.

| Method | Correct before abstention | Accuracy | Correct on 497 hidden cases | Mean audit reads |
| --- | ---: | ---: | ---: | ---: |
| Repeated common observation | 1,556 | 77.80% | 159 | 1.000 |
| Blind pooling | 1,780 | 89.00% | 449 | 1.000 |
| Adversarial review | 1,625 | 81.25% | 222 | 1.782 |
| Blind pooling and adversarial review | 1,823 | 91.15% | 452 | 1.685 |

On hidden cases, the common observation was wrong and the private observations collectively favored the truth. The combined method recovered 293 more of these cases than the baseline. Across all cases it used 68.5% more audit reads. These results measure aggregation and retrieval on generated signals with known reliabilities. They do not establish performance on live sources or deployed models.

## License

[MIT](LICENSE), copyright 2026 Eljo Mustafaj.
