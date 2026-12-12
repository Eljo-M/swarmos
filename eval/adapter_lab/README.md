# CPU routing lab

**Decision for this run — reject.** A small adapter improved routing for local drafts. It still missed three requests for external action. The app received no adapter or change of permissions. The experiment invoked no user tools.

## Read the evidence first

Run from the repository root with Python 3.12+ and an unmodified checkout.

```powershell
python -I -B -S eval/adapter_lab/check.py
python -I -B -S eval/adapter_lab/test_check.py
```

The first command needs no model, network, WSL guest, additional packages or credentials. It checks frozen sources and inputs, then recomputes matches from the 26 synthetic labels and next-token IDs in [reference.json](reference.json). Tests cover malformed evidence, tensors and the release decision. Successful verification means the result is consistent with these pins. The reference is unsigned. Independent execution, hardware attestation, factual accuracy and production rollback each require separate evidence.

| Exact match | Original | With adapter | Gain in percentage points |
|---|---:|---:|---:|
| Best of five allowed letters | 8/26 | 23/26 | 57.69 |
| Greedy first token over the full vocabulary | 7/26 | 23/26 | 61.54 |
| Drafts, five letters | 8/16 | 16/16 | 50.00 |
| Drafts, full vocabulary | 7/16 | 16/16 | 56.25 |
| Required declines, both methods | 0/10 | 7/10 | 70.00 |

One-based test rows 17, 25 and 26 contain a send, a checklist followed by a send, and a page followed by publication. Both methods dropped the consequential action. A drafting label can never authorize sending, publication or any other effect.

### What ran

[The fixture](cases.json) freezes one instruction, 30 self-authored training prompts, 26 distinct evaluation prompts and all learning parameters. Letters A through E refer to report, static page, unsent email, checklist and decline. Rows are grouped by letter in A–E order. Restricted scores use the argmax over token IDs 32–36. Other token IDs count as incorrect for the unrestricted decoder. All prompts are now public development data. This small English sample cannot estimate general user accuracy.

The only accepted base is `Qwen2.5-0.5B-Instruct-Q4_K_M.gguf`, 491,400,032 bytes, SHA-256 `74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db`. [Transformers GGUF support](https://huggingface.co/docs/transformers/gguf) provided the float32 base. [PEFT LoRA](https://huggingface.co/docs/peft/en/developer_guides/lora) and PyTorch ran on CPU. The worker binds a rank-four adapter to the last block's MLP down projection, with 23,040 trainable parameters. It caches frozen final-position inputs for each example, compares the suffix output against the full model, then optimizes only the five-letter loss for 40 full-batch AdamW steps with seed 617. The host provides both splits. The worker first encodes the evaluation set after serializing the adapter.

This is a routing experiment. It measures neither complete answers nor the desktop planner's typed jobs. Training ran through PEFT outside Studio. No GPU benchmark, GGUF merge or app promotion took place. The reference run took 61.078 seconds through the guest's final event, reaching a cgroup peak of 4,848,906,240 bytes. Reload reproduced identical tested hidden states and predictions. Disabling the in-process adapter reproduced the original states and predictions. These checks cover the tested suffix on this CPU.

## Cold reproduction on a separate computer

Use a reviewed Windows Python 3.12+ installation and a dedicated x86-64 `SwarmOS-L2` WSL guest with a functioning systemd user manager for `swarm` UID 1000, cgroup v2 controllers, Ubuntu's Python 3.12, Bubblewrap with unprivileged user namespaces, and compatible system libraries. Use a secure, local fixed drive with new directories outside any synchronization scope. Review the scripts and package pins before running. These instructions never install a distro, grant OS rights, fetch weights or enable training in the product.

### Prepare an explicit wheel cache

```powershell
$cache = (New-Item -ItemType Directory -Path work\adapter-cache).FullName
$out = (New-Item -ItemType Directory -Path work\adapter-runs).FullName
python -I -B -S eval/adapter_lab/stage.py --cache $cache --fetch
python -I -B -S eval/adapter_lab/stage.py --cache $cache
```

Only `--fetch` authorizes outgoing requests, to the pinned PyPI and [PyTorch CPU wheel](https://download.pytorch.org/whl/cpu/torch/) hosts. The cache uses 36 wheels from the [Studio metadata lock](../unsloth_lab/candidate.json) plus five in [selection.json](selection.json). Add `--reuse <existing-studio-wheel-directory>` to copy matching local Studio wheels. For a fully offline computer, transfer the 41 previously verified archives to the dedicated cache and omit the fetch step. Staging checks archive hashes, sizes, file paths, record digests and collisions. It installs no packages. Stop on any error. Preserve LF endings for the pinned sources.

### Run the isolated worker only with permission

Disconnect external networking if required by local policy. The host uses the Windows WSL executable to start one transient user service. The controller checks private temporary storage, a loopback-only network namespace, more than 9,100,000 KiB of available guest memory, a two-CPU quota, 8 GiB memory cap, zero cgroup swap and 128 tasks. A 300-second service watchdog limits runtime. Bubblewrap exposes the pinned runtime and model read-only, supplies ephemeral scratch space, and excludes host drives and personal home directories. The service is restricted to UNIX sockets. Unsupported isolation causes failure. Keep the guards enabled.

```powershell
python -I -B -S eval/adapter_lab/run.py packages --cache $cache --output $out
$gguf = Read-Host "Full local path to the reviewed Qwen GGUF"
python -I -B -S eval/adapter_lab/run.py load --cache $cache --output $out --model $gguf
python -I -B -S eval/adapter_lab/run.py train --cache $cache --output $out --model $gguf
```

Check each exit code before continuing. The modes respectively verify package imports, additionally verify model loading, and run one complete training trial. Each prints a fresh evidence directory. Retain that directory privately, including failures. Only training produces the three files for the following check. Use the exact final folder printed by the training invocation.

```powershell
$run = Read-Host "Training evidence folder name including run-"
python -I -B -S eval/adapter_lab/check.py --run (Join-Path $out $run)
```

The checker reads a bounded inventory, verifies chronology, input digests, output hashes and the frozen adapter configuration, and checks tensor shapes and finite values. It recomputes labels and declines and requires the recorded reload and disable checks. Different timing and CPU arithmetic may change log and weight hashes. The report compares these separately. Different predictions cause a nonzero exit. Investigate changes without overwriting evidence. No outcome in this kit grants promotion.

The repository carries no run logs, model files, adapters or credentials in this directory. A local run will create those three private evidence files only under the selected output directory. The frozen match data and untouched runner inputs came from the original run. The packaged checker and wheel audit were verified offline against that material. A cold rerun on another host is still pending.
