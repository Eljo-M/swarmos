# Microsoft Office on this PC

**Use this PC** can ask installed desktop Office 16 to create a new workbook and a new document. Background mode requests hidden applications. Live mode requests visible windows on the approved display. Each selected app runs on its own COM thread. The Windows session lease covers the entire batch, including hidden runs. Each run works in a fresh folder. This path never opens the user's input files with Office, reuses an open document, sets foreground focus, sends global keys or clicks, or sends mail.

## Identity and handoff

- Accept only machine-registered Excel and Word automation classes at explicit Office 16 locations. Reject overrides, redirected paths, other active instances and unverified executables. Check the Microsoft Corporation signer on the trusted Authenticode chain, version and original executable name. Recheck with the file held read-only across activation. [WinVerifyTrust uses cached data](https://learn.microsoft.com/en-us/windows/win32/api/wintrust/ns-wintrust-wintrust_data). Offline verification cannot prove current revocation status.
- Require a fresh single server process, matching binary, empty collection and no Protected View documents. Confirm the COM identity of the one new document throughout the operation. [COM instancing differs across applications](https://learn.microsoft.com/en-us/troubleshoot/microsoft-365-apps/office-suite-issues/getobject-createobject-behavior). General-purpose Office automation and attachment to existing instances remain outside this adapter.
- A background supervisor samples top-level window visibility for each owned process independently of the COM threads. The bridge also checks foreground ownership, modal state, and visibility at operation boundaries. It stops on observable takeover and avoids dismissing other people's dialogs or documents. It never forces focus back. A first-run prompt, Office add-in, or user action can still change visibility between checks. A busy provider can delay cancellation. Review the affected apps and partial output after an interruption. The helper's Windows Job does not guarantee cleanup of an independently activated COM server.
- Live mode draws only measured, rechecked cell or text targets. Up to 16 visible stops per application can be reported. A hidden or unconfirmed range has no visible marker. A readback acknowledges document state, not a physical click or user observation.

## Reconciliation handoff

Complete the reviewed offline reconciliation first. Office requires a separate approval. The backend rereads the signed output, checks the current run and verifies the same input again before dispatch. No client-supplied amount, path, row, Word text or queue task may be mixed into this source.

The native view contains up to 100 sorted, case-sensitive references and the signed brief. Unmatched sides stay blank. Duplicate keys have no assigned amount or delta. A variance is the signed statement amount minus the ledger amount. The complete offline report remains the record for duplicate details and larger inputs.

1. Parse both sides and the original delta as signed cents with exactly two decimal places. Reject invalid rows, incorrect differences, unsafe leading characters and formatting escapes. Recheck all five columns independently in the native companion.
2. Set [text formatting](https://learn.microsoft.com/en-us/office/vba/api/excel.range.numberformat) for IDs and statuses before assignment. The bridge uses [Value2](https://learn.microsoft.com/en-us/office/vba/api/excel.range.value2) with numeric values or empty cells for amounts. It assigns no formulas. Reject precision loss, unexpected hyperlinks and any [HasFormula](https://learn.microsoft.com/en-us/office/vba/api/excel.range.hasformula) result other than false.
3. Validate the saved package before reopening it read-only. Reject formulas, external relationships, embedded content, fields, macros and unsupported links. Explicitly disallow macro sheets because Excel's [AutomationSecurity](https://learn.microsoft.com/en-us/office/vba/api/excel.application.automationsecurity) alone cannot block all legacy macro types. Verify typed cells or document text again, then hash the actual output. Files are untrusted until verification completes.

## PowerPoint slide rendering

After a local research export, **Render slides with PowerPoint** requests separate approval to render the latest verified Briefing.pptx. Keep desktop PowerPoint closed. The original evidence package remains available independently. The bridge accepts only the current research run identifier. It checks the signed export and reconstructs the presentation from the reviewed in-memory evidence. Even a valid document from a different run is ineligible.

The companion checks the Office registration and signer, holds the source read-only and inspects its package before activation. Only the expected internal relationships, presentation parts and the generated Coverage chart workbook are in scope. The only permitted formula references are bounded ranges for the internal chart. PowerPoint [opens the file](https://learn.microsoft.com/en-us/office/vba/api/powerpoint.presentations.open2007) read-only with no visible document window, no repair and [macro execution disabled](https://learn.microsoft.com/en-us/office/vba/api/powerpoint.application.automationsecurity). Each [slide export](https://learn.microsoft.com/en-us/office/vba/api/powerpoint.slide.export) requests a separate 1600 × 900 PNG. The companion checks ownership and document identity throughout. It closes only its own hidden, unchanged session and checks process exit.

The desktop validates file order, image dimensions, decoding, nonuniform pixels and distinct hashes. It rechecks the complete input and output before signing a successful finish. Inspect the images to verify text fit and chart placement. Matching hashes do not establish rendering quality or research accuracy. The hidden operation has no cursor effects, active slide show or image capture from the user's display. PowerPoint itself can show first-run or licensing prompts and use its configured services. Stop does not dismiss dialogs or force-quit an uncertain instance. Check open applications and incomplete output before another attempt.

Allow time for PowerPoint to exit after the last image appears. The companion requests cancellation after 75 seconds and allows up to 3 seconds for an orderly stop. The desktop supervisor has an 81-second budget. A timeout leaves the run unverified, even if every slide image appears on disk.

### Independent offline PowerPoint check

Keep two trusted pin files separate from the folders being checked. Capture the values independently at run time. Copying the pins from untrusted evidence would allow a substituted signing key or worker. These inputs use the same algorithm across all stages.

| Argument | Required contents |
|---|---|
| `slides` | Complete `slides-<run>` folder with plan, ordered PNGs, file inventory, anchor and signed receipts |
| `slides-pin.json` | JSON object with `anchor` from the successful render response and `worker` set to the approved lowercase SHA-256 of `SwarmActions.exe` from that desktop build |
| `research` | Complete `research-<run>` output of the preceding export, including the exact presentation |
| `research-pin.json` | JSON object with `anchor` and `plan_hash` from the export response and `source_anchor` from the original research collection |

Use local stationary copies. From the repository root, with the Python receipt verifier dependencies available, this example checks an explicitly expected ES256 profile.

```powershell
python -B eval/desktop_examples/check_powerpoint.py slides slides-pin.json research research-pin.json --algorithm ES256-TPM-PCP
python -B eval/desktop_examples/test_check_powerpoint.py -v
```

For the software Ed25519 profile omit the algorithm option. Add `--source-proof <folder>` to check the redacted acquisition receipts too. A valid result binds the exported deck to the ordered render events and exact image files. The checker validates PNG checksums, dimensions and scanlines, including every sample of indexed images against the actual palette. It does not replay PowerPoint, prove the historical approval or attest to hardware. Direct companion diagnostics without a signed desktop export cannot pass this check.

## Headless regression

From the repository root with Windows PowerShell and .NET Framework, use a fresh scratch directory. The optional publisher check reads registration and certificates from both local installations. None of these commands starts Office.

```powershell
$dir = Join-Path $PWD ('work\office-' + [guid]::NewGuid().ToString('N'))
& .\desktop\windows\build.ps1 -OutputDirectory $dir
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo /target:exe /platform:x64 /codepage:65001 /r:System.Drawing.dll "/out:$dir\OfficeTests.exe" desktop\windows\OfficeTests.cs
if ($LASTEXITCODE) { throw 'Office test compilation failed' }
& "$dir\OfficeTests.exe" "$dir\SwarmActions.exe"
if ($LASTEXITCODE) { throw 'Office input checks failed' }
& $compiler /nologo /target:exe /platform:x64 /codepage:65001 /r:System.IO.Compression.dll "/out:$dir\OfficePackageTests.exe" desktop\windows\OfficePackageTests.cs
if ($LASTEXITCODE) { throw 'Office package test compilation failed' }
& "$dir\OfficePackageTests.exe" "$dir\SwarmActions.exe"
if ($LASTEXITCODE) { throw 'Office package checks failed' }
# Optional on a machine with both supported apps installed
& "$dir\OfficeTests.exe" "$dir\SwarmActions.exe" --publishers
if ($LASTEXITCODE) { throw 'Office publisher checks failed' }
```

The separate `--reconcile` integration case opens real desktop Excel and Word against synthetic data and checks saved file hashes and process exit. Run that case only with deliberate operator approval and both apps closed. Adding `--live` leaves the reviewed files open. Never use either flag for routine headless tests.
