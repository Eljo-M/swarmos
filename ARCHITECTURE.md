# SwarmOS architecture

SwarmOS separates **what should run**, **what the evidence supports**, and **what effects are allowed**. Those questions have different failure modes. In the built-in research scenario, all seven tasks can succeed, the answer can remain `CONTESTED`, and a local audit transaction can still commit. That transaction records a digest of the decision. It grants no permission to publish the claim.

## Choose a workflow

| Workflow | Inputs and execution | Evidence and effects |
| --- | --- | --- |
| Browser playback | The [daemon inspector](web/index.html) displays a bundled recording, an imported event file or retained daemon events. | The inspector can check an execution signature with Web Crypto. Moving a panel or the timeline changes only the view. |
| Native demonstration | `make demo` starts a Linux daemon with `-demo` in a fresh workspace. Fixed Go edits and a compiled arithmetic assertion execute locally. | The kernel signs the execution and a checkpoint. The daemon verifies both and checks the restored bytes. |
| Live model review | `-desktop` and `-demo` expose a private task stream. A local server runs six bounded roles over one prompt. | Generated drafts and the final review are untrusted text. The optional Windows companion requires separate approval for each append. |
| Evidence review | A caller submits source bytes, claims and gate inputs, or uses the deterministic research scenario. | The verifier checks digests, quotations, conflicts and calibrated cutoffs. Public events can include excerpts. |
| Training export | A trusted producer signs a resolution, its labels and the linked execution or graph receipt. | The exporter rejects invalid rows before writing datasets. Model training is a separate, optional step. |

### Browser and daemon

The daemon inspector is separate from the Windows application and the public website. Its movable panels show task states and a filterable event log. Playback advances at reading speed with the recorded timestamps visible. The log provides no pointer coordinates or clicks. The graph view exposes dependencies, claims, information-flow denials, outbox state, checkpoints and proof events. The [demo record](results/e2e_benchmarks.json) includes 44 events, with ordinary task transitions alongside signed evidence. The operator can choose **Connect live** from the graph view when serving the page through swarmd.

The [native demonstration](controlplane/internal/router/showcase/demo.go) runs before the daemon starts serving requests. It routes an arithmetic prediction, runs the research scenario, joins an untrusted instruction with a secret label and checks that egress fails even for a delegated destination. Two fixed edits change the row and column declarations of `grid.go`. The host compiler checks the merge and array sizes. A separate confined assertion checks `6 * 7 = 42`. Its result drives a signed example and illustrates a calibration update for the known false alternative. Finally, the daemon signs a copy-on-write root, edits the file, verifies the earlier root on restore and compares bytes. Generated model text never enters the compiler, jail or trusted training record.

The signature control checks the recorded execution digest against the public key carried by the run. Check that key against the trusted producer's value from an independent channel. A replacement recording can include a replacement key. An authenticated digest alone cannot establish the provenance of an entire recording.

### Live review on one local server

[Desktop requests](controlplane/cmd/swarmd/desktop.go) use a bearer credential, same-origin POSTs and JSON. The [session](controlplane/internal/router/session/session.go) refreshes the model catalog before sending task text. It excludes known remote identifiers and conflicting aliases. The operator must still trust the local server, disable remote forwarding and account for any server-side logging. Use the optional masked API key for a local server that authenticates catalog and inference requests. Keep it distinct from the daemon credential.

```mermaid
flowchart LR
  P[Planner] --> A[First draft]
  P --> B[Alternative]
  A --> C[Critique]
  B --> C
  A --> D[Worked example]
  B --> D
  C --> E[Final review]
  D --> E
```

Both downstream roles receive both drafts. Each parent contributes at most 640 UTF-8 bytes, trimmed at a code point boundary. The orchestrator runs up to two callbacks concurrently. One live job can run per daemon, with a five-minute request deadline. A task and each generated text have separate 2,048-byte limits. Each generation reserves up to 128 output tokens within the 8,192-token session budget. These are implementation limits, independent of the server's actual capacity.

