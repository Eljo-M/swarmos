# SPDX-License-Identifier: MIT
$ErrorActionPreference='Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$dir = Join-Path $root 'work\handoff-tests'
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$test = Join-Path $dir 'HandoffTest.exe'
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
& $compiler /nologo /target:exe /platform:x64 /codepage:65001 /warnaserror+ "/out:$test" /r:Microsoft.VisualBasic.dll (Join-Path $PSScriptRoot 'Handoff.cs') (Join-Path $PSScriptRoot 'HandoffTest.cs')
if ($LASTEXITCODE -ne 0) {throw 'Failed to compile handoff tests'}
& $test $dir
if ($LASTEXITCODE -ne 0) {throw 'Handoff tests failed'}
