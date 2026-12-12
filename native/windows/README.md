# Windows Native App Bridge

Native Mode is off by default. An operator can grant a local swarm one append at a time to a selected Windows editor. The companion has no network listener. Run it only through a trusted local host, in your own non-elevated interactive Windows session.

## Build and check

Use 64-bit Windows with .NET Framework 4.8, Windows PowerShell and Go 1.22 or newer. Run these commands in the repository root.

```powershell
powershell.exe -NoProfile -File .\native\windows\build.ps1 -SelfTest
go -C controlplane build -tags=nocgo -o ../work/windows/swarmd.exe ./cmd/swarmd
.\work\windows\swarmd.exe -desktop -web web/index.html -native-bridge .\work\windows\SwarmDesktop.exe
```

The script invokes the installed Framework compiler and places artifacts under `work/windows`. The isolated check creates a disposable editor in a separate process, keeps its window hidden and verifies an append through Windows UI Automation. It also checks stale document rejection, cancellation, proposal validation and drawing two distinct cursor labels off screen. It never targets a user application. The Windows host uses the portable Go build. The Linux execution jail is separate.

## Grant an append

1. Open the local desktop at the loopback URL printed by the host. Keep its private code local. Select a model and run a job.
2. In the Windows panel, choose **Open scratch** for an unsaved, temporary editor. You can also use a disposable Windows Notepad document on versions with a writable server-side UI Automation `ValuePattern`. A control offering only text retrieval is ineligible.
3. Choose **Pick in 3s** and hover over the editor until the countdown ends. You can also hover and hold **F8**. Verify the target and its position in the panel, then click **Arm**. Keep the document, tab and window position unchanged. Use only nonsensitive content.
4. Submit a proposed append from the desktop. Read the text in the Windows panel. Click **Append once** or **Deny**. A proposal expires after 45 seconds. **Show agent cursors** toggles a transparent, click-through desktop overlay. Up to six named markers persist for the selected target and pulse when proposals arrive or complete.
5. Choose **Disarm** to release the target and clear outstanding approvals. Press **Escape** or click **STOP** to end the companion session and discard scratch contents. Restart the host to enable it again. Omit `-native-bridge` for virtual desktop operation only.

## Boundaries

The Go host serializes proposals through a FIFO queue. It supplies one bounded UTF-8 JSON object per line over private standard streams. Input fields are `id`, `agent`, `color` and `text`. Replies contain `id`, `status` and a fixed `detail`. An empty ID identifies a session event. No proposed text, target contents, window titles or coordinates appear in replies.

The companion checks the process, session, owner, control identity, window handle, position, password flag, visibility and editability. Only the pinned scratch process and compatible non-elevated system Notepad editors qualify. Scratch uses its own append-only UI Automation provider. The bridge has no command execution, keyboard injection, physical pointer movement, clipboard access, global hooks or file logging. It polls only F8 and Escape on the current input desktop. Windows may also deliver those keys to the foreground application.

Each proposal is a single printable line of at most 256 UTF-16 units. The complete value must fit in 8,192 units. The companion reads the initial document locally at arm time, rechecks it before calling `ValuePattern.SetValue` and verifies the result without retrying. Windows does not offer an atomic compare-and-append for Notepad. Concurrent user edits can race the write, and an already dispatched operation can complete after a stop. On a failed confirmation, inspect the document before rearming. The native overlay represents proposals and approvals, never physical clicks.