The daemon streams provisional text and task transitions as NDJSON to the requesting client. Private prompts, drafts and proposals stay out of the public event history. This workflow never substitutes a recording or dispatches a remote request when a model is unavailable. Model roles can repeat the same errors. Their agreement provides no claim certificate.

### Windows app

The [launcher](native/app/Launcher.cs) hosts the same HTML in WebView2. Its [service manager](native/app/LocalServices.cs) starts `swarmd` with a free loopback port and removes any inherited `SWARMOS_TOKEN` from the child environment. A private pipe carries the generated desktop code to the launcher. It passes the code to the local page over WebView messaging. The launcher restricts navigation and resource requests to the local desktop. A standalone browser session instead requires the operator to enter the desktop code.

With a local CPU runtime installed, the app can start a GGUF model on a separate loopback port. It checks server readiness and supplies that origin to the picker. Loading a different file replaces the app-managed server. Closing the app retires child processes through a Windows job object. A separately launched server has its own lifetime. Only load trusted runtime files and weights. The Linux confinement profile does not apply to a Windows inference process.

### Windows editor integration

The Windows companion is opt-in. The [Go focus bridge](controlplane/internal/kernelbridge/focus/focus.go) uses redirected process pipes to serialize proposals to the [operator panel](native/windows/Panel.cs). Each proposal comes from a completed role. The daemon collapses whitespace, keeps a printable excerpt up to 160 UTF-16 units and issues an opaque, single-use ID. A new run clears earlier proposals. A browser request identifies a proposal. The operator selects the target and authorizes the actual write in the companion.

The [target checker](native/windows/Target.cs) supports the companion's disposable scratch field and compatible writable Notepad controls from the same Windows session and user. Arming reads the current text as a baseline. The checker verifies the process, control identity, bounds and text before appending. The editor must expose a writable UI Automation value and fit the 8,192-unit limit. Some Notepad versions expose different controls. Use the scratch field when selection fails.

Approval expires after 45 seconds. The companion writes the previous value plus the approved excerpt and reads back the result. The read, check and write are separate operations. Keep other editors and writers away from the document. If confirmation fails, inspect the document before rearming. A stop cannot retract a completed edit. Only role and fixed status information reaches public telemetry. Overlay markers provide visual feedback. They do not drive the mouse or grant general desktop access.

## A research run through the system

The [scenario](controlplane/internal/workflow/scenario.go) is a small, reproducible path through the control plane. Start the daemon with `-scenario` to watch it in the Inspector.

1. A planner supplies a question. Two scouts validate their own evidence and submit through write-only callbacks. Neither callback can inspect the other submission.
2. A resolver waits for the complete roster. The auditor combines the observations using host-registered scout and source identities. The resolver creates a claim with two evidence references.
3. An adversarial search finds a byte-verifiable opposing statement in the local fixture corpus. It adds a separate claim and contradiction edges. The verifier asks the kernel for invalidations and a conflict witness, then checks the returned witness against the graph.
4. The verifier records a contested decision. A separate egress check rejects the internal label for an external destination. No external request is sent.
5. The audit task prepares and commits a signed local mutation, reads the decision digest back, and asks the workspace handle for a checkpoint. The example's in-memory audit store and the kernel workspace have separate lifetimes.

The standalone scenario uses deterministic callbacks over local records. Model selection and web retrieval play no part in it.

The same scheduler accepts authenticated jobs with one to 32 complete supporting statements and up to 128 challenge records. The caller supplies the local corpus. The server groups supporting URLs by normalized hostname for scoring and limits a challenge pass to four distinct matching records. A hostname is only a proxy for independent authorship. The lower-level auditor accepts explicit ownership groups when an application has better information. Control requests share a lock so a restore cannot interleave with a verification job.

## Boundaries and ownership

