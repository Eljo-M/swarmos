# SPDX-License-Identifier: MIT
# Isolated UIA regression, entirely hidden. This test uses its own provider
# and client. It grants no production privileges and exercises no user app.
param([string]$OutputDirectory = [IO.Path]::GetTempPath())
$ErrorActionPreference = 'Stop'
$base = Get-Item -LiteralPath $OutputDirectory
if (-not $base.PSIsContainer -or $base.PSProvider.Name -ne 'FileSystem' -or
    $base.FullName -notmatch '^[a-zA-Z]:\\' -or ($base.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
    throw 'Use a local directory for the selection test.'
}
$dir = New-Item -ItemType Directory -Path (Join-Path $base.FullName ('selection-' + [guid]::NewGuid().ToString('N')))
$exe = Join-Path $dir.FullName 'Selection.exe'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$refs = @('UIAutomationClient','UIAutomationTypes','UIAutomationProvider','WindowsBase') | ForEach-Object {
    '/r:' + (Join-Path $framework "WPF\$_.dll")
}
& (Join-Path $framework csc.exe) /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 "/out:$exe" /r:System.Drawing.dll /r:System.Windows.Forms.dll @refs (Join-Path $PSScriptRoot 'tests\SelectionProvider.cs')
if ($LASTEXITCODE -ne 0) { throw 'Selection fixture build failed.' }
& $exe
if ($LASTEXITCODE -ne 0) { throw 'Hidden synthetic UIA selection check failed.' }
