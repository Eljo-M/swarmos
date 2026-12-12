# SwarmOS architecture

SwarmOS separates **what should run**, **what the evidence supports**, and **what effects are allowed**. Those questions have different failure modes. In the built-in research scenario, all seven tasks can succeed, the answer can remain `CONTESTED`, and a local audit transaction can still commit. That transaction records a digest of the decision. It grants no permission to publish the claim.

## A run through the system

The [scenario](controlplane/internal/workflow/scenario.go) is a small, reproducible path through the control plane. Start the daemon with `-scenario` to watch it in the Observatory.

1. A planner supplies a question. Two scouts validate their own evidence and submit through write-only callbacks. Neither callback can inspect the other submission.
2. A resolver waits for the complete roster. The auditor combines the observations using host-registered scout and source identities. The resolver creates a claim with two evidence references.
3. An adversarial search finds a byte-verifiable opposing statement in the local fixture corpus. It adds a separate claim and contradiction edges. The verifier asks the kernel for invalidations and a conflict witness, then checks the returned witness against the graph.
4. The verifier records a contested decision. A separate egress check rejects the internal label for an external destination. No external request is sent.
5. The audit task prepares and commits a signed local mutation, reads the decision digest back, and asks the workspace handle for a checkpoint. The example's in-memory audit store and the kernel workspace have separate lifetimes.

The scenario exercises deterministic callbacks. The daemon does not contact a model service or search the web on startup.

The same scheduler accepts authenticated jobs with one to 32 complete supporting statements and up to 128 challenge records. The caller supplies the local corpus. The server groups supporting URLs by normalized hostname for scoring and limits a challenge pass to four distinct matching records. A hostname is only a proxy for independent authorship. The lower-level auditor accepts explicit ownership groups when an application has better information. Control requests share a lock so a restore cannot interleave with a verification job.

## Boundaries and ownership

| Boundary | Responsibility | Caller obligation |
| --- | --- | --- |
| [Contracts](contracts/swarmos_abi.h) | C ABI v1, five JSON schemas, shared vectors and a hash manifest | Check the manifest and header before linking an archive. |
| [Kernel](engine/) | Native scheduling, storage, information flow, policy evaluation, process confinement and operations exposed by the ABI | Supply trusted grants and a dedicated, quiescent workspace. Keep the underlying system and runtime libraries trusted. |
| [Go bridge](controlplane/internal/kernelbridge/) | The only package importing C. Selects a native handle or the portable implementation. | Close the handle when its users finish. Do not operate on one workspace through multiple owners. |
| [Control plane](controlplane/internal/) | Coordinates tasks, sources, tool calls, decisions, transactions and public events | Bind roles and capabilities before dispatch. Provide trusted tool implementations and enforce every external effect at the host boundary. |
| [Evaluation](eval/research_ablation/) | Fits thresholds and measures synthetic aggregation rules | Freeze the scoring function and reserve independent calibration data before evaluating a change. |
| [Observatory](web/index.html) | Renders public telemetry and locally loaded replays | Treat replay files as observations. A replay cannot authorize or execute a restore. |

### Interface and memory safety

The [kernel specification](docs/KERNEL_SPEC.md) describes the individual operations, workspace constraints, receipt format and recovery model. The [kernel measurements](results/kernel_benchmarks.json) include 28,329 comparisons with finite reference models. The separate [control-plane report](results/e2e_benchmarks.json) measures the two end-to-end workflows. A passing model comparison covers the enumerated inputs only.

The native Linux build links `engine/build/libswarmos_kernel.a`. The header fixes operation numbers and the 16 MiB request limit. The Go bridge checks constants at compile time and the library version at open time. Each call borrows its input for the synchronous invocation, allocates a fresh output slot, copies the result into Go memory and frees the native buffer. A writer lock on close drains active calls. The Go envelope validator rejects duplicate keys, malformed UTF-8, excessive nesting and trailing JSON.

Status and decision are separate. A valid policy denial, merge conflict or abstention can arrive with successful transport status. A malformed result, unsupported operation or unavailable jail must never turn into evidence for a claim.

With `-tags=nocgo`, the same handle surface supports wire testing without the static library. The portable implementation evaluates the policy, claim graph and rank rules and handles conservative line edits. Portable checkpoints capture regular files and directories into a bounded store in memory. A restore replaces the actual workspace tree. The store lasts only until the handle closes and offers no crash-atomic exchange. The execution operation rejects valid requests with `ErrUnsupported`. Use the native build for durable recovery, confined execution and cross-language structural merge tests.

### Scheduling and recovery

The [Go orchestrator](controlplane/internal/dag/orchestrator.go) checks task IDs, roles, dependencies and cycles before running a bounded worker pool. Each task gets copies of direct parent outputs. A failure blocks descendants and leaves unrelated branches runnable. Cancellation stops admission and waits for running callbacks, which must honor their contexts. The native scheduler separately models a logical CPU, virtual time and budgeted dispatch. Concurrent Go completion order need not repeat across runs.

The [lease broker](controlplane/internal/dag/leases.go) orders resource requests consistently, releases partial acquisitions before waiting and hands off an already-bound loopback socket. Lockfiles, schema names and symbol write intents coordinate only cooperating processes using the same trusted lock directory. A crash can leave an owner record that requires inspection.

The [outbox](controlplane/internal/dag/outbox_2pc.go) verifies an Ed25519 signature over the transaction ID and ordered batch. It prepares participants in read, local mutation and external effect order. Each participant gets a deterministic key derived from the signed content and the original effect index. Failed votes release reservations. An uncertain write triggers reverse-order compensation, and a failed rollback leaves the transaction `IN_DOUBT`.