| Boundary | Responsibility | Caller obligation |
| --- | --- | --- |
| [Contracts](contracts/swarmos_abi.h) | C ABI v1 with additive v2 functions, five JSON schemas, shared vectors and a hash manifest | Check the manifest and header before linking an archive. |
| [Kernel](engine/) | Native scheduling, storage, information flow, policy evaluation, process confinement and operations exposed by the ABI | Supply trusted grants and a dedicated, quiescent workspace. Keep the underlying system and runtime libraries trusted. |
| [Go bridge](controlplane/internal/kernelbridge/) | The only package importing C. Selects a native handle or the portable implementation. | Close the handle when its users finish. Do not operate on one workspace through multiple owners. |
| [Control plane](controlplane/internal/) | Coordinates tasks, sources, tool calls, decisions, transactions and public events | Bind roles and capabilities before dispatch. Provide trusted tool implementations and enforce every external effect at the host boundary. |
| [Evaluation](eval/research_ablation/) | Fits thresholds and measures synthetic aggregation rules | Freeze the scoring function and reserve independent calibration data before evaluating a change. |
| [Daemon inspector](web/index.html) | Displays public events and starts separate private reviews | Keep credentials out of replay files. A replay cannot authorize a restore. |

### Interface and memory safety

The [historical kernel specification](docs/KERNEL_SPEC.md) documents the v1 operations, workspace constraints, unsigned digest and recovery model. For current signed calls and online calibration, see the [C header](contracts/swarmos_abi.h), [signed evidence section](paper/sections/02_security_ifc_ed25519.tex) and [adaptive evaluation section](paper/sections/03_speculator_aci_eval.tex). The [kernel measurements](results/kernel_benchmarks.json) include 28,329 comparisons with finite reference models. The separate [control-plane report](results/e2e_benchmarks.json) measures the two end-to-end workflows. A passing model comparison covers the enumerated inputs only.

The native Linux build links `engine/build/libswarmos_kernel.a`. The header fixes operation numbers and the 16 MiB request limit. The Go bridge checks constants at compile time and the library version at open time. Each call borrows its input for the synchronous invocation, allocates a fresh output slot, copies the result into Go memory and frees the native buffer. A writer lock on close drains active calls. The Go envelope validator rejects duplicate keys, malformed UTF-8, excessive nesting and trailing JSON.

Status and decision are separate. A valid policy denial, merge conflict or abstention can arrive with successful transport status. A malformed result, unsupported operation or unavailable jail must never turn into evidence for a claim.

With `-tags=nocgo`, the same handle surface supports wire testing without the static library. The portable implementation evaluates the policy, claim graph and rank rules and handles conservative line edits. Portable checkpoints capture regular files and directories into a bounded store in memory. A restore replaces the actual workspace tree. The store lasts only until the handle closes and offers no crash-atomic exchange. The execution operation rejects valid requests with `ErrUnsupported`. Use the native build for durable recovery, confined execution and cross-language structural merge tests.

### Linux SDK and signed calls

After `make kernel`, `cmake --install engine/build --prefix "$PWD/work/sdk"` installs the static library, C header and kernel tools. The Linux integration needs matching target architecture, C++ runtime, OpenSSL Crypto, libseccomp and threads. Go links against `engine/build/libswarmos_kernel.a` in the checkout. Rebuild the archive and force a fresh link after native changes. The SDK covers the synchronous C interface. The C++ scheduler and asynchronous prefetch classes are internal source APIs. The Windows companion communicates over its own local protocol.

Existing callers still pass `SWARMOS_ABI_VERSION = 1` to `swarmos_open`. Check `swarmos_extension_version()` for the additive v2 surface. The [Go bridge](controlplane/internal/kernelbridge/v2.go) exposes detached signatures and online calibration in both builds.

| Signed call | Bound payload | Consumer check |
| --- | --- | --- |
| `EXEC` | Raw SHA-256 of the execution transcript. Exit 0 selects kind 1 and exit 42 selects kind 2. Other exits cannot produce a signed execution result. | `VerifyExecution` requires the matching exit and receipt kind. A valid refutation is still a valid signature. |
| `CLAIMS` | Kind 3 binds every byte of the validated request, including whitespace and evidence spans. | `VerifySigned` authenticates the original bytes, recomputes the certificate and reads the online gate when needed. The caller supplies the target and score separately. |
| `SNAPSHOT` | Kind 4 binds the raw 32-byte root. | `RestoreVerified` verifies the kind, root, key and signature before replacing the workspace. |

