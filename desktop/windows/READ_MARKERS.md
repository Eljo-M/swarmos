# Windows read markers

**Compare open windows** can inspect two to four visible windows on one display. One reader runs per selected process. The optional pointers show where a reader rechecked a control. They carry no click, typing, foreground or task-completion authority.

## What was measured

1. Each reader records the start and end of its UI Automation scan. It retains up to 64 supported controls in provider order. The comparison bars use these scan intervals. Drawing and process startup do not count toward overlap.
2. When the operator requests markers, the reader intersects the window with the approved work area. It starts with the observed control nearest the center. For each following choice it maximizes the minimum squared distance from the selected centers, measuring each axis as a fraction of the visible width or height. A new control type gets a bonus of 0.0625, equivalent to one quarter of an axis squared. Ties retain provider order. Coincident tips share one stop.
3. Each reader checks a chosen control's identity before and after presentation. A separate rendering thread verifies the foreground, window, process and hit at the next rounded pixel before moving the pointer. Losing visibility ends the marker pass. The renderer draws no click ring. The first observed position has no artificial lead-in. Further movement depends on measured distance, display width and control action. Identical layouts may produce identical paths.
4. A reader attempts at most six stops within its 2.7-second presentation budget. The returned marker references the original control by ID and gives elapsed milliseconds from the start of that reader's scan. Rust checks the ID, time bounds and uniqueness, then resolves coordinates and the original index. Missing markers mean no presentation was confirmed for those controls.

Only confirmed destinations are recorded. Interpolated frames are visual transitions. The overlay cannot prove a human saw a marker, that another window never raced the check or that any application state changed. A separate approved action and its result are required for a state-change claim.

## Headless regression

From the repository root, these checks compile the companion and run the policy and geometry harness without launching a UI fixture.

```powershell
$out = Join-Path $PWD 'work\reader-check'
& .\desktop\windows\build.ps1 -OutputDirectory $out
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$probe = Join-Path $out 'AccessTests.exe'
& $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 "/out:$probe" /r:System.Windows.Forms.dll /r:System.Drawing.dll desktop\windows\AccessTests.cs
if ($LASTEXITCODE -ne 0) { throw 'Reader test compilation failed' }
& $probe (Join-Path $out 'SwarmActions.exe')
if ($LASTEXITCODE -ne 0) { throw 'Reader checks failed' }
node desktop/tests/motion.mjs
```

The geometry harness covers toolbar clusters, negative coordinates, mirrored layouts, a uniform set of control types, coincident controls, clipped points, an occluded intermediate position and reduced motion. The separate interactive `--readers` lab requires two owned test windows and checks the actually rendered marker IDs against each window's measured order. Headless checks do not establish frame rate, focus preservation or live application compatibility.
