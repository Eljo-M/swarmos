# Isolated Unsloth Studio inference lab

The lab exercises a real local Studio server with a fixed synthetic arithmetic question. It is an engineering test for a dedicated **SwarmOS-L2** WSL guest. It has no connection to a personal Studio profile. Its one-shot broker accepts only the reviewed desktop test request. Never use it as a general model endpoint.

## Evidence from the development trial

The operator harness staged the reviewed packages in a transient guest filesystem, started Unsloth Studio 2026.12.8 with server tools disabled, created an ephemeral inference credential and observed an empty authenticated catalog. With only the approved Qwen2.5-0.5B-Instruct-Q4_K_M file present, the server reported one loaded model under that name. The separate `quant` field was absent or null. The file digest pinned the input independently.

A single direct `POST /v1/chat/completions` returned the expected digit `5`. That call took 626 ms after loading. The entire recorded trial took approximately 19 seconds including staging and cleanup. The guest cgroup peak was 2,466,840,576 bytes. The service then unloaded the model, verified no loaded entry remained, revoked its key and stopped. A separate Node client received two matching real catalog responses through the private broker and closed the control pipe before inference. The service stopped again.

The Tauri 28b trial subsequently completed the same question through the broker with the app's 384-token ceiling. The model returned `5` without a local arithmetic or draft override. The two signed records ended at `53090026f7d6251496befcee7da192620e751e2bb5104fbf4d5a095cc3d4d642`. The operator confirmed unload, revocation and an inactive service. This digest identifies the observed run. Independent verification also needs its complete external trust pin and receipts.

These observations are local functional checks. They do not establish hardware attestation, general answer quality, throughput, native Windows installation support, GPU fine-tuning, training dataset import or adapter promotion. The direct test used a 16-token limit. The reusable harness replaces the original operator-specific cache and model paths with explicit arguments. Its archive and protocol checks were rerun offline. Repeat the live steps for any release under evaluation.

## Trusted inputs

Use a reviewed checkout and Windows CPython 3.12 or newer. The lab uses the standard library with isolated imports. It requires an existing dedicated WSL2 Ubuntu guest named `SwarmOS-L2`, user `swarm` with UID 1000, CPython 3.12, x86-64 glibc 2.39, bubblewrap, user systemd, private namespaces and cgroup v2 accounting. The CPU prebuild needs the standard glibc, GCC runtime, OpenMP, C++ and OpenSSL 3 libraries. Confirm at least 4 GiB of available guest memory plus host headroom. Preserve disk safety reserves.