The message is the ASCII domain `SwarmOS/receipt/v2` without a terminator, the kind byte, positive Unix milliseconds and body length as unsigned big-endian 64-bit integers, then the body. Signing borrows a 32-byte seed for the call. Keep it private and provision the public key separately. Enforce freshness, replay limits and authorization in the application. Low-level `Sign` authenticates arbitrary eligible bytes. Use `CallSigned` for a kernel-produced result. The portable mirror can sign checked claim bundles and snapshots, verify signatures and run ACI. It cannot produce a confined execution result.

### Scheduling and recovery

The [Go orchestrator](controlplane/internal/dag/orchestrator.go) checks task IDs, roles, dependencies and cycles before running a bounded worker pool. Each task gets copies of direct parent outputs. A failure blocks descendants and leaves unrelated branches runnable. Cancellation stops admission and waits for running callbacks, which must honor their contexts. The native scheduler separately models a logical CPU, virtual time and budgeted dispatch. Concurrent Go completion order need not repeat across runs.

The [lease broker](controlplane/internal/dag/leases.go) orders resource requests consistently, releases partial acquisitions before waiting and hands off an already-bound loopback socket. Lockfiles, schema names and symbol write intents coordinate only cooperating processes using the same trusted lock directory. A crash can leave an owner record that requires inspection.

The [outbox](controlplane/internal/dag/outbox_2pc.go) verifies an Ed25519 signature over the transaction ID and ordered batch. It prepares participants in read, local mutation and external effect order. Each participant gets a deterministic key derived from the signed content and the original effect index. Failed votes release reservations. An uncertain write triggers reverse-order compensation, and a failed rollback leaves the transaction `IN_DOUBT`.

The coordinator keeps its journal in process memory. A participant responsible for an external write must persist deduplication keys, tolerate an uncertain commit and supply a real compensator. A workspace rollback cannot retract a remote effect. The native storage journal protects local records independently. Its checked frames and sequence numbers support recovery, including complete records whose acknowledgments were lost.

Native Linux workspace restore exchanges the directory tree. Quiesce writers before capture and restore, keep the snapshot store outside the workspace on the same filesystem, and reopen old file descriptors after restore. Snapshots cover regular file contents, directories, links, permission bits and modification times. Ownership, extended attributes and ACLs are outside the snapshot contract.

### Opt-in asynchronous prefetch

A native caller can construct a [PrefetchPool and AsyncSpeculator](engine/storage/speculator.hpp) for pure, authorized computations over immutable inputs. Each ordered lane learns tool transitions from demand. A caller supplies candidate costs, a budget and the callbacks. A cache lookup checks the versioned tool, canonical arguments, workspace root, environment and label. A fast workload bypasses scheduling. Both a rolling lower median and an exponentially weighted average of service times must reach one millisecond.

Bounded worker queues decline excess work. A mismatch requests cancellation. Demand may compute the same pure result again when a correct prediction arrives late. Callbacks own their captures, enforce deadlines, recheck revocable authority and poll cancellation. Drain every lane sharing a cache before invalidating that cache or retiring permissions. This is an opt-in C++ facility. The browser's live review does not speculate on model calls. See the [elapsed-time and latency matrix](BENCHMARKS.md#prefetch-matrix).

## What a decision means

A task dependency tells the scheduler when it may execute. A claim dependency tells the verifier which assertions become invalid when a premise is removed. Both dependency graphs must be acyclic. Contradiction edges express incompatibility and can run in both directions.

