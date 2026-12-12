# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

[CmdletBinding()]
param([switch]$SelfTest)
$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'
$output = Join-Path $PSScriptRoot '..\..\work\windows'
New-Item -ItemType Directory -Force -Path $output | Out-Null
$program = Join-Path $output 'SwarmDesktop.exe'
$references = @('UIAutomationClient', 'UIAutomationTypes', 'UIAutomationProvider', 'WindowsBase') | ForEach-Object {
    '/r:' + (Join-Path $framework "WPF\$_.dll")
}
$sources = @('Program.cs','Target.cs','Overlay.cs','Panel.cs','SelfTest.cs') | ForEach-Object { Join-Path $PSScriptRoot $_ }
& $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 "/out:$program" /r:System.Runtime.Serialization.dll /r:System.Xml.Linq.dll /r:System.Windows.Forms.dll /r:System.Drawing.dll @references @sources
if ($LASTEXITCODE -ne 0) { throw 'Native companion compilation failed.' }
if ($SelfTest) {
    & $program --self-test
    if ($LASTEXITCODE -ne 0) { throw 'Native companion self-test failed.' }
}
Write-Output (Resolve-Path -LiteralPath $program).Path
