# SwarmOS kernel specification

Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com> | MIT License

The native kernel is an in-process C++20 static library. The host owns scheduling, trusted policy inputs, workspace isolation and network transport. It can compose the C++ subsystems directly. The [version 1 C interface](../contracts/swarmos_abi.h) exposes seven synchronous operations. Opening a handle starts no worker, journal or network listener.

## Build and integration

Use a native Linux filesystem, a non-root account, a kernel with Landlock ABI 3 or newer, seccomp, `openat2` and `renameat2`, and a filesystem supporting directory exchange. The full suite needs CMake 3.22+, Ninja, C11 and C++20 compilers, threads, pkg-config, OpenSSL Crypto and libseccomp development files, nlohmann_json 3.10+, Python 3.10+ with jsonschema 4, Go and Node.js. The diagnostic build also needs both sanitizer runtimes.

From the repository root, use fresh build directories in CI. The presets keep optimized and instrumented binaries separate.

```sh
set -eu
python3 -B contracts/verify.py
(
  cd engine
  for build in release asan-ubsan
  do
    cmake --preset "$build"
    cmake --build --preset "$build" --parallel 4
    ctest --preset "$build"
  done
)
```

GNU and Clang builds use `-Wall -Wextra -Werror` and Release adds `-O3`. Native tests undefine `NDEBUG` before including `<cassert>`. The diagnostic preset enables AddressSanitizer, leak detection and UndefinedBehaviorSanitizer. CTest treats an empty suite as an error.

CMake consumers can use `add_subdirectory(engine)` and link `swarmos::kernel`. Installation via `cmake --install engine/build/release --prefix "$PWD/install"` provides the position-independent archive, C header, inspector and benchmark. For Linux GCC, place caller objects before `-Lengine/build/release -lswarmos_kernel -lstdc++ -lcrypto -lseccomp -pthread -lm`. A CGo consumer needs `CGO_ENABLED=1`, a matching target architecture and the same native dependencies. Keep the ABI version and [contract hashes](../contracts/v1.sha256) synchronized across builds. The [RPC schema](../contracts/mcp_rpc.schema.json) belongs to the transport layer.

## Calling the kernel

Use an existing non-root directory with a stable, trusted parent. `swarmos_open` rejects a final symbolic link and reserves the canonical path process-wide until close. Path identity survives a directory exchange. This registry cannot coordinate unrelated processes or prevent external writers.

1. Check `swarmos_abi_version()` against `SWARMOS_ABI_VERSION`. Pass the path as UTF-8 bytes without a trailing NUL and an empty handle slot to `swarmos_open`.
2. Share a live handle across calls. Give each call a distinct zero-initialized `swarmos_buffer`. Pass one UTF-8 JSON object of at most 16 MiB. A BOM, duplicate decoded keys or unsupported numeric range fails decoding. Inputs need only remain stable through return.
3. On `SWARMOS_OK` read exactly `size` bytes. The response has no trailing NUL. Check the decision inside the JSON, including denials, conflicts or abstentions. On other statuses the buffer is empty. Reconcile possible side effects before retrying a failed call.
4. Release each returned allocation once through its original slot with `swarmos_buffer_free`. Join all outstanding calls before `swarmos_close`. Owned outputs remain valid across close.

| ID | Operation | Request and response |
| --- | --- | --- |
| 1 | IFC | [Policy](../contracts/ifc_policy.schema.json) evaluates the supplied grant and labels and returns `allowed` and `reason`. |
| 2 | CLAIMS | [Claim graph](../contracts/claim_dag.schema.json) returns `invalidated` and `mus`. |
| 3 | MERGE | [Structural merge](../contracts/ast_merge.schema.json) returns merged source or conflict descriptors. |
| 4 | CONFORMAL | [Abstention](../contracts/conformal_gate.schema.json) returns `rank`, `threshold` and `accepted`. |
| 5 | SNAPSHOT | `{}` returns `root`, a lowercase 64-character SHA-256 digest. |
| 6 | RESTORE | An object containing only `root` replaces the workspace tree and returns `{}`. |
| 7 | EXEC | `{"argv":["/usr/bin/true"],"timeout_ms":1000}` returns `exit_code` and `receipt` on normal exit. |

