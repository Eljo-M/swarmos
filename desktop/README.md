# SwarmOS desktop · Private Windows preview

Keep the extracted folder together. Run SwarmOS.exe as a regular Windows x64 user with WebView2. The website is a separate project. No account is needed.

## Start a conversation

**Models** opens a metadata catalog. It checks the standard Ollama manifests and blobs, OLLAMA_MODELS, the Hugging Face cache, LM Studio, Unsloth, Downloads and the bundled models folder. Split GGUF files appear once when all numbered parts are present. This is discovery by filename and manifest. Compatibility depends on the installed llama.cpp build, available memory and model architecture. Use **Open GGUF** for another file or **Find folder** for a custom library. For split weights choose part 00001. Only open trusted files.

**Connect Ollama** opens the server settings. **Check models** requests the local catalog and load status after Windows approval. Select an Ollama API entry to use its native template, or choose a disk entry to run the weights directly. Disk entries can omit adapters or template settings. Scanning and selecting send no inference requests.

- **Recommended** lets the selected model divide the request using the embedded coordinator instructions. Auto may answer directly. Swarm and Swarm + WSL request two to four specialists by default. Move the **Agents** slider to request exactly one to four specialists. The coordinating model plans and combines responses separately. Workers share the selected model, with up to two concurrent model requests. A server can queue requests. Review the team plan and expand individual contributions. The model can repeat tasks, use an unsuitable role or get facts wrong.
- **Solo** sends one request. Recent context uses excerpts of up to three preceding replies on the same model. New chat clears the conversation window and model context. Text is kept in memory for up to 24 recent turns for saving and editor actions. Saved files, signed hashes and on-screen evidence remain.
- **Swarm + WSL** also opens isolated X11 note editors in batches of two, one per contribution. Each worker uses an X pointer to focus, inserts text using the Tk widget API and clicks Save. After readback the app writes each note with a final newline to a new Windows folder. The same operation is available on a completed Swarm answer via **Write in WSL**.
- **Save to Windows** creates a new notes folder under Saved files with the final answer and any drafts. **Receipts** displays signed chain anchors. Signature checks authenticate recorded hashes under the local key. Evaluate claims and calculations separately.
- **+ CSV** sends one selected UTF-8 CSV to an isolated WSL reader. Use a header and up to 10,000 data rows, 12 columns and 256 KiB. Inspect column counts and sums before inserting the numbers into chat. Empty rows are skipped. A sum requires every nonblank value to be a plain signed decimal with up to 14 integer and 6 fractional digits. Numeric IDs also get summed. Headers, file names and strings stay out of the model prompt. The displayed figures can be sensitive.

Inference has no general desktop or command privileges. Model output is text. These user-selected workflows run reviewed code. Escape requests an in-app stop on supported operations. Independently hosted servers may continue a request. The CPU runner exits after each turn. Larger models can take longer or fail to load. No general Windows app automation or fact checking is implied.

## Review assignments and results

Chat can suggest several linked tasks. Read each proposed destination before continuing. Literal task outlines remain available when there is no planner response. An outline has no model or execution claim. Accept a completed result explicitly before handing it to a dependent task. Partial results and stopped runs cannot satisfy that dependency.

In Work, follow an active assignment to see its state and inspect its output after delivery. Briefs, checklists and email drafts are separate tasks. A revision keeps the previous files and starts a fresh signed run. Review names, numbers and content before using a draft.

For a single text replacement, select an original, enter the current and replacement text, and use **Compare** to inspect the difference. Save two local text copies or authorize an optional [VS Code comparison](VS_CODE.md). Read back saved changes as a separate Reviewed.txt. The original stays untouched. Opening a real editor can take focus.

## Build a small web app

Ask Chat to build a small web app or open **Build & test**. Describe the controls, give an input and say exactly what should appear. For example, try “Build a temperature converter web app. Enter a Celsius number, press Convert and show Fahrenheit as a number without units. Test 20 degrees.” The model can make mistakes. For this example, check that the expected result really is 68 before running anything.

Choose a trusted local GGUF for **Draft with model** or enter the files yourself. The planner proposes HTML and browser checks. Two assignments write the interface and behavior from that outline. They can share up to two model slots. The editor holds plain text. It never loads project HTML or JavaScript into the app. The inspector and website ship separately.

