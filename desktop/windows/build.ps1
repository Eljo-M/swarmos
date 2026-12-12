# SPDX-License-Identifier: MIT
param([Parameter(Mandatory=$true)][string]$OutputDirectory)
$ErrorActionPreference = 'Stop'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$references = @('UIAutomationClient', 'UIAutomationTypes', 'WindowsBase') | ForEach-Object {
    '/r:' + (Join-Path $framework "WPF\$_.dll")
}
New-Item -ItemType Directory -Force -Path $OutputDirectory | Out-Null
$bin = Join-Path $OutputDirectory 'SwarmActions.exe'
& (Join-Path $framework 'csc.exe') /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 "/out:$bin" /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.IO.Compression.dll /r:Microsoft.CSharp.dll @references (Join-Path $PSScriptRoot 'Actions.cs') (Join-Path $PSScriptRoot 'Studio.cs') (Join-Path $PSScriptRoot 'Work.cs') (Join-Path $PSScriptRoot 'Office.cs') (Join-Path $PSScriptRoot 'PowerPoint.cs') (Join-Path $PSScriptRoot 'Notepad.cs') (Join-Path $PSScriptRoot 'Access.cs') (Join-Path $PSScriptRoot 'Layout.cs') (Join-Path $PSScriptRoot 'Grid.cs')
if ($LASTEXITCODE -ne 0) { throw 'Windows control build failed.' }
$env:SWARM_HOST_SHA256=(Get-FileHash -LiteralPath $bin).Hash.ToLowerInvariant()
Write-Output $env:SWARM_HOST_SHA256