Operations 1 through 4 use the respective schema's `$defs/request` and `$defs/response`. [Contract vectors](../contracts/vectors.json) give concrete examples. This C function calibrates the abstention gate on three scores and prints its decision.

```c
#include "swarmos_abi.h"
#include <stdio.h>

swarmos_status print_decision(swarmos_kernel *kernel) {
    static const uint8_t body[] =
        "{\"alpha\":0.25,\"calibration\":[0.1,0.2,0.3],\"score\":0.4}";
    swarmos_buffer reply = {0};
    swarmos_status status = swarmos_call(kernel, SWARMOS_CONFORMAL,
                                         body, sizeof body - 1, &reply);
    if (status == SWARMOS_OK &&
        fwrite(reply.data, 1, reply.size, stdout) != reply.size) {
        status = SWARMOS_IO;
    }
    swarmos_buffer_free(&reply);
    return status;
}
```

## Scheduling and communication

[Scheduler](../engine/core/scheduler.hpp) models a single logical CPU. Serialize submissions, cancellation and stepping on one event loop. The unsigned 64-bit virtual clock only advances. `step_until` emits busy or idle intervals. A new earlier eligible deadline interrupts a quantum. Stopping at an observation horizon preserves its remainder. A job finishing exactly on its deadline succeeds. Unfinished work expires at that boundary.

CPU and token quotas refill without carry at period boundaries. At equal deadlines the scheduler orders by accumulated weighted service, then job ID. The per-tick charge is the larger of the configured CPU unit cost and the job's tokens per tick, divided by account weight. Integer remainder tracking preserves ordering across split slices. The host must enforce the real resource costs represented by those slices.

[IPC rings](../engine/core/ipc.hpp) are bounded, in-process FIFO queues with power-of-two capacity and lock-free 64-bit atomics. SPSC has one producer and one consumer with wait-free queue operations. MPSC producers construct messages before publishing a descriptor by compare-and-swap. They are lock-free and can individually starve. The sole consumer is wait-free. Distinguish `full` from `busy`, which indicates exhausted staging nodes. Neither result transfers ownership. No participant may suspend during a call across a complete 62-bit MPSC ticket cycle. Carry labels with values, synchronize role changes and join users before destroying a queue.

## Persistence and rollback

### Journal

[Wal](../engine/storage/wal.hpp) allows either one exclusive writer or shared inspectors. Each frame commits one binary payload of at most 16 MiB. The frame has 32 bytes of overhead. Integers are little-endian. CRC32C uses Castagnoli with initial and final XOR of `0xffffffff`.

| Offset | Field |
| --- | --- |
| 0 | ASCII `SWL1` |
| 4 | Payload length `n` as u32 |
| 8 | Contiguous sequence as u64, starting at 1 |
| 16 | Payload CRC32C as u32 |
| 20 | CRC32C of the first 20 bytes as u32 |
| 24 | Exactly `n` payload bytes |
| 24 + n | CRC32C of header and payload together as u32 |
| 28 + n | ASCII `END1` |

Append returns after flushing. A crash can leave a complete final record whose caller never saw success. Deduplicate external effects by journal identity and sequence. Reopen after a write or sync error. Recovery truncates a recoverable short tail and rejects malformed frames. Inspection reports the short tail without truncation. Checksums detect accidental damage. Protect the directory against hostile replacement.

### Workspace snapshots

[CowFs](../engine/storage/cow_fs.hpp) captures the complete supported tree, including hidden files. Equal file contents share immutable SHA-256 blobs. The digest of the `SWCOW01` manifest identifies a root. The private store defaults to a sibling named `.swarmos-` followed by the SHA-256 of the workspace basename. Keep it disjoint from the workspace and on the same filesystem.