1. Review the HTML, CSS and script. Checks use element IDs without a leading #. Set an input, check its value, click a button and compare visible text. Include at least one exact text or value assertion. Add another example to test a different input.
2. Choose **Review tests**, check the source and expectations, and compare the plan digest to the Windows confirmation. Each review expires in 15 minutes and covers one attempt. Desktop and mobile run copies in separate offline [Chrome seats](BROWSER_SEATS.md). The guest needs the pinned browser package. No dependency installation, outside page or host launch is part of this test.
3. Inspect the screenshots and checks. On a failure, change the files or propose a script repair. The goal and tests stay locked for a revision. The local model gets the previous source markup, JavaScript, goal, checks, error categories and failed step numbers. Screenshots, page output and console messages stay out of the repair prompt. Review the repair before running it again. Use **Edit as new** for different requirements.
4. After both views pass, **Save project** writes three files to a new folder on an NTFS volume supporting named streams. It marks each file as untrusted. Opening that code elsewhere can give it access the isolated guest lacked. Treat it as untrusted even after a pass. SwarmOS never starts the exported code.

Source and test artifacts include plain text and can include screenshots. Exclude secrets. Copy verification pins into separate trusted storage, including failed tests needed to check a revision. Results certify the recorded observations only. See [the guest protocol](guest/project_lab/README.md) and [offline verifier](../eval/desktop_examples/check_lab.py).

## Arrange approved Windows apps

In **Use this PC**, review two to four supported, visible windows and their proposed positions. **Arrange** requests one move operation and leaves the physical pointer alone. Use **Restore** while the same windows and display layout remain available. Changes to their owners, placement or foreground state can interrupt the move. Inspect the actual desktop on any refusal. Read [the Windows layout limits](windows/WINDOW_LAYOUT.md) before using it on important work.

## What a receipt proves

On Windows the app tries a fresh nonpersistent signing key through the Microsoft Platform Crypto Provider for TPM 2.0. It checks the key before selecting ES256-TPM-PCP for the session. A PC without a usable provider uses a local DPAPI-protected Ed25519-SW identity. A failed signing operation cannot switch the algorithm partway through a chain. Restarting can rotate the platform key. Retain the complete anchor, including its public key, challenge, record count and final hash, separately from the output files.

Offline verifiers in [eval/desktop_examples](../eval/desktop_examples) require an independently selected signing profile. The default is Ed25519-SW. Pass `--algorithm ES256-TPM-PCP` to check a platform run. A valid signature establishes integrity under the pinned key. It does not prove which machine held the key, whether a person approved an action, or whether a model's answer was accurate. Explicit hardware attestation is separate.

## Use this PC

This optional tab is separate from the WSL Computers view. Review the proposed text under each role. **Approve once** opens temporary Windows notes, one per specialist or one for a direct answer. Each note uses its own visible RichTextBox, inserts text with the control API, activates its Save button programmatically and verifies a new UTF-8 file in a private run directory. One native Windows surface hosts independent editors. It pauses if the controls are covered and stops after seven seconds of obstruction. The window closes after readback and the app expands each contribution for inspection. The colored overlays are click-through and track the real control targets. The physical Windows pointer stays under your control.

**Microsoft Calculator** accepts two integers from 0 through 999999 with addition, subtraction or multiplication. Use an empty Standard Calculator at zero. It can open Calculator, which may change the foreground application. The companion checks Windows UI Automation buttons and the displayed values. It does not clear or close an existing calculation. A completed calculation can remain in app history. The Windows 11 English Calculator was tested. Other builds, language settings or calculator modes may refuse control. Do not interact with the target during a run.

Use **Esc** to request an emergency stop while the companion runs. The companion polls the current Windows input desktop. This is a software stop. Already dispatched actions and saved files are not reversed. Stopping can leave partial results. SwarmOS has no general access to arbitrary windows. The signed records document what the app observed. They are separate from the correctness of any model response.

## File tools

**Try four sample files** creates four small real files under your temporary directory. **Choose files** selects your own documents. Up to 32 ordinary local files, 8 MiB each. Prefer short names and user-controlled local folders. No network drives, cloud placeholders, duplicate names or links.

1. Inspect the proposed folders and per-file digests. The inventory workers hash content in parallel. A repeated file is kept under Duplicates. The first selected occurrence is the reference.
2. Optionally type “Keep only duplicate copies” into Local planner. The model can propose all currently checked files, unique content, extra copies, documents, data, slides or images. Choose **Use this selection** to revise the plan. A small model can misinterpret requests. Check the selection. The model receives your typed request and a fixed classification prompt. It receives no file data. Never type secrets.
3. **Approve & organize** creates a fresh managed folder. The app checks the source digests again, copies files, makes a second full snapshot and groups copies. It never reorganizes the selected source folder. Leave space for at least twice the selected bytes plus overhead. Inspect the saved folder and **Receipts**. The key is software Ed25519 sealed by Windows DPAPI. Independent trust requires a separately authenticated key and final digest. A valid signature does not make a model answer true.
4. **Computers → Run audit reports** launches two bounded X11 workers in the selected trusted WSL2 distribution. They write an inventory and a duplicate report in GNU nano. Each sees just categories, sizes and anonymous content group numbers. The windows are real screen captures. The last image stays visible after exit. Use **Open reports** to inspect the resulting text. They describe the selected inputs at review time.
5. **Restore snapshot** reverses the workspace moves and compares the original tree hash. Edits block restore. One-click restore requires the active session. Starting a new audit or closing the app ends this option. The workspace, immutable-by-convention snapshot, reports and receipts remain under Saved files. No automatic cleanup. After an interrupted import inspect any partial files and the snapshot before doing anything else. Escape in the app requests cooperative stop for supported running operations. It cannot undo an already completed operation.

