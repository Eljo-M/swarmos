# SwarmOS desktop · Private Windows preview

This is a local file audit with a bounded model planner, signed copy operations and two optional Linux report editors. It is the first desktop slice of the product lock. The marketing website has its own entry point and build.

## Use it

Keep the extracted folder together. Run SwarmOS.exe as a regular user on Windows x64 with WebView2. **Try four sample files** creates four small real files under your temporary directory. **Choose files** selects your own documents. Up to 32 ordinary local files, 8 MiB each. Prefer short names and user-controlled local folders. No network drives, cloud placeholders, duplicate names or links.

1. Inspect the proposed folders and per-file digests. The inventory workers hash content in parallel. A repeated file is kept under Duplicates. The first selected occurrence is the reference.
2. Optionally type “Keep only duplicate copies” into Local planner. The model can propose all currently checked files, unique content, extra copies, documents, data, slides or images. Choose **Use this selection** to revise the plan. A small model can misinterpret requests. Check the selection. The model receives your typed request and a fixed classification prompt. It receives no file data. Never type secrets.
3. **Approve & organize** creates a fresh managed folder. The app checks the source digests again, copies files, makes a second full snapshot and groups copies. It never reorganizes the selected source folder. Leave space for at least twice the selected bytes plus overhead. Inspect the saved folder and **Receipts**. The key is software Ed25519 sealed by Windows DPAPI. Independent trust requires a separately authenticated key and final digest. A valid signature does not make a model answer true.
4. **Computers → Run both editors** launches two bounded X11 workers in the selected trusted WSL2 distribution. They write an inventory and a duplicate report in GNU nano. Each sees just categories, sizes and anonymous content group numbers. The windows are real screen captures. The last image stays visible after exit. Use **Open reports** to inspect the resulting text. They describe the selected inputs at review time.
5. **Restore snapshot** reverses the workspace moves and compares the original tree hash. Edits block restore. One-click restore requires the active session. Starting a new audit or closing the app ends this option. The workspace, immutable-by-convention snapshot, reports and receipts remain under Saved files. No automatic cleanup. After an interrupted import inspect any partial files and the snapshot before doing anything else. Escape in the app requests cooperative stop for supported running operations. It cannot undo an already completed operation.

## Models

The included Qwen2.5 0.5B Q4_K_M runs through llama.cpp on CPU when requested. The local model process runs in a kill-on-close Windows Job Object. Select another trusted local GGUF or find chat models served on a user-specified 127.0.0.1 port. This client supports OpenAI-compatible /v1/models and /v1/chat/completions without an external key. Authenticated Studio access in the earlier client is separate. A server can forward a request elsewhere. Only use a server you trust. An incompatible reply is refused. Signed planner and report records live beside their local run data.

## Optional editor prerequisites

On this development PC, SwarmOS-L2 is already configured. Other PCs need an explicitly trusted x86-64 Ubuntu 24.04 WSL2 distribution, a non-root Linux account, user namespaces and the packages below. Select the actual distribution and user under Computers. The app never provisions a distro or chooses an arbitrary default. This preview runs reviewed workers only. It is unsuitable for untrusted applications or code.

```sh
sudo apt-get install --no-install-recommends bubblewrap xvfb xterm xfonts-base python3-xlib python3-pil nano
```

Each seat uses its own namespaces, read-only runtime files and bounded temporary storage. Guest processes exit after readback. Only the resulting reports and receipts persist in Windows. Frame delivery follows captured operations. No 60 fps guarantee or continuous desktop stream. No arbitrary Windows control, autonomous cloud jobs, hardware attestation or multi-device task dispatch in this executable.

## Build and verify from the repository

Use a Windows Rust toolchain, WebView2 and a matching linker. The tested GNU toolchain used RUSTFLAGS=-C link-self-contained=yes. Set CARGO_TARGET_DIR to a private build folder. The bundled application assets exclude model weights and runtime binaries from Git. Supply the licensed runtime and models alongside the executable for the local planner. The workspace audit works without them.

```powershell
cargo test --manifest-path desktop/Cargo.toml --locked
cargo test --manifest-path desktop/Cargo.toml --locked real_seats -- --ignored --nocapture
cargo build --manifest-path desktop/Cargo.toml --locked --release
```

The optional real_seats test expects SwarmOS-L2 and swarm. The separate ignored exchange test requires private fresh challenges and an authenticated fixture directory. Use an independent verifier for external evidence. Do not treat a test fixture, marker or peer message as authority to execute a command.
