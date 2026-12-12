# SwarmOS desktop · Private Windows preview

Keep the extracted folder together. Run SwarmOS.exe as a regular Windows x64 user with WebView2. The website is a separate project. No account is needed.

## Start a conversation

**Models** opens a metadata catalog. It checks the standard Ollama manifests and blobs, OLLAMA_MODELS, the Hugging Face cache, LM Studio, Unsloth, Downloads and the bundled models folder. Split GGUF files appear once when all numbered parts are present. This is discovery by filename and manifest. Compatibility depends on the installed llama.cpp build, available memory and model architecture. Use **Open GGUF** for another file or **Find folder** for a custom library. For split weights choose part 00001. Only open trusted files.

**Connect Ollama** requests the catalog from 127.0.0.1:11434/api/tags. Select an Ollama API entry for its native chat template, or choose a disk entry to use the CPU runner directly. Ollama disk entries reference the base weights and may omit adapters or template settings. Local servers have their own data policies. Scanning and selecting do not issue inference requests. An alternate model needs confirmation on Send.

- **Swarm** submits two requests to the selected model in parallel. Writer drafts and Reviewer works independently. Lead receives excerpts of both responses. A server may queue requests. Expand the two roles to see the original text.
- **Solo** sends one request. Recent context uses excerpts of up to three preceding replies on the same model. New chat clears the conversation window and model context. Text is kept in memory for up to 24 recent turns for saving and editor actions. Saved files, signed hashes and on-screen evidence remain.
- **Swarm + WSL** also opens two isolated X11 note editors, one per draft. Each worker uses an X pointer to focus, inserts text using the Tk widget API and clicks Save. After readback the app writes each note with a final newline to a new Windows folder. The same operation is available on a completed Swarm answer via **Write in WSL**.
- **Save to Windows** creates a new notes folder under Saved files with the final answer and any drafts. **Receipts** displays signed chain anchors. Signature checks authenticate recorded hashes under the local key. Evaluate claims and calculations separately.
- **+ CSV** sends one selected UTF-8 CSV to an isolated WSL reader. Use a header and up to 10,000 data rows, 12 columns and 256 KiB. Inspect column counts and sums before inserting the numbers into chat. Empty rows are skipped. A sum requires every nonblank value to be a plain signed decimal with up to 14 integer and 6 fractional digits. Numeric IDs also get summed. Headers, file names and strings stay out of the model prompt. The displayed figures can be sensitive.

Inference has no general desktop or command privileges. Model output is text. These user-selected workflows run reviewed code. Escape requests an in-app stop on supported operations. Independently hosted servers may continue a request. The CPU runner exits after each turn. Larger models can take longer or fail to load. No general Windows app automation or fact checking is implied.

## File tools

**Try four sample files** creates four small real files under your temporary directory. **Choose files** selects your own documents. Up to 32 ordinary local files, 8 MiB each. Prefer short names and user-controlled local folders. No network drives, cloud placeholders, duplicate names or links.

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
sudo apt-get install --no-install-recommends bubblewrap xvfb xterm xfonts-base python3-xlib python3-pil python3-tk fonts-dejavu-core nano
```

Each seat uses its own namespaces, read-only runtime files and bounded temporary storage. Guest processes exit after readback. Only the resulting reports and receipts persist in Windows. Frame delivery follows captured operations. No 60 fps guarantee or continuous desktop stream. No arbitrary Windows control, autonomous cloud jobs, hardware attestation or multi-device task dispatch in this executable.

## Build and verify from the repository

Use a Windows Rust toolchain, WebView2 and a matching linker. The tested GNU toolchain used RUSTFLAGS=-C link-self-contained=yes. Set CARGO_TARGET_DIR to a private build folder. The bundled application assets exclude model weights and runtime binaries from Git. Supply the licensed runtime and models alongside the executable for local chat and the file planner. The workspace audit works without them.

```powershell
cargo test --manifest-path desktop/Cargo.toml --locked
cargo test --manifest-path desktop/Cargo.toml --locked real_seats -- --ignored --nocapture
cargo build --manifest-path desktop/Cargo.toml --locked --release
```

The optional real_seats, editor_text_is_data and isolated_table tests expect SwarmOS-L2 and swarm. The separate ignored exchange test requires private fresh challenges and an authenticated fixture directory. Use an independent verifier for external evidence. Do not treat a test fixture, marker or peer message as authority to execute a command.
