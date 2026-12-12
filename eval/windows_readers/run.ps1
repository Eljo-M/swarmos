# SPDX-License-Identifier: MIT
# Test-only binaries go into a fresh workspace. Never use the release target directory.
[CmdletBinding()]
param(
 [Parameter(Mandatory=$true)][ValidateSet('BuildNative','Native','Desktop')][string]$Mode,
 [switch]$ApproveSyntheticDialogs
)
$ErrorActionPreference='Stop'
if($PSVersionTable.PSVersion.Major -lt 7 -or !$IsWindows){throw 'PowerShell 7 and Windows x64 required.'}
if($ApproveSyntheticDialogs -and $Mode -ne 'Desktop'){throw 'Only Desktop uses synthetic read confirmations.'}
$repo=Split-Path (Split-Path $PSScriptRoot)
$desktop=Join-Path $repo desktop
$work=Join-Path $repo work
if(!(Test-Path -LiteralPath $work)){New-Item -ItemType Directory -Path $work|Out-Null}
if((Get-Item -LiteralPath $work).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Use a local work folder.'}
$nonce=[Guid]::NewGuid().ToString('N').Substring(0,12)
$lab=Join-Path $work ('wr'+$nonce)
New-Item -ItemType Directory -Path $lab | Out-Null
function Get-FixtureDigest([string]$File){(Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()}
$old=@{}
foreach($key in 'CARGO_TARGET_DIR','SWARM_HOST_SHA256','TAURI_CONFIG','LAB_PYTHON'){$old[$key]=[Environment]::GetEnvironmentVariable($key)}
Push-Location $lab
try{
    foreach($file in 'Owned.cs','PinnedReader.cs','session.py','supervisor.cjs','FixtureDialogs.cs','build.ps1'){
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot "fixture/$file") -Destination $lab
    }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot verify.cjs) -Destination $lab
    & (Join-Path $desktop 'windows/build.ps1') -OutputDirectory "$lab/runtime"
    & "$lab/build.ps1"
    $pins=Get-Content pins.json -Raw|ConvertFrom-Json
    if((Get-FixtureDigest test/SwarmActions.exe) -ne $pins.testOnly -or
       (Get-FixtureDigest runtime/SwarmActions.exe) -ne $pins.release -or
       (Get-FixtureDigest Owned.exe) -ne $pins.fixture){throw 'Fixture binary mismatch.'}
    Write-Host "TEST ONLY lab under work/wr$nonce"
    if($Mode -eq 'BuildNative'){return}
    $env:LAB_PYTHON=(Get-Command python.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
    if($Mode -eq 'Native'){
        & $env:LAB_PYTHON -I -B session.py test
        if($LASTEXITCODE){throw 'Test-only native reader check failed.'}
        return
    }
    # All Cargo output, application data, embedded identity, test PIN and
    # executable locations are independent from the installed application.
    & node -e "require.resolve('playwright')"
    if($LASTEXITCODE){throw 'Playwright must be resolvable to the Node test driver.'}
    New-Item -ItemType Directory -Path appstage,subject,subject/runtime | Out-Null
    $id='dev.swarmos.lab'+$nonce
    $id | Set-Content -LiteralPath appstage/id -Encoding ascii
    $stage="$lab/appstage/desktop"
    New-Item -ItemType Directory -Path $stage | Out-Null
    foreach($file in 'src','ui','assets','guest','studio','capabilities','icons','Cargo.lock','Cargo.toml','build.rs','tauri.conf.json'){
        $from=Join-Path $desktop $file
        if(((Get-Item -LiteralPath $from).Attributes -band [IO.FileAttributes]::ReparsePoint) -or
            (Get-ChildItem -LiteralPath $from -Recurse -Attributes ReparsePoint)){throw 'Unexpected link in application sources.'}
        Copy-Item -LiteralPath $from -Destination $stage -Recurse
    }
    $env:CARGO_TARGET_DIR="$lab/target"
    $env:SWARM_HOST_SHA256=$pins.testOnly
    $env:TAURI_CONFIG=@{identifier=$id}|ConvertTo-Json -Compress
    & cargo build --locked --offline --release --manifest-path "$stage/Cargo.toml"
    if($LASTEXITCODE){throw 'Fixture desktop build failed.'}
    Copy-Item -LiteralPath target/release/swarmos-desktop.exe -Destination subject/SwarmOS.exe
    if(Test-Path -LiteralPath target/release/WebView2Loader.dll){Copy-Item -LiteralPath target/release/WebView2Loader.dll -Destination subject}
    Copy-Item -LiteralPath test/SwarmActions.exe -Destination subject/runtime
    $sha=Get-FixtureDigest subject/SwarmOS.exe
    $sha | Set-Content -LiteralPath appstage/sha256 -Encoding ascii
    'static class TestIdentity { public const string Subject="'+$sha+'",Reader="'+$pins.testOnly+'"; }'|Set-Content TestIdentity.cs -Encoding ascii
    $compiler=Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    & $compiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /codepage:65001 /out:FixtureDialogs.exe /r:System.Windows.Forms.dll /r:System.Drawing.dll FixtureDialogs.cs TestIdentity.cs
    if($LASTEXITCODE){throw 'Test-only dialog helper build failed.'}
    Get-FixtureDigest FixtureDialogs.exe | Set-Content -LiteralPath appstage/dialogHash -Encoding ascii
    if($ApproveSyntheticDialogs){& node supervisor.cjs --approve-synthetic-only}
    else{
        Write-Host 'Review two native test prompts, both naming Atlas Reader Fixture and Maple Reader Fixture.'
        & node supervisor.cjs
    }
    if($LASTEXITCODE){throw 'Synthetic Windows integration did not pass.'}
}finally{
    Pop-Location
    foreach($key in $old.Keys){[Environment]::SetEnvironmentVariable($key,$old[$key])}
}