- **Evidence.** The verifier checks an HTTP or HTTPS source identifier, a UTC timestamp, the SHA-256 of the full UTF-8 source and exact equality of the quote to `source[byte_start:byte_end]`. No newline or Unicode normalization occurs. These checks establish consistency with the supplied bytes. Source authenticity, completeness and truth remain separate questions.
- **Independent collection.** The [blind pool](controlplane/internal/verifier/blind_pool.go) seals one bounded submission per registered scout and releases copies in roster order. An empty submission can close a scout's slot. Canceling a read releases no partial evidence. The host must also isolate any communication channels outside the pool.
- **Reputation.** The [auditor](controlplane/internal/verifier/reputation.go) learns group reliability from independently adjudicated outcomes. It retains the strongest vote on each side per identity group and caps each total by the smaller of the scout and source totals. Aliases must be grouped by the host. Each search freezes those weights. Sustained low information gain stops retrieval without deciding truth.
- **Conflict.** The [adversarial pass](controlplane/internal/verifier/redteam.go) seeks explicit refutations or narrowly defined grammatical negations. A local corpus search can miss paraphrases. The verifier checks transitive invalidation and a surviving conflicting pair. For this incompatibility model, that pair is an inclusion-minimal unsatisfiable subset (MUS).
- **Decision.** An invalidated target yields `ABSTAIN`. Any surviving conflict in the submitted graph yields `CONTESTED`. Otherwise the target needs a score strictly above the order statistic to receive `VERIFIED`. A tie or infinite threshold yields `ABSTAIN`. Submit a graph for one question at a time. The verifier returns an error on inconsistent certificates.

The caller of `/api/verify` supplies the score and calibration data. Verification checks the arithmetic and consistency of that input. The statistical interpretation depends on the sampling assumptions in [BENCHMARKS.md](BENCHMARKS.md).

### Adaptive conformal inference

Fit [one ACI stream](controlplane/internal/kernelbridge/v2.go) on unsupported examples from a fixed scoring rule. `Evaluate(score, false)` reads the current decision without changing counts. `Evaluate(score, true)` first decides at the old level, then observes a newly labeled unsupported example. Acceptance on that example is an error. An ordinary model prediction, a supported example or a repeated query must never advance the error counter.

After `t` observations and `e` errors, the level is `alpha + gamma * (alpha * t - e)`. Resume from trusted counts with the identical calibration, alpha and gamma. The gate uses decimal rank arithmetic. For levels strictly between zero and one the ascending rank is `n + 1 - floor((n + 1) * level)`. A rank above the sample size abstains. At a nonpositive level every score abstains and at a level of at least one all scores pass. The stream serializes calls. Preserve the intended order of feedback at the host.

