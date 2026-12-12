# SPDX-License-Identifier: MIT
$ErrorActionPreference='Stop'
if((Split-Path $PSScriptRoot -Leaf) -notmatch '^wr[a-f0-9]{12}$'){throw 'Use the disposable lab runner.'}
Set-Location $PSScriptRoot
if(Test-Path owned.lease){throw 'Close the previous test first.'}
New-Item -ItemType Directory -Force -Path test | Out-Null
$compiler=Join-Path $env:WINDIR Microsoft.NET/Framework64/v4.0.30319/csc.exe
& $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 /out:Owned.exe /r:System.Windows.Forms.dll /r:System.Drawing.dll Owned.cs
if($LASTEXITCODE){throw 'Fixture build failed'}
$fixture=(Get-FileHash Owned.exe).Hash.ToLowerInvariant()
$release=(Get-FileHash runtime/SwarmActions.exe).Hash.ToLowerInvariant()
'static class FixtureHashes { public const string Root=@"'+$PSScriptRoot.Replace('"','""')+'",Owned="'+$fixture+'",Release="'+$release+'"; }' |Set-Content FixtureHashes.cs
& $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 /out:test\SwarmActions.exe PinnedReader.cs FixtureHashes.cs
if($LASTEXITCODE){throw 'Reader build failed'}
[pscustomobject]@{fixture=$fixture;release=$release;testOnly=(Get-FileHash test/SwarmActions.exe).Hash.ToLowerInvariant()}|ConvertTo-Json|Tee-Object -FilePath pins.json
