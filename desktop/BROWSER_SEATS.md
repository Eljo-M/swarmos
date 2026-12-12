# Two isolated local browser checks

A completed Work page or Studio project can be opened in two disposable Chrome profiles. The app asks for a separate Windows approval for each test. Both profiles run in the dedicated SwarmOS-L2 guest under the non-root account swarm. A wide viewport measures 1100 × 720 and a narrow one measures 390 × 780. The narrow layout uses desktop Chrome with less horizontal space. It does not emulate a phone.

## What each browser does

- **Static Work page** — Rebuild the signed HTML from the exact approved preview and compare the bytes before opening it. Check a visible heading, horizontal overflow, and the first and last content blocks in opposite directions. A preview that omitted its title cannot be reconstructed safely and is refused. Script execution is blocked by the page and response policies. The renderer has no live outbound links, controls or forms.
- **Studio batch planner** — Check the signed index, stylesheet and app source against the embedded template and typed project dimensions. Set the plate width to 300 mm in the wide view and the depth to 220 mm in the narrow view. Check focus, edited values, field validity and the calculated counts. Rust recomputes the fit for both orientations. Only the project's original built-in calculator is allowed. A screenshot records observed pixels, and a signed count records the application result.
- **Evidence** — Retain three PNGs and observation descriptors for each browser, the approved manifest, a summary, the anchor and eight signed receipts. The original input files stay untouched. The controls report width overflow as a finding. A complete check can still have a layout issue. Captures contain project text. Review them before sharing.

The browser accepts no URL, filesystem path, executable, JavaScript, arbitrary selector or connection string from the UI or a model. A single invalid-domain origin hosts an in-memory map of one or three exact byte strings. Playwright fulfills only those GET requests, once each. The network namespace is isolated independently of interception. Downloads, popups, workers that could intercept requests, navigation to other documents, forms leaving the page and network-backed assets are outside this profile. Use the separately approved text reader for public pages.

## Reproduce the guest installation

This is a pinned lab image, not an automatic installer. The desktop command never downloads software or escalates privileges. The separate setup utility creates one new immutable guest directory under `/opt`. The operator must already trust the specific distribution and its root filesystem, Windows checkout, WSL runtime, package sources and provisioning code. Do not target a personal distribution or use an untrusted copy renamed to SwarmOS-L2.