The [signed verifier](controlplane/internal/verifier/signed.go) only reads the gate. The authenticated HTTP verifier still evaluates the supplied static gate. The [shift study](BENCHMARKS.md#online-calibration-under-distribution-shift) measures false acceptance with immediate labels. An adaptive target alone cannot certify a short window or bound the error fraction among accepted answers.

## Executable claims and code changes

[Claim compilation](controlplane/internal/codeexec/claim_compiler.go) translates decimal values, descriptive statistics, supported unit conversions, calendar deltas and bounded arithmetic expressions into isolated Python assertions. The compiler only emits operations from its restricted grammar. The kernel executes a direct argument vector with a five-second deadline. Exit code 0 means `VERIFIED_EXEC` and 42 means `REFUTED_EXEC`. Other exits, timeouts or malformed receipts fail verification. The Go side records the request hash and checks receipt encoding. The base operation returns a digest. Signed execution authenticates the digest and outcome under a producer key. Neither path remotely attests to the machine or its installed libraries.

[Merge coordination](controlplane/internal/codeexec/merge_coord.go) parses Go revisions by declaration and delegates other supported languages to the kernel. The caller supplies mandatory compile and test callbacks and may supply a resolver for at most two further rounds. The coordinator rejects repeated candidate hashes and returns accepted bytes only after both checks pass. The host owns the isolation of those callbacks. The benchmark permits only an independently specified, fixed program to reach its local compiler.

## Training data boundary

The [exporter](eval/unsloth_bridge/trajectory_exporter.py) requires a separately trusted key, a v2 receipt and a second Ed25519 signature over `SwarmOS/training/v1`, the receipt signature and the exact UTF-8 payload. A checked execution or structural merge requires a successful execution receipt. A conflict resolution requires the original claim bundle. The producer must associate the resolution with the right receipt and assign accurate labels. The exporter verifies that signed assertion without rerunning the solver or code.

Any missing, nonpublic, untrusted or differently owned span rejects the entire example. A credential-pattern check offers additional coverage for some labeling errors. It can miss secrets. Keep exported datasets private and protected from modification. The trainer reads the cleaned examples without signatures. SFT uses message pairs, DPO needs a distinct rejected answer and GRPO uses a reference-based reward. Token overlap can miss equivalent answers. The [training workflow](eval/unsloth_bridge/README.md) describes local GGUF conversion and deployment.

## Tools, budgets and observability

The [MCP gateway](controlplane/internal/mcp/) binds the input label and tool catalog at session creation. It checks invocation authority, validates arguments, joins result and input labels, and checks return authority. The host's tool validator must enforce its declared schema. The daemon registers the pure `conformal_gate` operation. Standard I/O and Unix sockets carry newline-delimited JSON. HTTP supports JSON and a bounded, non-resumable event stream per POST.

The [backend router](controlplane/internal/router/) reserves input and output capacity before dispatch. It reconciles valid usage after completion, retains the reservation on ambiguous failures, and closes admission on invalid usage. The host is responsible for pricing, input bounds, egress policy and the configured destination. Traces record hashes, costs, timings and status. They can reveal repeated requests even though the raw text is omitted.

The [local chat adapter](controlplane/internal/router/local_chat.go) accepts a numeric loopback origin and uses NDJSON or SSE. Before dispatch, it reserves one token per serialized request byte plus output capacity. It checks final usage and requires complete structured calls with registered names and JSON object arguments. Streamed text remains provisional. Hosts must validate each tool's argument schema and authorize the effect before execution. The desktop session registers no tools.

The fixed arithmetic demo can use an exact-request replay after connection refusal or HTTP 503. A malformed response, incomplete stream or timeout fails the prediction. The library's separate `CallHybrid` accepts an explicit secondary route. A failed local readiness check must indicate unavailability before that route can receive the request. The host must authorize that disclosure.

The daemon binds to numeric loopback addresses. The HTTP API checks the peer, Host and supplied Origin. Set `SWARMOS_TOKEN` to 32 through 512 printable non-space ASCII characters for authenticated control and HTTP tool calls. Without it, local clients can still read public telemetry. The API controls stay inaccessible and HTTP MCP is disabled. In `-demo` or `-desktop` mode a fresh printed code then authorizes only desktop requests. Setting the token instead gives its holder both desktop and control access.

| Interface | Data and authority |
| --- | --- |
| `POST /desktop/models` and `POST /desktop/status` | Authenticated same-origin model discovery and companion status. |
| `POST /desktop/run` | Authenticated private NDJSON stream for one live task. |
| `POST /desktop/submit` | Authenticated proposal ID. Requires an armed companion and manual approval. |
| `GET /api/events?after=N` | Retained public events and the oldest and latest sequence numbers. Check for a gap before applying a tail. |
| `GET /api/ws?after=N` | WebSocket replay followed by live events. The server retains at most 512 events or 8 MiB. |
| `POST /api/research` | Authenticated local job. The API validates the corpus, derives support from the sealed submissions and publishes the redacted graph. The returned digest covers the public graph, the decision and the score. |
| `POST /api/verify` | Authenticated JSON with `graph`, `target` and `gate`. Quoted evidence and claim text can appear in local telemetry. |
| `POST /api/checkpoint` and `POST /api/restore` | Authenticated JSON. Capture takes `{}`. Restore takes a previously returned `root`. |
| `/mcp` | Authenticated HTTP tool sessions when a token is configured. |

Treat every published event as visible to other local processes. The verification handler clears source bodies and removes URL credentials, queries and fragments from telemetry, but quotes, paths, IDs, timestamps and digests may still be sensitive. Scrubbing the desktop timeline changes only the browser's view.
