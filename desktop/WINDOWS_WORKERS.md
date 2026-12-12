# Windows companion supervision

SwarmOS starts the hash-pinned `runtime/SwarmActions.exe` through one Rust supervisor for display discovery, the notes, project and work panels, Calculator, Studio review, UI Automation, Office and Notepad verification. Each invocation owns an unnamed, non-inheritable Windows Job Object. Only the newly created worker is assigned. A pre-existing window, an independently launched Notepad and an out-of-process Office application are outside that assignment.

## Startup and shutdown

1. Open the packaged companion read-only with write and delete sharing denied. Check the opened file against the build-time SHA-256 and retain that handle.
2. Set the job's committed-memory limit to **512 MiB** and enable kill-on-last-close. Set a hard CPU cap of `clamp(10000 / available CPUs, 2500, 6000) / worker count` in hundredths of one percent. Each parallel UI Automation reader has a separate job. A four-reader batch has a combined memory ceiling of 2 GiB. Independent operations do not share a global budget.
3. Start suspended with dedicated pipes, then [assign the process](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-assignprocesstojobobject). Check [membership in this job](https://learn.microsoft.com/en-us/windows/win32/api/jobapi/nf-jobapi-isprocessinjob) and [query both policy records](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-queryinformationjobobject) before proceeding. A cancellation or policy mismatch at the second check prevents startup. [ResumeThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-resumethread) must report a previous suspend count of one.
4. Keep mode-specific event limits and stop behavior. A user editing a completed work panel retains the existing manual review period. Large input writes run separately from the watchdog. On return, release the job, then briefly wait on the original worker handle. If termination has stalled, request termination on that same handle. Existing Office graceful shutdown runs first.

## Interactive Windows operations

SwarmOS desktop instances in one Windows session share a [session-local named mutex](https://learn.microsoft.com/en-us/windows/win32/termserv/kernel-object-namespaces), `Local\SwarmOS.NativeForeground.v1`. Only the process that creates the object may proceed. [CreateMutexW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createmutexw) uses the caller's default security descriptor and creates a non-inheritable handle. An existing mutex, a conflicting object type, permission denial or cancellation prevents the operation. There is no wait queue or automatic retry.

One blocking thread holds the lease from approval through the final verification of an interactive operation. It [releases ownership](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-releasemutex) on the same thread. File pickers and ordinary confirmation dialogs reserve just their modal interval. Closing the dialog releases the lease before subsequent scans or model work. Background UI Automation readers and display discovery run independently. Hidden Office document writes use the guard because Office can still display a provider dialog.

The guard arbitrates participating SwarmOS instances only. It never inhibits human input, focuses a target, reserves the entire Windows desktop or blocks unrelated programs. A conflicting same-session process can deny availability by holding the name. The guard ends when a handoff request completes. Shell handlers, independently opened applications and [asynchronous UI Automation invocations](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-implementinginvoke) can outlive it. An uncertain outcome requires human inspection. Esc does not undo an action already applied. A native modal dialog may need to close before the blocked caller can finish cancelling.

## Built-in models and approved local tools

In the local model picker, **CPU limit** applies to the next built-in GGUF launch in CPU, Auto or GPU mode. Choose 10–90% in five-point increments. The session starts at 60%, or at a valid two-digit `SWARM_MODEL_CPU_PERCENT` supplied when SwarmOS starts. Invalid values fall back to 60%. The value is a maximum for each local server. Windows can grant less. External Ollama, local API endpoints, cloud providers and other applications keep their own scheduling policies.

| Process | CPU policy | Job-wide commit limit |
| --- | --- | --- |
| Local MCP server | Single-worker policy | 512 MiB |
| Vulkan device probe | 50% | 1 GiB |
| Built-in model | Current CPU limit | Rounded-up weight size plus the larger of half that size or the overhead below |

Model overhead starts at 2 GiB. Dual-slot execution adds 1 GiB and GPU staging adds 1 GiB. This allowance is a heuristic for runtime buffers and cache. A model can still fail to load. The Vulkan path checks the selected device against reported budgets separately. Its short device probe reads standard output and diagnostics concurrently, with a 64 KiB limit on each stream and a six-second execution deadline. Changing a preference never launches the model.

These workers use the same suspended startup, readback and teardown as the companion. Their trust policies remain distinct. The CPU path holds the installed executable open against modification. That handle does not authenticate its publisher or dependencies. The Vulkan runtime uses the reviewed binary manifest. The MCP server uses the operator-approved executable and arguments.

## Boundaries and diagnostics

[Job memory](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_basic_limit_information) measures committed memory. It does not cap GPU memory, network traffic or file access. [Job CPU control](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information) limits cycles per scheduling interval and may compound an enclosing policy. Resource limits do not establish a security sandbox.

SwarmOS never requests breakaway. [Nested job restrictions](https://learn.microsoft.com/en-us/windows/win32/procthread/nested-jobs) can prevent assignment. An incompatible host policy stops the operation instead of running without controls. Error 50 during CPU setup can indicate [Dynamic Fair Share Scheduling](https://learn.microsoft.com/en-us/windows/win32/api/jobapi2/nf-jobapi2-setinformationjobobject). Review session policy with the administrator. Do not disable host protections.

Kill-on-close covers assigned descendants. A broker can start an independent process outside the job. Stable Rust creates the suspended process and assigns the job in separate calls. If the supervisor dies between those calls a suspended process could survive without executing its main thread. There is no guarantee of atomic assignment.

Windows supports [job-list process attributes](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute). Rust's [spawn_with_attributes](https://doc.rust-lang.org/std/os/windows/process/trait.CommandExt.html#tymethod.spawn_with_attributes) is experimental on the tested stable toolchain. A direct Win32 implementation needs independent review of handle inheritance, quoting, Unicode environments, standard streams and nested-job behavior.

## Offline checks

From `desktop`, run `cargo test --offline windows::worker` and `cargo test --offline windows::job`. The tests spawn noninteractive copies of the test binary only. They check actual job membership and policy readback, compatible nesting, refusal of altered limits, cancellation, blocked input and independent cleanup. They need no Office installation, model, screen capture or user interaction. They do not benchmark scheduling or exercise managed desktop policies.

`cargo test --offline windows::focus` races two noninteractive test processes on a separate object name. Exactly one must acquire the lease. It checks reacquisition after forced shutdown, refusal of recursive entry, a conflicting event object and non-inheritance.

Run `cargo test --offline compute::tests` for budget and probe parsing checks. With Playwright and Edge available, `node tests/compute.cjs` tests the local picker against synthetic IPC responses in six layouts. No model is loaded.