- Capture retains directories, regular files, internal hard links, literal symbolic links, rwx bits and nanosecond modification times. It excludes ownership, ACLs, extended attributes and special mode bits. Mount crossings, special files and detected concurrent changes fail capture.
- Stop writers before capture or restore. The handle serializes its filesystem calls and the store locks transactions. Neither lock freezes unrelated filesystem activity.
- Restore materializes a staged tree and atomically exchanges directories using `RENAME_EXCHANGE`. Reopen descriptors and refresh working directories after replacement. Existing handles still refer to the retired tree. Review restored symlinks before following them.

Rollback covers the workspace. External journals, remote effects and in-memory state need separate reconciliation. Preserve trusted roots and store access controls because snapshots can retain deleted secrets.

### Retrieval

[HybridIndex](../engine/storage/hybrid_index.hpp) combines approximate HNSW cosine candidates and BM25 matches using weighted reciprocal ranks. Supply fixed-dimensional embeddings. Defaults are 12 neighbors, construction breadth 80, search breadth 64, 4,096 layer-zero visits, BM25 `k1=1.2` and `b=0.75`, equal channel weights and rank offset 60. A single supplied channel receives full weight. The tokenizer folds ASCII case and counts repeated query terms once.

Kind and timestamp filters apply to returned documents. They leave graph traversal and corpus statistics shared. Separate indexes are needed for isolation. `exact` uses exhaustive cosine candidates for recall comparisons. `compact` drops deleted vectors and rebuilds in ID order. [MemoryStore](../engine/storage/memory_store.hpp) binds ranking parameters and seed in the initial journal record. It commits each mutation batch in one frame and returns search results with their revision. Revisions start at zero. An expected-revision mismatch declines the write.

## Authority and tool execution

### Information flow

[Labels](../engine/memory/ifc_lattice.hpp) join by principal union, least trusted integrity and most restrictive confidentiality (`public < internal < secret`). A single wire label names one principal. Preserve every owner of a mixed value internally. The host labels inputs at ingress and records all dependencies, including conditions that select a tool or determine whether it runs. Mapping a value preserves its label. Combining values joins labels. Delegating a capability intersects the requested domains with the sender's grant.

[EgressGuard](../engine/memory/egress_guard.hpp) requires an allowed domain and trusted public values belonging solely to the holder. An untrusted branch selecting a constant public message must still supply its control label. The IFC operation only evaluates supplied facts. Authenticate the principal and supply grants from host policy. Letting the requester invent labels or an allowlist defeats that check.

For actual transmission, use `prepare` to validate control, domain, method, request target, header names and values, and body. Send only the detached successful request. Use its domain for HTTPS authority and certificate verification. Disable ambient credentials, alternate routing and automatic redirects. Check each redirect again with its response dependencies. The guard itself opens no sockets.

### Bytecode and cache

[PolicyVm](../engine/sandbox/policy_vm.hpp) uses 16 unsigned 64-bit registers and at most 4,096 instructions. Its little-endian format starts with `SPV1` and a u32 count. Each 16-byte instruction contains single-byte opcode, destination, source and reserved zero, then u32 target and u64 immediate. The verifier checks initialized operands, forward-only control flow and explicit termination. Evaluation checks subject, exclusive expiry, operation and required rights in separate tool and syscall masks. Exhausted step budgets deny access. The host invokes the VM explicitly. Linux syscall filtering in the jail is separate.

[ToolDispatch](../engine/core/tool_dispatch.hpp) binds versioned callbacks, purity, cost, subject, principal, environment and workspace snapshot. It joins argument and control labels and checks policy before every lookup, even a potential hit. Rebuild these bindings when dependencies change. In-process callbacks have host privileges. Run only trusted implementations there.