## Models

**On this PC** runs a trusted GGUF through a bundled llama.cpp worker. CPU and supported Vulkan builds use a Windows Job Object that limits CPU use and closes the worker on exit. The CPU limit applies to SwarmOS workers, not to an independently started model server. Available memory and accelerator support guide the default selection between bundled Qwen2.5 0.5B and Qwen3.5 4B when both are present.

**Servers** connects to a running listener on 127.0.0.1. Choose its type and port. Enter only a token issued by that server, then use **Check models**. Review the Windows prompt before discovery and choose a model explicitly. Repeat for another endpoint. Each session stays separate. Rechecking a connection successfully replaces its old model choices. Disconnect, rescan the disk catalog or quit to clear server credentials. New chat keeps your connections.

| Server | Initial port | Requirements |
| --- | ---: | --- |
| Ollama | 11434 | Local models with a digest. The app checks metadata and the digest again before use. |
| Unsloth Studio | 8888 | Load a text model and use an inference-only key. Set `--disable-tools` on the Studio host. Server settings can override client requests. |
| LM Studio | 1234 | Start the developer server. Load one instance of the selected model. |
| llama.cpp | 8080 | Run llama-server with its model and properties endpoints available. |
| OpenAI-compatible | 1234 | Supply a local models endpoint and a chat completions endpoint. |

Listed sizes, context and load status come from the server. The connection does not attest to the server's identity, weights, downstream routing or price. A server may forward your data, load a model or charge for use. SwarmOS asks before sending. A request already delivered can finish after Stop. This connection supports text inference. It does not start a server or train a model.

**Online** is separate. Choose a supported cloud provider and enter its API key there. Saved cloud credentials use Windows user protection. Review the destination and permissions on each task. Signed execution receipts and reports stay with their local run data.

## Assign models by role

Open **Models → Roles** to choose a planner, worker and reviewer. Only models already in your catalog appear. **Apply roles** changes the primary model to the planner. **Use one model** returns all roles to that model. Changing the primary model also resets role choices. **Solo** uses the primary model by itself.

In a split conversation the planner chooses a team. Workers share the worker model, with at most two requests in flight. The reviewer summarizes this turn. SwarmOS can release one local model before it loads the next. Expand **Model requests** below the answer to see which roles ran. A server may queue requests, switch models or bill you. Review the exact text before a split role sends it to a server or provider. **Stop** cancels local handling. A server that already received the request can still process it.

In **Work** the planner proposes a list for review and the worker writes assigned documents. **Ask reviewer** opens a preview of up to 2,300 characters of one completed draft. Only a separate approval requests feedback. A review is a model opinion and does not certify facts. File checks and signed receipts are separate. **Training center** can export a local, reviewed [planner dataset](TRAINING.md) from eligible runs in this conversation. No automatic training or upload occurs.

## Open several Windows apps

Try “Open Paint and Notepad” and review the matched entries. The batch opens registered applications in order under one focus lease. A launch can take focus or restore existing documents. An accepted launch does not prove a specific window appeared. Select actual windows on your display to approve a separate parallel read. Reading or controlling a window is never authorized by the launch alone.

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
& ./desktop/windows/build.ps1 -OutputDirectory "$PWD/work/desktop-runtime"
cargo build --manifest-path desktop/Cargo.toml --locked --release
```

Build the Windows companion in the same PowerShell process as cargo so the environment contains its expected SHA-256. Copy SwarmActions.exe beside the other runtime files under runtime in the packaged application. The app refuses the companion if its hash differs or no hash was supplied when Rust was compiled.

The optional real_seats, editor_text_is_data and isolated_table tests expect SwarmOS-L2 and swarm. The separate ignored exchange test requires private fresh challenges and an authenticated fixture directory. Use an independent verifier for external evidence. Do not treat a test fixture, marker or peer message as authority to execute a command.