| Input | Expected identity |
|---|---|
| `eval/unsloth_lab/candidate.json` | SHA-256 `6eda096fdbd6c5c4cf9c9215cb68b91d1d4cd0396311e9fbebff643a563a1eba`, UTF-8 with LF |
| Python wheel set | 141 files including [Unsloth 2026.12.8](https://pypi.org/project/unsloth/2026.12.8/) and [unsloth-zoo 2026.12.6](https://pypi.org/project/unsloth-zoo/2026.12.6/) |
| CPU runtime | [Unsloth's llama.cpp release](https://github.com/unslothai/llama.cpp/releases/tag/b13146-mix-b2e591c), Linux x64 CPU, SHA-256 `b38e643af0bc352e07d34569f9f8ce0bceb230da5249d65fb244954e80a1fb4a` |
| Approved GGUF | 491,400,032 bytes, SHA-256 `74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db` |

The manifest contains public filenames, sizes, versions, hashes and locations only. The frozen set uses Studio's own requirements and [GGUF-only dependency policy](https://github.com/unslothai/unsloth/blob/main/studio/backend/requirements/no-torch-runtime.txt). General training dependencies intentionally remain incomplete. For example, Torch and Triton are absent and TRL's dataset requirement conflicts with the Studio pin. Do not resolve missing dependencies automatically, run a vendor setup script, or use this environment for training. Archived releases can disappear. Stop on any mismatch and review a new manifest independently before reuse. Package hashes protect integrity relative to the reviewed sources. They cannot establish publisher trust or eliminate supply-chain risk.

## Stage and verify

Run from the repository root. Select an empty dedicated local fixed-drive directory outside synced folders. Only the explicit staging command needs internet access. It checks per-version PyPI metadata and the official GitHub release assets and manifests. It downloads approximately 293 MB of pinned archives. It never downloads the model. No software is installed into Windows or the guest. Skip staging if the exact cache is already available.

```powershell
$cache = Join-Path (Get-Location) 'work\studio-lab-cache'
New-Item -ItemType Directory -Path $cache -ErrorAction Stop | Out-Null
python -I -B -S eval/unsloth_lab/stage.py --cache $cache
python -I -B -S eval/unsloth_lab/verify.py --cache $cache
python -I -B -S eval/unsloth_lab/test_bridge.py
```

The offline verifier expects exactly 142 archives, 293,326,463 compressed bytes and 937,596,565 uncompressed bytes. It checks 17,812 wheel files, RECORD hashes and local CPU archive link targets. No wheel `.pth` files are permitted. One nested vendor sandbox `sitecustomize.py` is present. Its directory stays outside Python's search path. Vendor console scripts are never installed. The protocol tests use in-memory bytes only.

## Run an authorized trial

The first command starts only Studio and checks authenticated model discovery without accepting a model path. For the other modes, supply the path to the single approved GGUF already on the machine. Use each operation separately and with authorization. Stop if verification fails or the service does not close.

```powershell
python -I -B -S eval/unsloth_lab/trial.py check --cache $cache
$model = 'C:\ReviewedQA\Qwen2.5-0.5B-Instruct-Q4_K_M.gguf'
python -I -B -S eval/unsloth_lab/trial.py load --cache $cache --model $model
python -I -B -S eval/unsloth_lab/trial.py test --cache $cache --model $model
```

- `check` verifies the isolated service, authenticated startup and empty resident set.
- `load` independently validates the model hash, loads it, checks the exact public ID and unloads it.
- `test` additionally checks the resident model again and sends one fixed text request asking what two plus three equals. Require `correct: true`, a normal text stop and response text SHA-256 `ef2d127de37b942baad06145e54b0c619a1f22327b2ebbcfbec78f5564afe39d`. No arbitrary prompts are accepted.
- For every run, check revocation, cleanup and `Service closed inactive`. Keep only redacted timing, hash and status evidence. Never save the admin password, inference key or control token.

## Isolation and operator control

The host streams reviewed bytes into the transient guest over inherited pipes. Both sides rehash each input. The app tree and model are read-only inside bubblewrap. The server has disposable storage, no access to the operator's home or Windows drive mounts, and no shell or GPU. A [private network namespace](https://man7.org/linux/man-pages/man7/network_namespaces.7.html) contains loopback only. Do not add an external listener, WSL port forward or shared browser profile. The guest shares a kernel and still requires a trusted host and reviewed packages.

The user service caps memory at 4 GiB, swap at zero, CPU at two equivalents, tasks at 256 and runtime at 180 seconds. A watchdog targets only the owned random unit. The service uses a fresh password over a child pipe and an inference-only key. Both stay inside the guest. As explained in the [Studio API guide](https://unsloth.ai/docs/basics/api), launcher settings can override a client tool preference. This harness uses both `--disable-tools` and `enable_tools:false` and turns off tunnels. The app's ordinary connection to a separately managed server cannot enforce that independent server's configuration.

## One-shot desktop QA

Use only a private test WebView and a parent process that controls both pipes. Spawn `trial.py bridge` with the same cache and model arguments. The single JSON line on stdout contains `port` and `token`. It is sensitive. Never print, persist or include it in diagnostic logs. Read stderr separately. The token authenticates only the temporary Windows loopback broker. The genuine Studio key remains in the guest.

```javascript
const { spawn } = require("node:child_process")
const { createInterface } = require("node:readline")
const { once } = require("node:events")

async function checkDesktop(python, cache, model, reviewedUI) {
  const child = spawn(python, [
    "-I", "-B", "-S", "eval/unsloth_lab/trial.py", "bridge",
    "--cache", cache, "--model", model
  ], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true })
  child.stderr.resume()
  const closed = once(child, "close")
  const lines = createInterface({ input: child.stdout })
  const stop = () => { if (child.stdin.writable) child.stdin.end("STOP\n") }
  child.stdin.on("error", () => {})
  const timer = setTimeout(stop, 135000)
  try {
    const ready = await Promise.race([
      once(lines, "line").then(([line]) => JSON.parse(line)),
      closed.then(() => { throw Error("Lab closed before ready") })
    ])
    // reviewedUI must handle its own timeout, avoid logging credentials
    // and respect the native confirmation for each operation.
    await reviewedUI(ready.port, ready.token, "What is 2 plus 3? Reply with one digit only.")
  } finally {
    clearTimeout(timer)
    stop()
    const [code] = await closed
    if (code !== 0) throw Error("Studio QA did not finish cleanly")
  }
}
```

The listener closes after two authenticated `GET /v1/models` requests and one `POST /v1/chat/completions`, or on cancellation. Allow at most 90 seconds after readiness. Choose the Unsloth profile, select the exact loaded model, then use Single mode with no team, routing proposal, attachment or history. The broker compares every JSON field to the fixed application request. It passes operation codes over the pipe and reconstructs the same reviewed request in the guest. JSON serialization can differ. It never forwards arbitrary HTTP, headers, credentials or prompt bytes. This tests the application through a constrained intermediary. It cannot certify direct Windows-to-Studio credential handling. Distinguish the model's recorded completion from any subsequent local arithmetic check.