- [ToolCache](../engine/storage/tool_cache.hpp) hashes the versioned tool ID, canonical JSON arguments, workspace root and environment digest. Canonicalization sorts keys and preserves the distinction between integer and floating literals. Lookups additionally bind the input label. A content digest conveys no authority.
- Mark a tool pure only when the key covers all observable dependencies. Impure calls bypass storage. Concurrent identical misses can share work. Default bounds are 1,024 entries, 64 MiB of retained keys and payloads and 64 concurrent computations tracked by the cache. Clearing prevents older computations from repopulating it.
- [Speculator](../engine/storage/speculator.hpp) learns decayed transitions from ordered demand, with default order four and a half-life of 64 observations. The host supplies a fresh authorized catalog of trusted public inputs to pure tools. A planning pass can try up to two by default. Failed attempts consume reservations. Enforce real time and CPU limits separately. Prewarming is synchronous and can be slower than demand-only caching even when hit rate improves.

### Confined processes

[The Linux jail](../engine/sandbox/jail.cpp) executes a stable, trusted installed ELF image directly with no implicit shell. Authorize the executable and arguments before calling EXEC. Supply 1 to 128 NUL-free arguments, an absolute first path and an integer timeout from 1 to 60,000 ms. Each argument must be shorter than 131,072 bytes. Combined storage including terminators is capped at 1 MiB. Keep children waitable and leave reaping to the jail.

The child receives empty standard input, `LC_ALL=C.UTF-8` and `TZ=UTC0`. Landlock restricts filesystem access to the executable and selected runtime dependencies, including the matching standard library for Python. Keep workspaces and secrets outside runtime directories. A seccomp allowlist blocks network access. The profile caps address space at 256 MiB, stack at 8 MiB, descriptor limit at 32, and file growth and core dumps at zero. The CPU limit is the timeout rounded up to seconds plus one second. The supervisor separately enforces elapsed time and 1 MiB combined stdout and stderr. Unavailable confinement fails the call.

Normal exit, including a nonzero code, returns a verified transcript digest. Timeout and excess output return `SWARMOS_LIMIT` and signal termination returns `SWARMOS_DENIED`. The C++ result retains both streams. The ABI omits them.

Receipts are unsigned SHA-256 digests over a length-delimited transcript binding the executable and policy digests, arguments, timeout, output and termination. A trusted reference is necessary to detect tampering. Receipts cannot authenticate a remote host or attest to its kernel or installed libraries. [Replay](../engine/sandbox/replay.hpp) runs a second fresh process after a normal first exit, applying the timeout separately. Matching receipts establish agreement on those runs. Clocks, scheduling, runtime changes and program behavior can still produce different future results.

## Verification decisions

### Structural merge

[The parser](../engine/merge_claim_dst/ast_parser.hpp) retains half-open UTF-8 byte ranges, comments and whitespace for `cpp`, `go`, `python` and `js`. Give [the merger](../engine/merge_claim_dst/ast_merge.cpp) a common base and up to 64 complete revisions with distinct IDs. It compares scoped declarations and statements, reconciles compatible changes and checks stitched boundaries by reparsing. Conflicting deletion and modification, ambiguous repeated symbols and order-sensitive insertions can produce a conflict with `symbol`, `reason` and `variants`. Conflicts withhold merged source.

Local syntactic identities can be ambiguous under overloads, shadowing or generated code. Always run the language parser or compiler and project tests before accepting a merge. Structural compatibility alone cannot establish syntax validity, linkage or behavioral equivalence.

### Evidence and contradiction

[ClaimDag](../engine/merge_claim_dst/claim_dag.hpp) verifies source URL and UTC timestamp format (`YYYY-MM-DDTHH:MM:SSZ`), SHA-256 over the complete supplied UTF-8 source, and exact quote bytes in `[byte_start, byte_end)`. Preserve original newlines and Unicode encoding. Both offsets must fall on code point boundaries. The host remains responsible for fetching, authenticating, dating and interpreting sources.

