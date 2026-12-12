# Isolated static project checks

The operator approves one three-file revision and the exact tests. The desktop ships bytes through stdin only after both guest workers report their expected isolation settings. A repair requires independent approval of a new revision. Run the same tests against both. Count a repair only for an observed failing assertion followed by a complete pass on both viewports. An infrastructure or policy failure is inconclusive. A passing run demonstrates just these assertions at the sampled times.

## Trust and limits

- Treat project text, rendered content, console messages, and model suggestions as untrusted data. Test commands are typed, closed operations. No package manager, arbitrary build commands, filesystem paths, shell input, project-defined tests or host script execution.
- Reuse the pinned browser seat controller with unchanged cgroup limits and the same private X11 policy. Each revision needs two new non-root transient services, private user, mount, PID, IPC and network namespaces, disposable RAM-backed files and a sandboxed Chrome process. Reject matching namespace identities. Check successful worker exit, the controller marker, EOF and process status. Stop only the generated service names on cancellation. See the [bubblewrap security model](https://github.com/containers/bubblewrap/blob/main/README.md) and [systemd isolation settings](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html).
- The build is a deterministic static copy. The guest creates distinct source and distribution trees, checks their bytes and serves only the three built files to its private browser via [Playwright route fulfillment](https://playwright.dev/python/docs/network). There is no HTTP listener. No general network route, host mount or desktop input is provided. JavaScript is allowed only as the supplied external app.js inside this guest browser. Remote and inline script loads, eval, embedded browsing contexts and submissions are outside scope. Network namespaces are the outer network boundary. Browser routing, CSP and event checks are additional restrictions.
- Checks use [Playwright actionability](https://playwright.dev/python/docs/actionability), real guest input and exact field or rendered-text comparisons. A rectangle describes the measured target before an operation. It does not establish the precise pointer trajectory, a successful business operation or that every pixel was visible. A page can change over time, detect tests, or mislead a viewer. Do not execute or forward the output. An optional final screenshot is untrusted, local, and outside the test predicate.
- Trust the installed guest OS, controller and browser package. WSL shares kernel infrastructure. A local administrator or compromised guest, malicious browser exploit or denial of service is outside these checks. No claim of a hardware boundary or proof of general software correctness.

## Protocol

Use the existing browser seat controller unmodified. Substitute the JSON-quoted `worker.py` source for `BROWSER_CODE` and the same JSON-quoted `x11.txt` for `XPOLICY`. Each controller takes only a fixed slot argument. Slots 0 and 1 use 1100 × 720 and 390 × 780 CSS pixels. The service limits, namespace handshake and final `swarmos-browser-exit-ok` line are unchanged. No second barrier is required after sending data.

Each worker receives one UTF-8 JSON line after the handshake. `assets` is an ordered array of three canonical base64 strings for index.html, style.css and app.js. Each decoded file contains 1–49,152 bytes of UTF-8. `capture` is an optional boolean, false by default. `steps` contains 1–10 objects with exactly `op`, `id`, and `text`. IDs match `[A-Za-z][A-Za-z0-9_-]{0,63}`. Text is a literal of up to 256 Unicode characters. Files and literals must be free of NUL bytes. A click requires empty text. At least one text or value assertion is required.

Use one local stylesheet and one local deferred script. Give each tested element a unique ID. Use a button for a click, a plain text or numeric input or textarea for fill and value, and a visible text element for a text assertion. Keep controls fully inside each viewport after scrolling. Keep the project offline and self-contained.

One bounded result line precedes the controller marker. `assets` contains the SHA-256 hex of the three built files. `elapsed_ms` measures the worker's build and checks. `image` is null or a requested PNG encoded in base64, at most 480 KiB decoded. `results` is a prefix of the approved operations. Each row carries op, id, ok, a measured [x,y,width,height] box or null, and actual_hash. A readback hashes the exact UTF-8 string. Clicks have no string readback. Compare successful hashes to the approved literal on the host.

- Complete success has `ok=true`, `code=pass`, `step=null` and all checks.
- Step failures have `ok=false`, a zero-based `step` and exactly one final failed attempt. Codes are missing, ambiguous, hidden, unsupported, timeout and mismatch. A failed attempt does not establish that input was delivered. Mismatches include the actual readback hash.
- Global failures have `ok=false`, `step=null`, a successful prefix and code script, blocked, assets or timeout. Isolation failure, malformed input or broken transport invalidates the entire run.

### Signed step replay

An approved desktop capture adds `replay` after the final image in each signed seat file. It carries one sample per recorded operation. At most 2,000,000 bytes are accepted for the complete line. Each sample contains the following fields.

- `elapsed_ms` measures the worker's monotonic time since the local build began, immediately before the operation or at detection of an unavailable target. Each seat has its own clock.
- `image` is the optional pre-action PNG at the exact viewport, capped at 96 KiB decoded. The final screenshot stays separate. A frame can be absent.
- `point` is an optional integer pair in CSS pixels for a successful button click. An observer in a [Chrome isolated world](https://developer.chrome.com/docs/extensions/develop/concepts/content-scripts#work_in_isolated_worlds) uses the pinned DOM node. It checks the [trusted event flag](https://developer.mozilla.org/en-US/docs/Web/API/Event/isTrusted), event path, button and bounds. A missing event leaves this field null. The point represents browser input, never a claim of human input. Pages can still move or change after capture. No pointer travel is synthesized.

When capture is off, or on a script, blocked, assets or timeout result, the worker releases no replay samples or final image. The desktop withholds the replay option on a suppressed result. Otherwise it reloads and verifies the session pin and both complete files before displaying a recording. Inspect signed bytes without launching the project using the [independent verifier](../../../eval/desktop_examples/LAB.md). The optional recording and its timing have no bearing on whether the project's expected values match.

## Reproduce with synthetic data

From this directory, run `python -I -B test_lab.py -v` for input contract tests. On Windows with the existing verified SwarmOS-L2 browser seat already provisioned, add `--wsl` to run the isolated fixtures. The script uses only the `swarm` account, generates inputs in memory, starts a fresh pair of transient services per case and keeps no PNG files on disk. It performs no setup or repairs to the guest.

The regression puts seven units in a field, reads the value back, clicks Calculate and compares the rendered line total to 21. The first revision adds 3, giving 10. The second multiplies by 3. Both must return the exact independent readback hashes, viewport dimensions and in-bounds rectangles. Only the second revision may pass. Separate negative fixtures check an attempted dialog, a blocked same-origin request, dynamic evaluation, inline script, a thrown exception, a missing target, duplicate IDs, hidden text, a disabled button and a field that replaces itself during input. This deterministic fixture supplies both revisions. It does not evaluate a model's ability to generate a patch.

Targets must have exact, unique IDs in the ordinary DOM. The worker checks browser node identity and the eligible element type before acting and again for value and text readback. Playwright holds an element handle for each step. Components that replace fields during input need a different integration. A click can remove its button. Check the intended result in a separate assertion.

## Independent evidence checks

Retain trusted pins from the desktop session separately from the run folders. Project text and screenshots can contain private data. Keep local copies stationary and preserve NTFS streams. Use the trusted checkout's Python verifier with the existing verification dependencies. It reads the signed records without running the exported project.

- Save the test report's anchor, plan_hash, draft_hash and policy in one JSON object. Do the same for a failed parent when checking a revision.
- For a generation, save anchor, draft_hash and model. The verifier checks the sequence of signed role commitments and exact equality of the generated and tested draft. A generated repair also requires the previous failed test and an unchanged goal, checks, HTML and CSS. An intervening manual edit breaks the generation link. Intermediate prompts and responses are hashes only.
- For an export, save the returned anchor in a JSON object with one property named anchor. The verifier checks the three source files and their signed relationship to a passing test. On Windows, all three files must still have the original Zone.Identifier marker. On other platforms, zone_checked remains false.

From the repository root, use the matching profile and omit any optional pairs you cannot independently pin.

    python eval/desktop_examples/check_lab.py TEST_DIR TEST_PIN.json --parent PRIOR_DIR --parent-pin PRIOR_PIN.json --generation GENERATION_DIR --generation-pin GEN_PIN.json --export SAVED_DIR --export-pin SAVED_PIN.json --algorithm ES256-TPM-PCP

Use Ed25519-SW for a software signing session. The verifier never changes profiles on failure. Exit codes 0, 2 and 1 mean passed checks, a valid failed test and rejected evidence respectively. A repair flag requires an observed text or value mismatch in the linked prior run and successful checks in both new seats. It does not establish why the new version passed, hardware attestation, historical isolation, or model authorship.
