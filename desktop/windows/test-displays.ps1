# SPDX-License-Identifier: MIT
<#
.SYNOPSIS
Read display inventory and exercise the companion's placement math without showing a window.
.DESCRIPTION
Use a locally built, trusted SwarmActions.exe. The only process mode invoked is
displays. The arithmetic checks call the same layout functions in the compiled
assembly. For a separate visible test, run test-visibility.ps1 with -DisplayId.
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidateNotNullOrEmpty()][string]$RuntimeDirectory = (Join-Path $PSScriptRoot '..\..\work\desktop-runtime')
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT') { throw 'Windows required.' }
$exe = (Resolve-Path -LiteralPath (Join-Path $RuntimeDirectory 'SwarmActions.exe')).ProviderPath
if (-not [IO.File]::Exists($exe) -or $exe.StartsWith('\\')) { throw 'Select a local companion.' }
$proc = [Diagnostics.Process]::new()
$proc.StartInfo.FileName = $exe
$proc.StartInfo.Arguments = 'displays'
$proc.StartInfo.UseShellExecute = $false
$proc.StartInfo.CreateNoWindow = $true
$proc.StartInfo.RedirectStandardInput = $true
$proc.StartInfo.RedirectStandardOutput = $true
$proc.StartInfo.RedirectStandardError = $true
$null = $proc.Start()
try {
    $proc.StandardInput.Close()
    $standard = $proc.StandardOutput.ReadToEndAsync()
    $errors = $proc.StandardError.ReadToEndAsync()
    if (-not $proc.WaitForExit(5000)) { throw 'Display inventory timed out.' }
    if ($proc.ExitCode -ne 0 -or $errors.Result.Length) { throw "Inventory failed with exit code $($proc.ExitCode)." }
    $raw = $standard.Result.Trim()
} finally {
    if (-not $proc.HasExited) { $proc.Kill() }
    $proc.Dispose()
}
if ($raw.Length -gt 8192 -or $raw -cnotmatch '\A\[[ -~]*\]\z') { throw 'Invalid inventory envelope.' }
$displays = @($raw | ConvertFrom-Json)
if ($displays.Count -lt 1 -or $displays.Count -gt 32 -or @($displays | Where-Object primary).Count -ne 1) {
    throw 'Expected one primary display in the inventory.'
}
$ids = @{}
foreach ($display in $displays) {
    if ($display.id -cnotmatch '\A\\\\\.\\DISPLAY[0-9]{1,10}\z' -or $ids.ContainsKey($display.id)) { throw 'Invalid monitor ID.' }
    $ids[$display.id] = $true
    if ($display.primary -isnot [bool]) { throw 'Invalid primary flag.' }
    foreach ($name in @('x','y','width','height','dpi')) {
        if ($display.$name -isnot [int] -and $display.$name -isnot [long]) { throw "Expected integer field $name." }
    }
    if ([Math]::Abs($display.x) -gt 1000000 -or [Math]::Abs($display.y) -gt 1000000 -or
        $display.width -lt 1 -or $display.width -gt 65535 -or $display.height -lt 1 -or $display.height -gt 65535 -or
        $display.dpi -lt 72 -or $display.dpi -gt 480) { throw 'Invalid monitor geometry.' }
}
Add-Type -AssemblyName System.Drawing
$assembly = [Reflection.Assembly]::Load([IO.File]::ReadAllBytes($exe))
$layout = $assembly.GetType('MonitorLayout', $true)
$tileType = $assembly.GetType('TileLayout', $true)
$metricType = $assembly.GetType('Metrics', $true)
$approval = $assembly.GetType('DisplayTarget', $true)
$record = $displays[0] | ConvertTo-Json -Compress
$approval::VerifyApproval($record,$record,$false,1)
$approval::VerifyApproval($record,$record,$true,2)
$badPins = 0
foreach ($field in @('id','x','y','width','height','primary','dpi','multiple','spacing')) {
    $changed = $record | ConvertFrom-Json
    $displayCount = 1
    switch ($field) {
        'id' { $changed.id = $changed.id.ToLowerInvariant() }
        'primary' { $changed.primary = -not $changed.primary }
        'multiple' { $displayCount = 2 }
        'spacing' {}
        default { $changed.$field++ }
    }
    $stale = $changed | ConvertTo-Json -Compress
    if ($field -eq 'spacing') { $stale += ' ' }
    try {
        $approval::VerifyApproval($stale,$record,$false,$displayCount)
        throw "Stale $field approval accepted."
    } catch {
        if ($_.Exception.GetBaseException().GetType().Name -ne 'DisplayUnavailable') { throw }
        $badPins++
    }
}
$areas = @(
    [Drawing.Rectangle]::new(-1920, 0, 1920, 1040)
    [Drawing.Rectangle]::new(0, -1200, 1920, 1160)
    [Drawing.Rectangle]::new(-1060, -234, 1000, 1840)
    [Drawing.Rectangle]::new(2560, 80, 3840, 2100)
    [Drawing.Rectangle]::new(0, 0, 1280, 680)
)
$marker = [Drawing.Size]::new(230,128)
$cases = 0
$points = 0
$swaps = 0
$workspaceSizes = 0
foreach ($area in $areas) {
    foreach ($dpi in @(96,120,144,192,288)) {
        foreach ($count in 1..4) {
            $budget = $layout::LaneSize($area,$count,$dpi)
            $previous = 0
            foreach ($rowCount in @(0,1,4,12)) {
                $fitted = $layout::FitContent($budget,$dpi,$rowCount,2)
                $metrics = [Activator]::CreateInstance($metricType,@($fitted,$dpi))
                if ($fitted.Width -gt $budget.Width -or $fitted.Height -gt $budget.Height -or
                    $fitted.Height -lt $previous) { throw 'Invalid adaptive sizing.' }
                $previous = $fitted.Height
                $surface = $fitted.Height-10-$metrics.Px(5)-$metrics.Px(12)-$metrics.Px(43)-$metrics.Px(44)
                $status = $fitted.Width-10-2*$metrics.Px(15)-$metrics.Px(98)
                if ($surface -lt ($metrics.Px(26)+$metrics.Px(24)) -or $status -lt $metrics.Px(160)) {
                    throw 'The configured tile cannot expose a table row and file status.'
                }
                $workspaceSizes++
            }
            $tile = $layout::FitContent($budget,$dpi,4,2)
            $cols = if ($count -gt 1) { 2 } else { 1 }
            $rows = if ($count -gt 2) { 2 } else { 1 }
            $client = [Drawing.Size]::new(($tile.Width*$cols+16),($tile.Height*$rows+80))
            $form = $layout::Center($area,$client)
            if (-not $area.Contains($form) -or [Math]::Abs(($form.Left-$area.Left)-($area.Right-$form.Right)) -gt 1 -or
                [Math]::Abs(($form.Top-$area.Top)-($area.Bottom-$form.Bottom)) -gt 1) { throw 'Incorrect centering.' }
            $tiles = [Activator]::CreateInstance($tileType,@($count,$tile))
            $inside = [Drawing.Rectangle]::new([Drawing.Point]::Empty,$client)
            for ($i=0; $i -lt $count; $i++) {
                $from = $tiles.Bounds($i)
                if (-not $inside.Contains($from) -or $from.Top -lt 64) { throw 'Panel outside content area.' }
                $gap = [Drawing.Point]::new($from.Right,$from.Top)
                if ($tiles.DropTarget($i,$gap) -ne -1 -or $tiles.DropTarget($i,$from.Location) -ne -1 -or
                    $tiles.Swap($i,$i) -or $tiles.Swap(-1,$i) -or $tiles.Swap($i,$count)) {
                    throw 'An invalid drag modified the layout.'
                }
                for ($j=0; $j -lt $count; $j++) {
                    if ($j -eq $i) { continue }
                    $to = $tiles.Bounds($j)
                    if ($from.IntersectsWith($to) -or $tiles.DropTarget($i,$to.Location) -ne $j) { throw 'Invalid drop target.' }
                    if (-not $tiles.Swap($i,$j) -or $tiles.Bounds($i) -ne $to -or $tiles.Bounds($j) -ne $from -or
                        $tiles.DropTarget($i,$from.Location) -ne $j) { throw 'Incorrect reassignment.' }
                    if (-not $tiles.Swap($j,$i) -or $tiles.Bounds($i) -ne $from -or $tiles.Bounds($j) -ne $to) {
                        throw 'Failed to restore the original layout.'
                    }
                    $swaps++
                }
            }
            $cases++
        }
    }
    foreach ($x in @($area.Left,($area.Left+32),($area.Right-1))) {
        foreach ($y in @($area.Top,($area.Top+32),($area.Bottom-1))) {
            $tip = [Drawing.Point]::new($x,$y)
            $overlay = [Drawing.Rectangle]::new($layout::Overlay($area,$tip,$marker),$marker)
            if (-not $area.Contains($overlay) -or -not $overlay.Contains($tip)) { throw 'Marker outside work area.' }
            $points++
        }
    }
}
foreach ($negativeCase in @(
    { $layout::LaneSize($areas[0],5,96) }
    { $layout::LaneSize([Drawing.Rectangle]::new(0,0,320,200),4,144) }
    { $layout::Center($areas[0],[Drawing.Size]::new(4000,4000)) }
    { $layout::Overlay($areas[0],[Drawing.Point]::new(0,0),$marker) }
)) {
    $rejected = $false
    try { $null = & $negativeCase } catch {
        if ($_.Exception.GetBaseException().GetType().Name -ne 'DisplayUnavailable') { throw }
        $rejected = $true
    }
    if (-not $rejected) { throw 'Invalid layout accepted.' }
}
[PSCustomObject]@{
    displays = $displays
    simulatedLayouts = $cases
    simulatedTargets = $points
    simulatedSwapRoundTrips = $swaps
    adaptiveWorkspaceSizes = $workspaceSizes
    rejectedDisplayApprovals = $badPins
    rejectedLayouts = 4
    companionSha256 = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
} | ConvertTo-Json -Depth 4
