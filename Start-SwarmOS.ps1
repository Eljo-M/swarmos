# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

[CmdletBinding()]
param([switch]$NativeMode, [switch]$SelfTest)
$ErrorActionPreference = 'Stop'
if ($SelfTest -and $NativeMode) { throw 'The isolated self-test always runs without Native Mode.' }
$app = Join-Path $PSScriptRoot 'SwarmOS.exe'
if (-not (Test-Path -LiteralPath $app -PathType Leaf)) {
    $app = & (Join-Path $PSScriptRoot 'native\app\build.ps1')
    $directory = Split-Path -Parent $app
    $go = Get-Command 'go.exe' -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    $compiler = if ($go) { $go.Source } else { Join-Path $PSScriptRoot 'work\go\bin\go.exe' }
    if (-not (Test-Path -LiteralPath $compiler -PathType Leaf)) { throw 'Go 1.22 or newer is required for the source build.' }
    & $compiler -C (Join-Path $PSScriptRoot 'controlplane') build -trimpath -buildvcs=false -tags=nocgo -o (Join-Path $directory 'swarmd.exe') ./cmd/swarmd
    if ($LASTEXITCODE -ne 0) { throw 'swarmd build failed.' }
    $bridge = & (Join-Path $PSScriptRoot 'native\windows\build.ps1')
    Copy-Item -LiteralPath $bridge -Destination $directory -Force
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'web\index.html') -Destination $directory -Force
}
if ($SelfTest) {
    $test = Start-Process -FilePath $app -ArgumentList '--self-test' -WindowStyle Hidden -Wait -PassThru
    if ($test.ExitCode -ne 0) { throw "SwarmOS smoke test failed with exit code $($test.ExitCode)." }
    Write-Output 'SwarmOS desktop self-test passed.'
} elseif ($NativeMode) {
    & $app --native
} else {
    & $app
}