Node IDs are globally unique. Dependencies must be acyclic. All listed support is required, so one tainted input invalidates every dependent even when other evidence is clean. Breadth-first propagation uses seed order and declaration order to break ties. `explain` gives a shortest invalidation path and `trace` enumerates transitive evidence. Contradictions are symmetric, can form cycles and do not spread taint. The wire result reports one surviving incompatible pair or an empty `mus`.

The separate [CNF solver](../engine/merge_claim_dst/mus_solver.hpp) returns a satisfying assignment, an inclusion-minimal unsatisfiable subset, or a resource limit. Removing any clause from a minimal core restores satisfiability within that core. A smaller independent core may exist. Limits cover 65,536 clauses, 65,536 variables and 1,048,576 literals. Work, decision and query budgets apply cumulatively across subset checks. Exhaustion yields no provisional answer.

### Calibrated abstention

Freeze the scoring rule before collecting `n` held-out **unsupported** claim scores. [ConformalGate](../engine/merge_claim_dst/conformal_gate.hpp) requires 1 to 1,048,576 scores in `[0,1]` and `0 < alpha < 1`. Higher scores indicate stronger support. The one-based ascending rank is `n + 1 - floor((n + 1) * alpha)`, using the shortest decimal that round-trips to the supplied floating-point alpha. Accept only a score strictly above the order statistic. Ties abstain. At rank `n + 1` the threshold is null and every score abstains. The C example above selects rank 3, threshold 0.3 and accepts 0.4.

Under exchangeability of the calibration scores and a new unsupported example, the marginal probability of accepting that example is at most `floor((n + 1) * alpha) / (n + 1)`. **The fraction of unsupported claims among accepted claims remains uncontrolled.** Distribution changes, adaptive scoring and repeated selection require separate analysis.

## Inspection and reproducibility

The inspector emits JSON to stdout and diagnostic JSON to stderr. Exit statuses are 0 for success, 2 for invalid input or usage, 3 for I/O failure, 4 for damaged data and 5 for a resource limit.

```sh
cli=engine/build/release/swarmos-kernel-cli
printf 'p cnf 1 2\n1 0\n-1 0\n' | "$cli" mus -
```

- `wal FILE [--from N] [--limit N] [--payload]` validates the entire journal. Stop the writer first. Sequence numbers start at one. Opting into hex payloads can expose private values.
- `mus FILE|- [--work N]` reads up to 32 MiB of DIMACS CNF. The inspector reports one-based clause IDs. The C++ API returns zero-based indices.
- `diff WORKSPACE BEFORE AFTER [--store DIR] [--verify]` compares two stored roots. Add `--verify` to check blob hashes. Raw hex preserves byte paths and link targets.

For a full evidence run, the [verification runner](../eval/kernel_formal/README.md) runs non-simulation CTest cases and executes the seeded suites separately. It checks contract hashes, independent finite-domain models and fixed programs with their native language tools. The default fault matrix begins at seed 42 with 16 storage, 64 information-flow and 64 merge and contradiction seeds. Replay a failure by recording the suite, seed, source fingerprint and binary hashes.

```sh
set -eu
runner=eval/kernel_formal/run.py
python3 -B "$runner" --build-dir engine/build/asan-ubsan --verify-only
python3 -B "$runner" --build-dir engine/build/release --output results/kernel_benchmarks.json
python3 -B "$runner" --check-report results/kernel_benchmarks.json
engine/build/release/dst_storage --seed 42 --seeds 1
```

Read [the measured report](../results/kernel_benchmarks.json) for the actual environment, trial spread, IPC percentiles, policy cost, search throughput and recall, solver timings and cache comparisons. Check both the uncached and demand-only baselines. Ratios below one indicate a slowdown. Keep hardware, workload, compiler and load comparable across runs.

Finite test domains and seed ranges provide bounded evidence. A passing report check verifies consistency and the source fingerprint without rerunning binaries. Check the producer exit status and timestamp because a failed run may leave an older report intact. Rebuild from clean sources and repeat the measurements for independent verification.
