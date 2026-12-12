# Windows workspace

The Windows launcher builds a local workspace using the same mark, blue palette and particle field as the project site. The field is a decorative illustration with a pause button. The activity log records actual events. Ctrl+K opens the command menu.

## File run

1. Choose files from one writable local folder. Use up to 64 files of at most 1 MiB each, with short paths. Text and Markdown notes are copied byte for byte. An optional UTF-8 CSV must have exactly Task,Hours columns. Use up to 10,000 nonempty tasks and nonnegative decimal hours with up to four fractional places. The example totals 6.5 hours.
2. The organizer inventories notes while the analyst checks the CSV. The writer prepares a report with the total, counts and input SHA-256 digests. No note content or filenames are sent to a model. **Ask the swarm** in a review pre-fills a checklist request with aggregate counts. Review that prompt before starting model inference.
3. Optionally choose **Results → Include in handoff preview** for one completed draft. Treat it as unverified text. Read it before sharing the report, especially if you edited the prompt. You can remove it or replace it with a different draft.
4. Inspect **Preview Summary.txt** and the destination. **Review & save** opens an independent native confirmation. Cancel leaves the preview intact. Approval expires after ten minutes. The app rechecks each input before creating a unique Handoff folder under the input folder. It creates only new files and never overwrites an existing target. An external change can invalidate the review.
5. Open the verified output in Explorer or Notepad. Opening the report is a separate user action. Only the [opt-in editor bridge](../windows/README.md) can perform a reviewed append. The activity log is held in memory. Files already saved remain on the disk.

Use only trusted, user-controlled local directories. Network paths, links and cloud placeholders are unsupported. File verification is a point-in-time integrity check. This application does not protect against a malicious process with the same user permissions. Pause is cooperative between file operations. Escape or Stop interrupts a pending file run. An in-progress operation may finish. Inspect a partial output before deciding whether to keep it. No automatic cleanup or retry occurs.

## Models and evidence

**Compact** restarts the optional bundled CPU server with one 8,192-token slot and three threads. **Balanced** uses two slots sharing 16,384 tokens and four threads. A server connected through Studio controls its own accelerator settings. The application does not change GPU power limits. Only connect trusted loopback services.

The six-role task uses the existing daemon. Generated drafts cannot grant permissions or choose file paths. The verified replay is a separate recorded Linux demonstration.

## Isolated checks

Run from the source root in Windows PowerShell. Tests use disposable inputs under work and a separate scratch editor process.

```powershell
.\native\app\test.ps1
.\native\windows\build.ps1 -SelfTest
.\Start-SwarmOS.ps1 -SelfTest
```

The file tests cover parallel workers, digest readback, CSV validation, stale inputs, duplicate approval, existing destinations, pauses and cancellation. The WebView2 test checks the packaged workspace and local service integration. It does not authorize a change to user files.
