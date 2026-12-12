# Windows companion supervision

SwarmOS starts the hash-pinned `runtime/SwarmActions.exe` through one Rust supervisor for display discovery, the notes, project and work panels, Calculator, Studio review, UI Automation, Office and Notepad verification. Each invocation owns an unnamed, non-inheritable Windows Job Object. Only the newly created worker is assigned. A pre-existing window, an independently launched Notepad and an out-of-process Office application are outside that assignment.

## Startup and shutdown

1. Open the packaged companion read-only with write and delete sharing denied. Check the opened file against the build-time SHA-256 and retain that handle.
2. Set the job's committed-memory limit to **512 MiB** and enable kill-on-last-close. Set a hard CPU cap of `clamp(10000 / available CPUs, 2500, 6000) / worker count` in hundredths of one percent. Each parallel UI Automation reader has a separate job. A four-reader batch has a combined memory ceiling of 2 GiB. Independent operations do not share a global budget.
3. Start suspended with dedicated pipes, then [assign the process](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-assignprocesstojobobject). Check [membership in this job](https://learn.microsoft.com/en-us/windows/win32/api/jobapi/nf-jobapi-isprocessinjob) and [query both policy records](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-queryinformationjobobject) before proceeding. A cancellation or policy mismatch at the second check prevents startup. [ResumeThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-resumethread) must report a previous suspend count of one.
4. Keep mode-specific event limits and stop behavior. A user editing a completed work panel retains the existing manual review period. Large input writes run separately from the watchdog. Existing Office graceful shutdown runs first.
5. On shutdown, check this job's active-process count. If workers remain or the query fails, [request termination of the job](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-terminatejobobject) even if its leader has exited. This avoids waiting on a retained job handle while a descendant holds a pipe. Allow up to 150 ms for accounting to settle, release the job, and wait briefly on the original process handle. A final fallback targets only that handle. The wait budget is approximately one second. A stalled driver or failed OS request can delay termination.

## Interactive Windows operations

SwarmOS desktop instances in one Windows session share a [session-local named mutex](https://learn.microsoft.com/en-us/windows/win32/termserv/kernel-object-namespaces), `Local\SwarmOS.NativeForeground.v1`. Only the process that creates the object may proceed. [CreateMutexW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createmutexw) uses the caller's default security descriptor and creates a non-inheritable handle. An existing mutex, a conflicting object type, permission denial or cancellation prevents the operation. There is no wait queue or automatic retry.

One blocking thread holds the lease from approval through the final verification of an interactive operation. It [releases ownership](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-releasemutex) on the same thread. File pickers and ordinary confirmation dialogs reserve just their modal interval. Closing the dialog releases the lease before subsequent scans or model work. Background UI Automation readers and display discovery run independently. Hidden Office document writes use the guard because Office can still display a provider dialog.

The guard arbitrates participating SwarmOS instances only. It never inhibits human input, focuses a target, reserves the entire Windows desktop or blocks unrelated programs. A conflicting same-session process can deny availability by holding the name. The guard ends when a handoff request completes. Shell handlers, independently opened applications and [asynchronous UI Automation invocations](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-implementinginvoke) can outlive it. An uncertain outcome requires human inspection. Esc does not undo an action already applied. A native modal dialog may need to close before the blocked caller can finish cancelling.

## Built-in models and approved local tools

In the local model picker, **CPU limit** applies to the next built-in GGUF launch in CPU, Auto or GPU mode. Choose 10–90% in five-point increments. The session starts at 60%, or at a valid two-digit `SWARM_MODEL_CPU_PERCENT` supplied when SwarmOS starts. Invalid values fall back to 60%. The value is a maximum for each local server. Windows can grant less. External Ollama, local API endpoints, cloud providers and other applications keep their own scheduling policies.

**Low impact** selects CPU only, a 25% CPU ceiling and one generation at a time. **Balanced** restores Auto, a 60% ceiling and up to two generations. Manual changes apply for this session. Settings do not start a model or change an active job. Lower limits can increase response times. Neither preset guarantees game frame rates or reserves hardware for other apps.

**Generations** limits simultaneous requests to the built-in model. One slot queues extra assignments without shrinking the team. Two slots let eligible requests overlap. Solo launches still use one slot. Chat and Work use the launched host's slot count for inference. Other independent tasks can run in parallel. Each slot gets a 4,096-token context.

The model picker shows [DXGI memory budget headroom](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgiadapter3-queryvideomemoryinfo) for the desktop process, limited to reported dedicated memory. Whole-system free VRAM and GPU utilization can differ. GPU launch also requires a matching device with sufficient Vulkan memory at the time of the probe. Auto can select CPU. GPU mode refuses to proceed if the device check fails. Neither mode enforces a hard GPU time or memory cap.

Chat emits a timestamped runtime event after each successful route setup. Local events carry the selected backend, configured slots, CPU ceiling and whether the same host was retained across roles. The measurement covers setup, including permission dialogs. It does not measure generated tokens, instantaneous GPU usage or inference time. External routes carry no local hardware metrics. Their setup alone does not prove a provider received a request.

| Process | CPU policy | Job-wide commit limit |
| --- | --- | --- |
| Local MCP server | Single-worker policy | 512 MiB |
| Vulkan device probe | 50% | 1 GiB |
| Built-in model | Current CPU limit | Rounded-up weight size plus the larger of half that size or the overhead below |

Model overhead starts at 2 GiB. Dual-slot execution adds 1 GiB and GPU staging adds 1 GiB. This allowance is a heuristic for runtime buffers and cache. A model can still fail to load. The Vulkan path checks the selected device against reported budgets separately. Its short device probe reads standard output and diagnostics concurrently, with a 64 KiB limit on each stream and a six-second execution deadline. Changing a preference never launches the model.

These workers use the same suspended startup, readback and teardown as the companion. The probe and built-in inference job each enforce an [active process limit](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information) of one, checked again before resume. Threads within that process can still run in parallel. Approved local MCP servers and the Windows companion can use child processes within their existing job budgets. The CPU path holds the installed executable open against modification. That handle does not authenticate its publisher or dependencies. The Vulkan runtime uses the reviewed binary manifest. The MCP server uses the operator-approved executable and arguments.

## Bundled model connections

Chat and file selection retain a duplicate of the suspended worker's process handle and generate a new random bearer key for that worker. Each health check and completion opens a fresh TCP connection to the assigned port on IPv4 loopback. Before sending any HTTP bytes, SwarmOS checks both ends of the connected socket and uses [GetTcpTable2](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-gettcptable2) to match exactly one established [server-side row](https://learn.microsoft.com/en-us/windows/win32/api/tcpmib/ns-tcpmib-mib_tcprow2) with the reverse address and port pair and the held worker's PID. Windows returns a system table. The temporary buffer is bounded to 8 MiB and cleared on release. Unrelated rows are never logged.

The worker must remain alive through the ownership checks. A missing or ambiguous match, unavailable ownership information or stale process handle blocks the request. HTTP/1 uses that same socket with no proxy, redirects, pooling or automatic retries. Completion responses are limited to 512 KiB. Cancellation drops the request and its private socket driver. Data already sent can have reached the worker.

This prevents sending a prompt and bearer to a different process that won the race to bind the selected port. It assumes a trusted local OS and worker. It does not constrain the worker's own file or network access, protect against privileged process tampering or authenticate an operator-configured Ollama, cloud or API server. Those providers use their own approval and transport paths.

## AppContainer compatibility and remaining work

Current workers run with the user's Windows identity. The supervisor does not create AppContainer profiles, change ACLs, exempt apps from network isolation or modify firewall settings. Standalone agent tools and authenticated Office or UI Automation operations have different access requirements.

- A restricted model host should load a reviewed engine in one worker and receive only private pipes and a read-only handle to one approved GGUF. An [AppContainer launch](https://learn.microsoft.com/en-us/windows/win32/secauthz/implementing-an-appcontainer) requires a provisioned identity and a runtime already accessible to that identity. Never grant the container access to a whole model library or user profile. Validate the effective process token, allowed handles and job membership before resuming. Unsupported installations should report the restriction instead of silently launching with greater privileges.
- Upstream [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/include/llama.h) declares an open-file loading API. A future broker should test the exact pinned runtime with one CPU model and a read-only file handle first. Split weights, Vulkan drivers and cross-runtime file ownership need separate validation. This is a design proposal. Current llama-server uses a loopback HTTP endpoint. Windows applies [loopback restrictions](https://learn.microsoft.com/en-us/windows/security/operating-system-security/network-security/windows-firewall/troubleshooting-uwp-firewall) to isolated apps. Prefer pipes over machine-wide exceptions.
- A [job network rate limit](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_net_rate_control_information) governs outgoing bandwidth and only one job per nested hierarchy may set it. It provides no domain or content policy. Connected tools require their own approved access boundaries. Keep desktop control in a separate broker with explicit window selection and native confirmation.

## Boundaries and diagnostics

[Job memory](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information) measures committed memory. It does not cap GPU memory, network traffic or file access. [Job CPU control](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information) limits cycles per scheduling interval and may compound an enclosing policy. Resource limits do not establish a security sandbox.

SwarmOS never requests breakaway. [Nested job restrictions](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs) can prevent assignment. An incompatible host policy stops the operation instead of running without controls. Error 50 during CPU setup can indicate [Dynamic Fair Share Scheduling](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-setinformationjobobject). Review session policy with the administrator. Do not disable host protections.

Kill-on-close covers assigned descendants. A broker can start an independent process outside the job. Stable Rust creates the suspended process and assigns the job in separate calls. If the supervisor dies between those calls a suspended process could survive without executing its main thread. There is no guarantee of atomic assignment.

Windows supports [job-list process attributes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute). Rust's [spawn_with_attributes](https://doc.rust-lang.org/std/os/windows/process/trait.CommandExt.html#tymethod.spawn_with_attributes) is experimental on the tested stable toolchain. A direct Win32 implementation needs independent review of handle inheritance, quoting, Unicode environments, standard streams and nested-job behavior.

## Offline checks

From `desktop`, run `cargo test --offline planner::loopback` on Windows. The suite uses temporary loopback listeners and a second hidden copy of the test binary. It checks fresh connections for concurrent completions, a wrong owner receiving zero HTTP bytes, expiry of a held process handle, cancellation, deadlines, oversized responses and redirect refusal. It does not load a model, change firewall settings or contact an external provider.

From `desktop`, run `cargo test --offline windows::worker` and `cargo test --offline windows::job`. The tests spawn noninteractive copies of the test binary only. They check actual job membership and policy readback, compatible nesting, refusal of altered limits, cancellation, blocked input, refusal of model descendants, and independent cleanup after a leader exits while another job handle remains open. They need no Office installation, model, screen capture or user interaction. They do not benchmark scheduling or exercise managed desktop policies.

`cargo test --offline windows::focus` races two noninteractive test processes on a separate object name. Exactly one must acquire the lease. It checks reacquisition after forced shutdown, refusal of recursive entry, a conflicting event object and non-inheritance.

Run `cargo test --offline compute::tests` for budget and probe parsing checks. With Playwright and Edge available, `node tests/compute.cjs` tests the local picker against synthetic IPC responses in six layouts. No model is loaded.
