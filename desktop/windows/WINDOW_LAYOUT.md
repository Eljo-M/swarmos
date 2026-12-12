# Arrange and restore app windows

Choose **Use this PC**, select a display, list windows, and select two to four distinct applications. **Arrange windows** reads their current positions and proposes an exact layout before any change. Window arrangement works even when the selected application offers no supported UI Automation actions. Review both the preview and the separate native confirmation. Neither a chat instruction nor an earlier window inspection authorizes a move.

## Eligibility

- The app must be running as the same user in the same interactive session. Use ordinary, enabled, unmaximized, resizable top-level windows. The complete native rectangle must fit in the selected work area. [GetWindowRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getwindowrect) includes invisible frame borders, so an apparently aligned window may need a small inset.
- Every target needs a distinct process and the existing app identity and title checks. Hosted runtimes, unsigned programs, elevated apps, system dialogs, sensitive titles, topmost windows, layered windows, and unresolved identities are refused. Some Store apps use the existing package identity check. A valid signature does not guarantee an app will accept resizing.
- Release the mouse, close menus and finish any drag before approving. The layout leaves room at the work area boundaries. Two landscape windows form columns, portrait windows form rows, three use a full-height left column, and four use a grid. A target area must fit at least 320 × 200 scaled pixels. An app can impose a larger minimum size.

## Verification and restoration

The preview binds a fresh listing, monitor inventory, companion digest, process identities, window handles, start times, title commitments and exact rectangles. Neither the app interface nor a model supplies coordinates. A new preview replaces the pending one. It expires within 90 seconds and also respects the original listing or restore deadline.

A session-local lease covers native confirmation, preflight, placement and verification. The companion checks the selected display and each exact window identity, repeats eligibility checks, and re-derives the approved geometry before committing one [deferred window batch](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-deferwindowpos). The flags preserve Z-order and request no activation. No pointer movement or keystroke is synthesized. The approval prompt itself is foreground UI.

Windows [notifies each application](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enddeferwindowpos). An app can change its own geometry, activate itself, persist sizes or decline a move. The batch has no transactional rollback. Windows already covering the targets can remain in front. The helper watches the foreground, checks every resulting rectangle twice and exits. A second read-only companion independently confirms the inverse without applying it. A verified result means matching readbacks at those times. It cannot establish continuous visibility or rule out intervening desktop changes.

Each attempt records a plan, receipt chain and anchor locally. The plan includes screen coordinates and hashed window identities. Captions, text, executable paths, raw handles and restore tokens stay out of the stored plan. No screenshot or document read is requested. A failed readback after dispatch is uncertain. Inspect the windows before deciding how to proceed. Stop can interrupt verification after movement. No automatic retry or compensation is attempted.

Only a verified arrangement offers **Restore**. The short-lived token stays in memory for up to ten minutes. Restoration needs another preview and native approval. The exact windows, titles, arranged rectangles and display inventory must still match. Restore can recreate a prior overlap. A new arrangement, a restore dispatch, cancellation, a new conversation or process exit can invalidate the token. This is a one-step reversal of window geometry only.

## Reproduce the tests

From the repository root, the default suite checks policy and geometry without opening windows.

```powershell
$out = Join-Path $PWD 'work\layout-test'
& .\desktop\windows\build.ps1 -OutputDirectory $out
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$fixture = Join-Path $out 'LayoutTests.exe'
$hostFile = Join-Path $out 'SwarmActions.exe'
& $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 "/out:$fixture" /r:System.Windows.Forms.dll /r:System.Drawing.dll (Resolve-Path desktop/windows/LayoutTests.cs).Path
if ($LASTEXITCODE) { throw 'Layout test compilation failed' }
& $fixture $hostFile
if ($LASTEXITCODE) { throw 'Layout tests failed' }
cargo test --manifest-path desktop/Cargo.toml --offline windows::access::layout::
```

For a separate opt-in placement test on an idle Windows desktop, append `--owned 2`, `--owned 3` or `--owned 4` to the fixture invocation. The fixture creates only copies of itself with temporary, nonactivating windows at the bottom of the stack. It validates each new PID, executable path, process start, nonce caption and handle. It requires production trust to refuse the unsigned fixtures. The test then calls the native placement routine directly for these owned windows, checks the rectangles and inverse, and closes its own children through their private pipes. It samples the foreground handle and last input time without recording keystrokes or mouse coordinates. The fixture does not authorize unsigned apps in production, exercise real signed applications, or test the operator's approval dialog.
