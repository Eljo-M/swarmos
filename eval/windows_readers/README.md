# Windows parallel readers • synthetic test only

This lab measures two real UI Automation reads in two disposable WinForms processes. Each process exposes six supported controls and one destructive button that must stay unlisted. Different control layouts allow the two markers to follow different measured paths. The markers indicate observations. They send no pointer events or keystrokes.

## Evidence included here

| One paired run | First native scan | Second native scan | Intersection | Painted targets |
| --- | ---: | ---: | ---: | ---: |
| Markers off | 322.024 ms | 312.084 ms | 311.973 ms | 0 |
| Markers on | 323.308 ms | 323.198 ms | 323.168 ms | 12 |

The first reader reached its six targets after 452, 552, 749, 1049, 1228 and 1382 ms. The second reached them after 452, 610, 969, 1257, 1486 and 1694 ms. The first observations happened to have the same millisecond timestamp. Subsequent motion followed the underlying control positions. Timing starts separately for each reader at native scan entry. The scan intersection excludes marker presentation, process launch and receipt creation. It measures overlapping intervals, with no claim of simultaneous CPU instructions or a frame-rate guarantee.

Both approvals were consumed exactly once. Attempts to reuse them failed. Both fixtures reported zero activations and edits. In a separate trial another window covered three target positions. The left reader returned only three controls, so the six-control acceptance check failed. This illustrates why a partial scan cannot establish that a feature is absent.

This sample does not validate a signed third-party app, a model, text entry, a human review decision or security isolation. It exercises the production desktop code and unmodified native observation implementation through a narrowly pinned test-only reader. The sample contains two native confirmations matched automatically in a disposable application. Those approvals are test actions outside the observation workers.

## Verify offline

From the repository root, use Node.js 20 or later. No dependencies, desktop, displays, network requests or model files are needed.

~~~sh
node eval/windows_readers/verify.cjs
~~~

The verifier pins the test report and its four anchors. It checks 14 Ed25519 signatures, canonical receipt bodies, previous hashes, policy digests, Merkle roots, and both complete signed timelines. In memory it also rejects a changed terminal observation, a truncated chain, a corrupted signature and the alternate pass's receipts for each run.

Fresh runs accept exactly one algorithm per independently supplied public key. A separate public P-256 test vector checks the ES256-TPM-PCP signature format and rejects a mislabeled scheme, wrong signature or changed message. This checks signature validity only. It cannot attest to where the key lives.

The test report SHA-256 is `f3b5dbf733d2c22f4a8751f049a8c65420aa0dfe23b8632fa07c54bade2d9714`. Treat it as an external commitment only if obtained from a trusted source. The report records test observations about the fixture, stale attempts and event delivery. Only the receipt bodies are signed. The portable evidence excludes raw manifests containing device names and excludes process IDs, handles, file locations and the local signing key. The verifier authenticates their signed commitments. Checking the ephemeral window identities and exact display manifest requires a fresh live run.

## Repeat locally on Windows

Use a disposable non-administrator Windows 11 x64 test account and a single unobstructed display. The desktop test requires at least 1200 physical pixels of work-area width and space for a 640-logical-pixel window beneath 416 reserved physical pixels. Scaling above 150% is excluded. Use a short checkout path. The native-only run requires a work area of at least 1190 × 480. Leave the fixture windows visible, do not interact with them, and press Escape to interrupt a read.

PowerShell 7, the Windows .NET Framework x64 compiler and Python 3.10+ are required for live tests. The full desktop test also needs a working desktop Rust toolchain, already cached dependencies for offline Cargo, WebView2, Node.js 20+ and the Playwright module available to Node. No package installers are run. The application uses its usual startup metadata discovery. No model is selected or started. In a dedicated test account there should be no user documents or model libraries.

~~~powershell
# Compile only, without any fixture or application launch.
./eval/windows_readers/run.ps1 -Mode BuildNative

# Two disposable windows and pinned worker processes. No Tauri launch.
./eval/windows_readers/run.ps1 -Mode Native

# Separate release-profile test build with two manual confirmations.
./eval/windows_readers/run.ps1 -Mode Desktop

# For the isolated lab only, match exactly the two synthetic confirmations.
./eval/windows_readers/run.ps1 -Mode Desktop -ApproveSyntheticDialogs
~~~

In manual mode review the two Windows prompts for **Atlas Reader Fixture** and **Maple Reader Fixture**. The first pass has markers off. The second explicitly includes visible read markers. The optional dialog helper requires matching executable hashes, child process, owner, dialog class, exact literal body and expected native buttons. It refuses unmatched prompts. It repositions only this test's own SwarmOS window with SWP_NOACTIVATE. A fresh lab application and Windows confirmations may take focus.

Each invocation creates a new private scratch folder beneath work. The desktop test stages a separate snapshot, isolated Cargo output, throwaway application identifier, private WebView2 profile and an ephemeral loopback debugging port scoped to this test child. It uses the real picker, selection card, Rust supervisor and native UI Automation workers. The live verifier checks the actual listing fields against the freshly created fixture processes and validates the exact signed plans before excluding them from portable evidence. Timings, application hashes, nonces, keys, and anchors change on each run.

Both fixture windows close over dedicated stdin pipes. The manager waits at most 150 seconds and each window has an independent 180-second fallback. The WebView and dialog helpers are limited to the spawned children. Scratch build files, local application data under the generated lab identifier and WebView profile remain for diagnosis. Only explicitly reviewed redacted evidence belongs in version control.

## Trust boundaries

Production verification refuses the unsigned fixture. The standalone test-only reader asserts that rejection, checks hashes of the release assembly and fixture executable, binds both leases by process start, window handle, title and local image path, and calls only the release observation implementation. It never enumerates unrelated windows. There is no test switch in the production binary. Never ship or deploy a test executable.

Microsoft recommends a [separate MTA worker for accessibility calls](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-threading). The reader keeps the passive marker on its own UI thread. [Job objects](https://learn.microsoft.com/en-us/windows/win32/procthread/job-objects) bound worker resources and lifetime. Access to other processes still requires its own controls. [AppContainer window isolation](https://learn.microsoft.com/en-us/windows/win32/secauthz/appcontainer-isolation) restricts cross-window interaction, so a production deployment needs a narrowly scoped native broker outside any untrusted worker sandbox. An [Authenticode check](https://learn.microsoft.com/en-us/windows/win32/api/wintrust/nf-wintrust-winverifytrust) concerns the signed file. It cannot establish that a script, extension or document running inside a trusted application is safe.