The coordinator keeps its journal in process memory. A participant responsible for an external write must persist deduplication keys, tolerate an uncertain commit and supply a real compensator. A workspace rollback cannot retract a remote effect. The native storage journal protects local records independently. Its checked frames and sequence numbers support recovery, including complete records whose acknowledgments were lost.

Native Linux workspace restore exchanges the directory tree. Quiesce writers before capture and restore, keep the snapshot store outside the workspace on the same filesystem, and reopen old file descriptors after restore. Snapshots cover regular file contents, directories, links, permission bits and modification times. Ownership, extended attributes and ACLs are outside the snapshot contract.

## What a decision means

A task dependency tells the scheduler when it may execute. A claim dependency tells the verifier which assertions become invalid when a premise is removed. Both dependency graphs must be acyclic. Contradiction edges express incompatibility and can run in both directions.

- **Evidence.** The verifier checks an HTTP or HTTPS source identifier, a UTC timestamp, the SHA-256 of the full UTF-8 source and exact equality of the quote to `source[byte_start:byte_end]`. No newline or Unicode normalization occurs. These checks establish consistency with the supplied bytes. Source authenticity, completeness and truth remain separate questions.
- **Independent collection.** The [blind pool](controlplane/internal/verifier/blind_pool.go) seals one bounded submission per registered scout and releases copies in roster order. An empty submission can close a scout's slot. Canceling a read releases no partial evidence. The host must also isolate any communication channels outside the pool.
- **Reputation.** The [auditor](controlplane/internal/verifier/reputation.go) learns group reliability from independently adjudicated outcomes. It retains the strongest vote on each side per identity group and caps each total by the smaller of the scout and source totals. Aliases must be grouped by the host. Each search freezes those weights. Sustained low information gain stops retrieval without deciding truth.
- **Conflict.** The [adversarial pass](controlplane/internal/verifier/redteam.go) seeks explicit refutations or narrowly defined grammatical negations. A local corpus search can miss paraphrases. The verifier checks transitive invalidation and a surviving conflicting pair. For this incompatibility model, that pair is an inclusion-minimal unsatisfiable subset (MUS).
- **Decision.** An invalidated target yields `ABSTAIN`. Any surviving conflict in the submitted graph yields `CONTESTED`. Otherwise the target needs a score strictly above the order statistic to receive `VERIFIED`. A tie or infinite threshold yields `ABSTAIN`. Submit a graph for one question at a time. The verifier returns an error on inconsistent certificates.

The caller of `/api/verify` supplies the score and calibration data. Verification checks the arithmetic and consistency of that input. The statistical interpretation depends on the sampling assumptions in [BENCHMARKS.md](BENCHMARKS.md).

## Executable claims and code changes

[Claim compilation](controlplane/internal/codeexec/claim_compiler.go) translates decimal values, descriptive statistics, supported unit conversions, calendar deltas and bounded arithmetic expressions into isolated Python assertions. The compiler only emits operations from its restricted grammar. The kernel executes a direct argument vector with a five-second deadline. Exit code 0 means `VERIFIED_EXEC` and 42 means `REFUTED_EXEC`. Other exits, timeouts or malformed receipts fail verification. The Go side records the request hash and checks receipt encoding. The receipt is a digest from a trusted local kernel, with no remote signature or attestation.

[Merge coordination](controlplane/internal/codeexec/merge_coord.go) parses Go revisions by declaration and delegates other supported languages to the kernel. The caller supplies mandatory compile and test callbacks and may supply a resolver for at most two further rounds. The coordinator rejects repeated candidate hashes and returns accepted bytes only after both checks pass. The host owns the isolation of those callbacks. The benchmark permits only an independently specified, fixed program to reach its local compiler.

## Tools, budgets and observability

The [MCP gateway](controlplane/internal/mcp/) binds the input label and tool catalog at session creation. It checks invocation authority, validates arguments, joins result and input labels, and checks return authority. The host's tool validator must enforce its declared schema. The daemon registers the pure `conformal_gate` operation. Standard I/O and Unix sockets carry newline-delimited JSON. HTTP supports JSON and a bounded, non-resumable event stream per POST.

The [backend router](controlplane/internal/router/) reserves input and output capacity before dispatch. It reconciles valid usage after completion, retains the reservation on ambiguous failures, and closes admission on invalid usage. The host is responsible for pricing, input bounds, egress policy and the configured destination. Traces record hashes, costs, timings and status. They can reveal repeated requests even though the raw text is omitted.

The daemon binds to numeric loopback addresses. The HTTP API checks the peer, Host and supplied Origin. Set `SWARMOS_TOKEN` to 32 through 512 printable non-space ASCII characters for authenticated control and HTTP tool calls. Without it, local clients can read telemetry and the daemon exposes no usable control credential.

| Interface | Data and authority |
| --- | --- |
| `GET /api/events?after=N` | Retained public events and the oldest and latest sequence numbers. Check for a gap before applying a tail. |
| `GET /api/ws?after=N` | WebSocket replay followed by live events. The server retains at most 512 events or 8 MiB. |
| `POST /api/research` | Authenticated local job. The API validates the corpus, derives support from the sealed submissions and publishes the redacted graph. The returned digest covers the public graph, the decision and the score. |
| `POST /api/verify` | Authenticated JSON with `graph`, `target` and `gate`. Quoted evidence and claim text can appear in local telemetry. |
| `POST /api/checkpoint` and `POST /api/restore` | Authenticated JSON. Capture takes `{}`. Restore takes a previously returned `root`. |
| `/mcp` | Authenticated HTTP tool sessions when a token is configured. |

Treat every published event as visible to other local processes. The verification handler clears source bodies and removes URL credentials, queries and fragments from telemetry, but quotes, paths, IDs, timestamps and digests may still be sensitive. Scrubbing the Observatory timeline changes only the browser's view.