1. Prepare a dedicated WSL2 Ubuntu 24.04 amd64 guest named `SwarmOS-L2`. It needs Python 3.12, dpkg-deb, systemd as PID 1 with a user manager for `swarm` UID 1000, cgroup v2 CPU, memory, swap and task controllers, Bubblewrap with unprivileged user namespaces, Xvfb, xkbcomp, X11 data, Fontconfig, DejaVu and libatomic1. Verify the remaining Linux shared libraries against the [Playwright 1.66 Ubuntu 24.04 list](https://github.com/microsoft/playwright/blob/v1.66.0/packages/playwright-core/src/server/registry/nativeDeps.ts). The pinned staging includes the ALSA runtime and Liberation fonts. Resolve missing base libraries through the distribution's authenticated image build. No changes to global WSL configuration, Windows security, kernel namespace restrictions or the existing reader and editor policies are needed for the tested guest.
2. On a trusted connected packaging host, acquire exactly the six files in [the pinned installer](guest/browser_seats/provision.py). Use the filenames as written. Verify [Google's Linux signing identity](https://www.google.com/linuxrepositories/) and the signed [Chrome APT release](https://dl.google.com/linux/chrome/deb/dists/stable/InRelease) before trusting the Packages digest and the stable amd64 entry. The primary key for this capture was `EB4C1BFD4F042F6DDDCCEC917721F63BD38B4796`. For Ubuntu, verify the signed Noble and Noble Updates archive indexes, then their Packages hashes and package digests. Validate wheel hashes and available [PyPI provenance](https://docs.pypi.org/attestations/). Stage only verified files in a local folder.
3. Use a trusted Windows Python 3.12 interpreter from the repository root. First verify the package directory without starting WSL. The second command explicitly creates the guest runtime as guest root. The utility verifies every file in memory before transfer. The guest repeats the checks before extraction and compares the final manifest to the fixed digest. No package maintainer scripts, global package registrations, services or browser profiles are installed. Existing target directories are never replaced.

```powershell
python -I -B desktop/guest/browser_seats/provision.py C:\SwarmOS-Packages
python -I -B desktop/guest/browser_seats/provision.py C:\SwarmOS-Packages --install
```

| File | Source | Purpose |
|---|---|---|
| `google-chrome-stable_159.0.8154.58-1_amd64.deb` | [Google stable package](https://dl.google.com/linux/chrome/deb/pool/main/g/google-chrome-stable/google-chrome-stable_159.0.8154.58-1_amd64.deb) | Headed Chromium-based browser |
| `libasound2-data_1.2.11-1ubuntu0.6_all.deb` | [Ubuntu archive](https://archive.ubuntu.com/ubuntu/pool/main/a/alsa-lib/libasound2-data_1.2.11-1ubuntu0.6_all.deb) | ALSA data dependency |
| `libasound2t64_1.2.11-1ubuntu0.6_amd64.deb` | [Ubuntu archive](https://archive.ubuntu.com/ubuntu/pool/main/a/alsa-lib/libasound2t64_1.2.11-1ubuntu0.6_amd64.deb) | Chrome shared library dependency |
| `fonts-liberation_2.1.5-3_all.deb` | [Ubuntu archive](https://archive.ubuntu.com/ubuntu/pool/main/f/fonts-liberation/fonts-liberation_2.1.5-3_all.deb) | Local Latin font family |
| `playwright-1.66.0-py3-none-manylinux1_x86_64.whl` | [Microsoft Playwright on PyPI](https://pypi.org/project/playwright/1.66.0/#files) | Python driver and private Node executable |
| `greenlet-3.5.6-cp312-cp312-manylinux_2_24_x86_64.manylinux_2_28_x86_64.whl` | [Greenlet on PyPI](https://pypi.org/project/greenlet/3.5.6/#files) | Python synchronous driver dependency |

The expected manifest is `a74a5d27772cf5aa06db965f8d8c70b0f750c1bfe4279168f91f51336fbd4240`. The directory is `/opt/swarmos-webseat24-5ab9d93f3a84`. These pins are a reproducibility boundary. They do not provide browser updates. Before a public release, rotate to a currently supported and patched browser, review packaging and redistribution rights, regenerate the authenticated manifest, update the version and policy checks, and repeat both browser tests. Archived package links can expire. When pins cannot be verified, leave the feature unavailable. Do not substitute an arbitrary executable.

## Runtime boundary

The explicit availability check verifies the installed package manifest and actual systemd resource controls. It does not launch Chrome. Launch requires a fresh approval. The controller verifies sandbox status before the broker releases page data to either profile. The two seats must report different user, PID, network, mount and IPC namespace identities. Both use independent Xvfb servers without TCP. Chrome receives a read-only private X11 socket and no user desktop socket, shell, drive mount or WSL interop path. Xvfb has its own narrower utility environment for keyboard setup. The browser has its own tmpfs home, temporary directory and shared memory. Closing a seat discards that profile.

The dedicated browser policy allows the nested namespaces needed by the [Chromium Linux sandbox](https://chromium.googlesource.com/chromium/src/+/main/sandbox/linux/README.md). It explicitly enables [Chromium sandboxing in Playwright](https://playwright.dev/python/docs/api/class-browsertype), checks namespace and Seccomp-BPF status, and uses a private debugging pipe. Other SwarmOS worker policies keep their current nested-namespace restrictions. A host that blocks Chromium's sandbox is unsupported. Leave those protections in place.

Each transient service is limited to one CPU-equivalent, 896 MiB, zero swap and 384 tasks, with a 25 second runtime and a two second stop timeout. [Linux cgroup v2](https://docs.kernel.org/admin-guide/cgroup-v2.html) accounts for descendants. Two agents can therefore use up to two CPUs and 1792 MiB of the guest budget plus host overhead. The app stops its own random service names. A browser stop does not terminate a distribution. Both seats share the guest kernel and are not separate machines. This design does not attest the guest or support arbitrary untrusted web applications.

## Independent checks

Collect the approved asset hashes from the original project before testing. Preserve the source run's anchor, selected slot, and returned browser anchor through a trusted route outside either evidence directory. Create the following separate JSON object.

| Key | Work page | Studio project |
|---|---|---|
| `anchor` | Browser result anchor | Browser result anchor |
| `source_anchor` | Completed Work anchor | Completed Studio anchor |
| `slot` | Zero-based Work output index | `null` |
| `assets` | Array containing the HTML SHA-256 | Three SHA-256 strings for index.html, style.css, app.js in that order |
| `part` | `null` | Array containing original width and depth in mm |

Use lowercase hex. The independent [browser verifier](../eval/desktop_examples/check_browser.py) requires the same trusted runtime source and line endings as the tested build. The example checks a pinned platform profile. The default software profile is `Ed25519-SW`.

```powershell
python -B eval/desktop_examples/check_browser.py C:\Evidence\browser C:\Pins\browser.json --source-folder C:\Evidence\source --algorithm ES256-TPM-PCP
python -B -m unittest eval.desktop_examples.test_check_browser
cargo test --offline --locked --manifest-path desktop/Cargo.toml browser_seats:: -- --include-ignored --test-threads=1
```

With the original folder, the verifier checks the signed source events and selected asset bytes. It does not reopen the project or review unrelated products. Without that folder the input is a pinned commitment only. The verifier checks frame digests, PNG structure, viewport sizes, causal order, observed control coordinates, projected counts, issues and the recomputed overlap interval. These are signed client observations. They cannot independently establish timing, what a human saw, semantic correctness, operator presence or hardware attestation. No URL is fetched during verification.
