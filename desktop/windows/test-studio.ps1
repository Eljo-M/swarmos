# SPDX-License-Identifier: MIT
<#
.SYNOPSIS
Observe an untouched, disposable Studio review on one approved display.
.DESCRIPTION
Supply a trusted local build and the Rust generator's 120 x 80 x 24 mm fixture
with 2 mm floor and walls. The harness generates a plain draft and inert app.js
source in memory. Keep the workspace uncovered and leave it untouched until the
eight-second countdown ends. No click, key, activation or posting API is used.
The observer samples the spawned process's own controls and records hashes,
coordinates and elapsed times. No screenshots, mail, project or printer writes.
.EXAMPLE
./desktop/windows/test-studio.ps1 -RuntimeDirectory ./work/devbuild -TrayPath ./work/Tray.3mf
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateNotNullOrEmpty()][string]$TrayPath,
    [ValidateNotNullOrEmpty()][string]$RuntimeDirectory = (Join-Path $PSScriptRoot '..\..\work\desktop-runtime'),
    [ValidateNotNullOrEmpty()][string]$OutputDirectory = [IO.Path]::GetTempPath(),
    [ValidatePattern('\A\\\\\.\\DISPLAY[0-9]{1,10}\z')][string]$DisplayId,
    [ValidateRange(15,60)][int]$TimeoutSeconds = 25
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::UserInteractive) { throw 'Use an interactive Windows desktop.' }
$exe = (Resolve-Path -LiteralPath (Join-Path $RuntimeDirectory 'SwarmActions.exe')).ProviderPath
$fixture = (Resolve-Path -LiteralPath $TrayPath).ProviderPath
$outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ($exe.StartsWith('\\') -or $fixture.StartsWith('\\') -or $outputRoot.StartsWith('\\') -or
    [IO.Path]::GetExtension($fixture) -ine '.3mf' -or (Get-Item -LiteralPath $fixture).Length -gt 96000) {
    throw 'Use local files and the standard small generated tray.'
}
$archive = [IO.File]::ReadAllBytes($fixture)
Add-Type -AssemblyName System.IO.Compression
$zip = [IO.Compression.ZipArchive]::new([IO.MemoryStream]::new($archive,$false))
try {
    $part = $zip.GetEntry('3D/3dmodel.model')
    if ($zip.Entries.Count -ne 3 -or -not $part -or $part.Length -gt $archive.Length -or
        $part.Length -ne $part.CompressedLength) { throw 'Use the Rust generator geometry package.' }
    $reader = [IO.StreamReader]::new($part.Open())
    try { $xml = $reader.ReadToEnd() } finally { $reader.Dispose() }
    if (-not $xml.Contains('Outside 120.0 x 80.0 x 24.0 mm. Floor 2.0 mm. Wall 2.0 mm. Outer radius 8.00 mm.') -or
        [regex]::Matches($xml,'<vertex ').Count -ne 274 -or [regex]::Matches($xml,'<triangle ').Count -ne 544) {
        throw 'Expected a generated 120 x 80 x 24 mm organizer with a 2 mm floor and walls.'
    }
} finally { $zip.Dispose() }
if (-not ('StudioWitness' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
using System.Diagnostics;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

public sealed class StudioWitness {
    [StructLayout(LayoutKind.Sequential)] public struct Pt { public int x,y; }
    [StructLayout(LayoutKind.Sequential)] public struct Box {
        public int left,top,right,bottom;
        public bool Contains(Box b){return b.left>=left&&b.top>=top&&b.right<=right&&b.bottom<=bottom;}
        public bool Contains(Pt p){return p.x>=left&&p.y>=top&&p.x<right&&p.y<bottom;}
    }
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Box box);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h,uint mode);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Pt point);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder text,int max);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,IntPtr n,StringBuilder b,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h,IntPtr dc);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc,int x,int y);
    delegate bool Visit(IntPtr h,IntPtr p);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent,Visit visit,IntPtr p);
    public class Sample {public int slot,x,y;public string op,sha256,control;public long ms;}
    public class Prefix {public long ms;public int chars;public string sha256;}
    public class Report {
        public List<Sample> events=new List<Sample>();
        public List<Prefix> draftStates=new List<Prefix>();
        public List<string> failures=new List<string>();
        public bool passed,sourceReadback,draftReadback,highlightSeen,untouchedClose;
        public int exitCode=-1,meshSamples,rotatedSamples,changedSamples;
        public long elapsedMs,afterLastActionMs;
        public Box work,form,viewport,editor,source;
    }
    static readonly UTF8Encoding Utf=new UTF8Encoding(false,true);
    const string Draft="Subject: Organizer review\n\nHi team,\n\nThe 120 x 80 x 24 mm tray uses a 2 mm floor and walls. Please check the dimensions and the app.js preview before deciding on a next step.\n\nReview only \u2014 caf\u00e9, \u03a9, \u6771\u4eac.\nNo message has been sent.";
    const string Source="const tray = Object.freeze({ length: 120, width: 80, height: 24 });\nconst wall = 2;\nconst floor = 2;\nconst inside = [tray.length - 2 * wall, tray.width - 2 * wall, tray.height - floor];\n";
    readonly Report report=new Report();
    readonly Stopwatch clock=new Stopwatch();
    readonly HashSet<string> observed=new HashSet<string>();
    int pid,lastPrefix=-1;
    IntPtr root,viewport,editor,code;
    byte[] model;
    bool[] before;
    static void Check(bool ok,string message){if(!ok)throw new InvalidDataException(message);}
    static string Digest(byte[] data){
        using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    bool Own(IntPtr h){
        int owner;
        return h!=IntPtr.Zero&&GetWindowThreadProcessId(h,out owner)!=0&&pid==owner&&IsWindowVisible(h);
    }
    Box Bounds(IntPtr h){
        Box b;
        if(!Own(h)||!GetWindowRect(h,out b)||!report.work.Contains(b)||b.right<=b.left||b.bottom<=b.top)
            throw new InvalidDataException("Missing control or control outside approved display.");
        return b;
    }
    string Class(IntPtr h){
        Check(Own(h),"Unexpected control owner.");
        var name=new StringBuilder(256);
        Check(GetClassName(h,name,name.Capacity)>0,"Unknown control class.");
        return name.ToString();
    }
    string Read(IntPtr h){
        Check(Own(h)&&GetAncestor(h,2)==root,"Read target changed.");
        var text=new StringBuilder(4096);IntPtr result;
        Check(SendMessageTimeout(h,13,(IntPtr)text.Capacity,text,2,300,out result)!=IntPtr.Zero,"WM_GETTEXT timed out.");
        return text.ToString().Replace("\r\n","\n").Replace('\r','\n');
    }
    void Discover(IntPtr h){
        root=GetAncestor(h,2);report.form=Bounds(root);
        viewport=h;report.viewport=Bounds(h);
        var editors=new List<IntPtr>();
        EnumChildWindows(root,delegate(IntPtr child,IntPtr arg){
            if(Own(child)&&Class(child).IndexOf("richedit",StringComparison.OrdinalIgnoreCase)>=0)editors.Add(child);
            return true;
        },IntPtr.Zero);
        Check(editors.Count==2,"Expected two distinct RichEdit controls.");
        editors.Sort(delegate(IntPtr a,IntPtr b){return Bounds(a).top.CompareTo(Bounds(b).top);});
        editor=editors[0];code=editors[1];
        report.editor=Bounds(editor);report.source=Bounds(code);
        Check(report.form.Contains(report.viewport)&&report.form.Contains(report.source)&&report.form.Contains(report.editor)&&
            report.editor.left>report.viewport.right&&report.source.top>Math.Max(report.editor.bottom,report.viewport.bottom),
            "Studio panes overlap or use the wrong layout.");
    }
    void ObserveDraft(){
        if(editor==IntPtr.Zero||observed.Contains("draft"))return;
        string value=Read(editor);
        Check(value.Length>=lastPrefix&&Draft.StartsWith(value,StringComparison.Ordinal),"Draft is not a growing prefix.");
        if(value.Length!=lastPrefix){
            lastPrefix=value.Length;
            report.draftStates.Add(new Prefix{ms=clock.ElapsedMilliseconds,chars=value.Length,sha256=Digest(Utf.GetBytes(value))});
        }
    }
    // Sample only exposed pixels of a verified child. The wireframe test uses
    // the mint tray silhouette, never pixels from unrelated windows.
    bool[] Silhouette(out int occupied){
        var b=Bounds(viewport);Check(b.Equals(report.viewport),"Viewport changed.");
        var bits=new bool[32*20];occupied=0;
        var dc=GetDC(viewport);Check(dc!=IntPtr.Zero,"Missing viewport device context.");
        try{
            for(int j=0;j<20;j++)for(int i=0;i<32;i++){
                int x=(2*i+1)*(b.right-b.left)/64,y=(2*j+1)*(b.bottom-b.top)/40;
                var p=new Pt{x=b.left+x,y=b.top+y};
                Check(WindowFromPoint(p)==viewport,"Preview is covered.");
                uint rgb=GetPixel(dc,x,y);
                Check(rgb!=0xffffffff,"Preview pixel unavailable.");
                int r=(int)(rgb&255),g=(int)((rgb>>8)&255),blue=(int)((rgb>>16)&255);
                if(g>r+20&&blue>r+15){bits[j*32+i]=true;occupied++;}
            }
        }finally{ReleaseDC(viewport,dc);}
        Check(occupied>=50,"No visible tray silhouette.");
        return bits;
    }
    bool Highlight(){
        var b=Bounds(code);var dc=GetDC(code);
        Check(dc!=IntPtr.Zero,"Missing code device context.");
        int count=0;
        try{
            for(int y=2;y<Math.Min(42,b.bottom-b.top);y+=3)
                for(int x=4;x<Math.Min(350,b.right-b.left);x+=8) {
                    if(WindowFromPoint(new Pt{x=b.left+x,y=b.top+y})!=code)continue;
                    if(GetPixel(dc,x,y)==0x434223 && ++count>=6)return true;
                }
        }finally{ReleaseDC(code,dc);}
        return false;
    }
    void Receive(string line){
        string[] f=line.Split('|');
        Check(f.Length==5,"Unexpected channel, edited draft or malformed event.");
        string op=f[1];int slot=int.Parse(f[0]);
        int expected=op=="mesh"||op=="rotate"?0:op=="draft"?1:op=="source"||op=="highlight"?2:-1;
        Check(expected>=0&&slot==expected&&!observed.Contains(op),"Unexpected slot, action or duplicate.");
        var p=new Pt{x=int.Parse(f[2]),y=int.Parse(f[3])};
        Check(report.work.Contains(p),"Event outside approved display.");
        IntPtr h=WindowFromPoint(p);string name=Class(h);
        report.events.Add(new Sample{slot=slot,op=op,x=p.x,y=p.y,sha256=f[4],control=name,ms=clock.ElapsedMilliseconds});
        Check(f[4]==Digest(slot==0?model:Utf.GetBytes(slot==1?Draft:Source)),"Event digest mismatch.");
        if(op=="mesh")Discover(h);
        Check(Own(root)&&GetAncestor(h,2)==root&&Bounds(root).Equals(report.form),"Unexpected Studio form.");
        if(op=="mesh"){
            before=Silhouette(out report.meshSamples);
        }else if(op=="rotate"){
            Check(before!=null&&name.IndexOf("button",StringComparison.OrdinalIgnoreCase)>=0&&
                GetAncestor(GetAncestor(h,1),1)==GetAncestor(viewport,1),"Wrong rotation control.");
            var after=Silhouette(out report.rotatedSamples);
            for(int i=0;i<after.Length;i++)if(before[i]!=after[i])report.changedSamples++;
            Check(report.changedSamples>=25,"No significant change in actual 3D projection.");
        }else if(op=="draft"){
            ObserveDraft();
            Check(h==editor&&Read(editor)==Draft&&Bounds(h).Equals(report.editor),"Incorrect unsent draft.");
            report.draftReadback=true;
        }else{
            Check(h==code&&Read(code)==Source&&Bounds(h).Equals(report.source),"Incorrect app.js preview.");
            if(op=="source")report.sourceReadback=true;
            else{
                Check(observed.Contains("source"),"Highlight arrived before source.");
                report.highlightSeen=Highlight();
            }
        }
        observed.Add(op);
    }
    public Report Run(string exe,string dir,string pin,string display,byte[] bytes,int x,int y,int width,int height,int timeout){
        model=bytes;
        report.work=new Box{left=x,top=y,right=x+width,bottom=y+height};
        var payload=new StringBuilder();
        foreach(var input in new[]{model,Utf.GetBytes(Draft),Utf.GetBytes(Source)})
            payload.AppendLine(Convert.ToBase64String(input));
        payload.AppendLine(display);
        using(var proc=new Process()){
            proc.StartInfo=new ProcessStartInfo(exe,"studio --display"){UseShellExecute=false,CreateNoWindow=true,
                WorkingDirectory=dir,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true};
            proc.StartInfo.EnvironmentVariables["SWARM_APPROVED_DISPLAY"]=pin;
            var old=SetThreadDpiAwarenessContext(new IntPtr(-4));
            try{
                Check(old!=IntPtr.Zero,"DPI context unavailable.");
                clock.Start();proc.Start();pid=proc.Id;
                var stderr=proc.StandardError.ReadToEndAsync();
                proc.StandardInput.Write(payload.ToString());proc.StandardInput.Close();
                var next=proc.StandardOutput.ReadLineAsync();
                while(clock.Elapsed.TotalSeconds<timeout){
                    if(next.Wait(25)){
                        if(next.Result==null)break;
                        Receive(next.Result);next=proc.StandardOutput.ReadLineAsync();
                    }
                    ObserveDraft();
                    if(observed.Contains("highlight")&&!report.highlightSeen&&clock.ElapsedMilliseconds<5000)
                        report.highlightSeen=Highlight();
                }
                Check(proc.WaitForExit(Math.Max(0,timeout*1000-(int)clock.ElapsedMilliseconds)),"Studio timeout. Leave review untouched.");
                report.elapsedMs=clock.ElapsedMilliseconds;
                Check(proc.ExitCode==0&&stderr.Wait(500)&&stderr.Result.Length==0,"Companion returned an error.");
                Check(observed.Count==5&&report.sourceReadback&&report.draftReadback&&report.highlightSeen,"Missing action or visible highlight.");
                report.afterLastActionMs=report.elapsedMs-report.events[4].ms;
                report.untouchedClose=report.afterLastActionMs>=7700&&report.afterLastActionMs<=12000;
                Check(report.untouchedClose,"Expected the untouched review countdown.");
                Check(Directory.GetFileSystemEntries(dir).Length==0,"Unexpected file creation during review.");
            }catch(Exception error){report.failures.Add(error.Message);}
            finally{
                if(old!=IntPtr.Zero)SetThreadDpiAwarenessContext(old);
                if(pid!=0&&!proc.HasExited){proc.Kill();proc.WaitForExit(2000);}
                if(pid!=0&&proc.HasExited)report.exitCode=proc.ExitCode;
            }
        }
        report.passed=report.failures.Count==0;
        return report;
    }
}
'@
}
$sha = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
$inventory = [Diagnostics.Process]::new()
$inventory.StartInfo = [Diagnostics.ProcessStartInfo]::new($exe,'displays')
$inventory.StartInfo.UseShellExecute = $false
$inventory.StartInfo.CreateNoWindow = $true
$inventory.StartInfo.RedirectStandardInput = $true
$inventory.StartInfo.RedirectStandardOutput = $true
$inventory.StartInfo.RedirectStandardError = $true
$null = $inventory.Start()
try {
    $inventory.StandardInput.Close()
    $raw = $inventory.StandardOutput.ReadToEndAsync()
    $errors = $inventory.StandardError.ReadToEndAsync()
    if (-not $inventory.WaitForExit(5000) -or $inventory.ExitCode -ne 0 -or $errors.Result.Length -or $raw.Result.Length -gt 8192) {
        throw 'Could not read display inventory.'
    }
    $displays = @($raw.Result | ConvertFrom-Json)
} finally {
    if (-not $inventory.HasExited) { $inventory.Kill() }
    $inventory.Dispose()
}
$selection = @($displays | Where-Object { if ($DisplayId) { $_.id -ceq $DisplayId } else { $_.primary } })
if ($selection.Count -ne 1) { throw 'Select an available display.' }
$d = $selection[0]
$pin = $d | ConvertTo-Json -Compress
if (-not $raw.Result.Contains($pin)) { throw 'Display pin differs from inventory.' }
$folder = Join-Path $outputRoot ('swarmos-studio-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $folder
Write-Host "Evidence folder $folder"
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -cne $sha) { throw 'Build changed after inventory.' }
$observer = [StudioWitness]::new()
$report = $observer.Run($exe,$folder,$pin,$d.id,$archive,$d.x,$d.y,$d.width,$d.height,$TimeoutSeconds)
$report | Add-Member -NotePropertyName companionSha256 -NotePropertyValue $sha
$report | Add-Member -NotePropertyName display -NotePropertyValue $d
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $folder 'report.json') -Encoding UTF8
$report.events | Format-Table slot,op,ms,x,y -AutoSize
if (-not $report.passed) { throw ($report.failures -join ' / ') }
Write-Output "Three live panes verified. Automatic close $($report.afterLastActionMs) ms after last action."
