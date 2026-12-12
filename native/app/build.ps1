# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$out = Join-Path $root 'work\app'
New-Item -ItemType Directory -Force -Path $out | Out-Null
$compiler = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319\csc.exe'
$package = Join-Path $root 'work\webview.zip'
$version = '1.0.4370.26'
$sha = '1C0DACAC84B70109B3FD42F90C53A0BA942ABC3A87590D7A4E0CCD86E4A06CF4'
if (-not (Test-Path -LiteralPath $package -PathType Leaf)) {
    $uri = "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/$version/microsoft.web.webview2.$version.nupkg"
    Invoke-WebRequest -Uri $uri -OutFile $package -UseBasicParsing
}
if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash -ne $sha) {
    throw "WebView2 $version package hash mismatch. Check $package before rebuilding."
}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$files = @{
    'lib/net462/Microsoft.Web.WebView2.Core.dll' = 'Microsoft.Web.WebView2.Core.dll'
    'lib/net462/Microsoft.Web.WebView2.WinForms.dll' = 'Microsoft.Web.WebView2.WinForms.dll'
    'runtimes/win-x64/native/WebView2Loader.dll' = 'WebView2Loader.dll'
    'LICENSE.txt' = 'WebView2-LICENSE.txt'
    'NOTICE.txt' = 'WebView2-NOTICE.txt'
}
$zip = [System.IO.Compression.ZipFile]::OpenRead($package)
try {
    foreach ($entry in $files.GetEnumerator()) {
        [System.IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry($entry.Key), (Join-Path $out $entry.Value), $true)
    }
} finally { $zip.Dispose() }
$exe = Join-Path $out 'SwarmOS.exe'
$sources = @('Launcher.cs', 'LocalServices.cs','Handoff.cs','Workspace.cs') | ForEach-Object { Join-Path $PSScriptRoot $_ }
& $compiler /nologo /target:winexe /platform:x64 /codepage:65001 /optimize+ /warnaserror+ "/out:$exe" /r:System.Windows.Forms.dll /r:System.Drawing.dll /r:System.Web.Extensions.dll /r:Microsoft.VisualBasic.dll "/r:$out\Microsoft.Web.WebView2.Core.dll" "/r:$out\Microsoft.Web.WebView2.WinForms.dll" @sources
if ($LASTEXITCODE -ne 0) { throw 'SwarmOS application compilation failed.' }
$html = [IO.File]::ReadAllText((Join-Path $root 'web/index.html'))
$workspacePage = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'workspace.html'))
$logo = [IO.File]::ReadAllText((Join-Path $root 'site/mark.svg'))
if (!$html.Contains('</html>') -or !$workspacePage.Contains('<!--mark-->')) { throw 'Invalid desktop template.' }
[IO.File]::WriteAllText((Join-Path $out 'index.html'),$html.Replace('</html>', $workspacePage.Replace('<!--mark-->',$logo) + '</html>'))
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Example') -Destination $out -Recurse -Force
Write-Output $exe
