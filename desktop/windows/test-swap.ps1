# SPDX-License-Identifier: MIT
<#
.SYNOPSIS
Observe one real drag in a disposable three-agent Windows workspace.
.DESCRIPTION
This is an opt-in, operator-assisted integration test. It starts the local
SwarmActions companion, never sends mouse, keyboard or activation messages, and
observes only the new process's controls. Keep its entire window visible. When
the first rows appear, hold the Analyst title for about half a second and drag
it to the Writer pane below. Release there once. Leave the other pane alone.
Do this before Analyst finishes its 12 rows. Esc aborts the run.

The report fails unless capture, a complete geometry exchange, unchanged
control ownership, continued work and all three exact file digests are observed.
Times are observer times. A manual drag is required because WinForms acquires
mouse capture on button-down and the host checks the physical button state.
Use a trusted local build on an interactive, non-elevated Windows desktop.
.EXAMPLE
./desktop/windows/test-swap.ps1 -Manual -RuntimeDirectory ./work/devbuild
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [switch]$Manual,
    [ValidateNotNullOrEmpty()][string]$RuntimeDirectory = (Join-Path $PSScriptRoot '..\..\work\desktop-runtime'),
    [ValidateNotNullOrEmpty()][string]$OutputDirectory = [IO.Path]::GetTempPath(),
    [ValidatePattern('\A\\\\\.\\DISPLAY[0-9]{1,10}\z')][string]$DisplayId,
    [ValidateRange(15,90)][int]$TimeoutSeconds = 45
)
$ErrorActionPreference = 'Stop'
if (-not $Manual) { throw 'Use -Manual only when ready to drag the Analyst title into the Writer pane.' }
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::UserInteractive) { throw 'Use an interactive Windows session.' }
$exe = (Resolve-Path -LiteralPath (Join-Path $RuntimeDirectory 'SwarmActions.exe')).ProviderPath
$outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ($exe.StartsWith('\\') -or $outputRoot.StartsWith('\\') -or -not [IO.File]::Exists($exe)) { throw 'Local files required.' }
$digest = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant()
if (-not ('SwarmSwapWitness' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.IO;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Collections.Generic;
using System.Security.Cryptography;

public sealed class SwarmSwapWitness {
    [StructLayout(LayoutKind.Sequential)] public struct Point { public int x,y; }
    [StructLayout(LayoutKind.Sequential)] public struct Box {
        public int left,top,right,bottom;
        public bool Contains(Box b){return left<=b.left && top<=b.top && right>=b.right && bottom>=b.bottom;}
        public bool Contains(Point p){return p.x>=left && p.x<right && p.y>=top && p.y<bottom;}
    }
    [StructLayout(LayoutKind.Sequential)] struct Gui {
        public uint size,flags;
        public IntPtr active,focus,capture,menu,move,caret;
        public Box rect;
    }
    delegate bool Visit(IntPtr window,IntPtr arg);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window,uint mode);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out int id);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window,out Box box);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent,Visit visit,IntPtr arg);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread,ref Gui info);
    public class Evidence {
        public bool passed,stableControls,continuedRows,continuedDraft;
        public long baselineMs=-1,capturedMs=-1,swappedMs=-1;
        public int exitCode=-1,captureSamples;
        public Box work,form;
        public Box[] before=new Box[3],after=new Box[3];
        public List<string> errors=new List<string>();
        public List<Event> events=new List<Event>();
        public FileEvidence[] outputs=new FileEvidence[3];
    }
    public class Event {public long ms;public int agent,x,y;public string action,digest;}
    public class FileEvidence {public string name,expected,actual;public int length;public long savedMs=-1;}
    readonly Evidence result=new Evidence();
    readonly Stopwatch clock=new Stopwatch();
    readonly IntPtr[] panels=new IntPtr[3],surfaces=new IntPtr[3],grips=new IntPtr[3];
    readonly int[] updates=new int[3];
    readonly string[] expected=new string[3];
    readonly string[] rowHashes=new string[12],checkHashes=new string[12];
    int draftPrefix;
    readonly UTF8Encoding utf=new UTF8Encoding(false,true);
    int id,opened;
    uint thread;
    IntPtr root;
    bool sorted;
    static void Require(bool condition,string message){if(!condition)throw new InvalidDataException(message);}
    static string Hash(byte[] data){
        using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    string Payload(string display){
        var roles=new[]{"Analyst","Reviewer","Writer"};
        var names=new[]{"Table.tsv","Checks.txt","Agent-3.txt"};
        var rows=new List<string>();
        var checks=new List<string>();
        var json=new StringBuilder("[[\"column\",\"blank\",\"numeric\",\"sum\"]");
        for(int n=1;n<=12;n++){
            int blank=n%3;
            rows.Add(n+"\t"+blank+"\t1\t"+n);
            checks.Add("Column "+n+": "+(blank==0?"complete":blank+" blank"));
            rowHashes[n-1]=Hash(utf.GetBytes("column\tblank\tnumeric\tsum\n"+String.Join("\n",rows)));
            checkHashes[n-1]=Hash(utf.GetBytes(String.Join("\n",checks)));
            json.Append(",[\""+n+"\",\""+blank+"\",\"1\",\""+n+"\"]");
        }
        rows.Reverse();json.Append("]");
        expected[0]="column\tblank\tnumeric\tsum\n"+String.Join("\n",rows);
        expected[1]=String.Join("\n",checks);
        var draft=new StringBuilder();
        for(int n=1;n<=15;n++)draft.Append("Test note "+n+" \u2014 caf\u00e9, \u03a9, \u6771\u4eac. The draft remains attached to its editor across a tile exchange.\n");
        expected[2]=draft.Append("End of synthetic draft.").ToString();
        var payload=new StringBuilder().AppendLine("3");
        for(int i=0;i<3;i++){
            var bytes=utf.GetBytes(expected[i]);
            result.outputs[i]=new FileEvidence{name=names[i],expected=Hash(bytes),length=bytes.Length};
            payload.AppendLine(roles[i]).AppendLine(Convert.ToBase64String(i==2?bytes:utf.GetBytes("Test")));
        }
        return payload.AppendLine(Convert.ToBase64String(utf.GetBytes(json.ToString()))).AppendLine(display).ToString();
    }
    bool Own(IntPtr h){
        int pid;
        if(h==IntPtr.Zero)return false;
        uint tid=GetWindowThreadProcessId(h,out pid);
        return pid==id && tid!=0 && (thread==0||tid==thread) && IsWindowVisible(h);
    }
    Box Bounds(IntPtr h){
        Box b;
        if(!Own(h)||!GetWindowRect(h,out b)||b.right<=b.left||b.bottom<=b.top)
            throw new InvalidDataException("A live control is unavailable or no longer owned.");
        return b;
    }
    void Open(int i,IntPtr hit){
        Require(surfaces[i]==IntPtr.Zero&&Own(hit),"Invalid open target.");
        if(root==IntPtr.Zero){
            root=GetAncestor(hit,2);
            Require(Own(root),"Wrong form owner.");
            int pid;thread=GetWindowThreadProcessId(root,out pid);
            Require(thread!=0&&pid==id,"Invalid UI thread.");
            result.form=Bounds(root);
            Require(result.work.Contains(result.form),"Form outside approved work area.");
        }
        var panel=GetAncestor(hit,1);
        Require(Own(panel)&&GetAncestor(panel,1)==root,"Unexpected editor hierarchy.");
        Require(Array.IndexOf(panels,panel)<0,"Duplicated pane.");
        panels[i]=panel;surfaces[i]=hit;
        var surface=Bounds(hit);
        result.before[i]=Bounds(panel);
        Require(result.before[i].Contains(surface)&&result.form.Contains(result.before[i]),"Invalid baseline geometry.");
        // A header is the sole direct child above this editor. Enumerate only
        // after verifying that parent HWND. Never enumerate the desktop.
        var matches=new List<IntPtr>();
        EnumChildWindows(panel,delegate(IntPtr h,IntPtr ignore){
            Box b;
            if(Own(h)&&GetAncestor(h,1)==panel&&GetWindowRect(h,out b)&&b.bottom<=surface.top&&
                b.top<b.bottom&&b.right>b.left&&result.before[i].Contains(b))matches.Add(h);
            return true;
        },IntPtr.Zero);
        Require(matches.Count==1,"Could not identify a unique owned header.");
        grips[i]=matches[0];
        if(++opened==3){
            Require(result.before[0].right<result.before[1].left&&result.before[0].bottom<result.before[2].top,
                "Expected the original three-pane layout.");
            result.baselineMs=clock.ElapsedMilliseconds;
        }
    }
    void Observe(){
        if(opened!=3||result.outputs[0].savedMs>=0&&result.outputs[1].savedMs>=0&&result.outputs[2].savedMs>=0)return;
        Require(Bounds(root).Equals(result.form),"The entire form moved.");
        var info=new Gui{size=(uint)Marshal.SizeOf(typeof(Gui))};
        Require(GetGUIThreadInfo(thread,ref info),"Cannot read the companion UI thread.");
        if(info.capture==grips[0]&&result.swappedMs<0){
            if(result.capturedMs<0)result.capturedMs=clock.ElapsedMilliseconds;
            result.captureSamples++;
        }
        bool original=true,exchanged=true;
        var boxes=new Box[3];
        for(int i=0;i<3;i++){
            boxes[i]=Bounds(panels[i]);
            original &= boxes[i].Equals(result.before[i]);
            exchanged &= boxes[i].Equals(result.before[2-i]);
        }
        if(result.swappedMs<0&&!exchanged)return; // a multi-HWND relayout may be in progress
        Require(exchanged&&!original,"The exchanged geometry was not preserved.");
        for(int i=0;i<3;i++){
            Require(GetAncestor(panels[i],1)==root&&GetAncestor(grips[i],1)==panels[i]&&
                GetAncestor(surfaces[i],1)==panels[i],"A control changed parent.");
            if(!boxes[i].Contains(Bounds(surfaces[i]))||!boxes[i].Contains(Bounds(grips[i]))){
                if(result.swappedMs<0)return;
                throw new InvalidDataException("A control moved outside its pane.");
            }
        }
        if(result.swappedMs<0){
            result.after=boxes;result.swappedMs=clock.ElapsedMilliseconds;
            Require(result.capturedMs>=result.baselineMs&&result.captureSamples>=2,"No sustained Analyst header capture observed.");
            result.stableControls=true;
        }
    }
    void Receive(string line){
        var f=line.Split('|');
        Require(f.Length==5,"Invalid event envelope.");
        int i=int.Parse(f[0]);var p=new Point{x=int.Parse(f[2]),y=int.Parse(f[3])};
        Require(i>=0&&i<3&&result.work.Contains(p)&&f[4].Length==64,"Invalid event data.");
        result.events.Add(new Event{ms=clock.ElapsedMilliseconds,action=f[1],agent=i+1,x=p.x,y=p.y,digest=f[4]});
        var hit=WindowFromPoint(p);
        if(f[1]=="open"){Require(f[4]==Hash(new byte[0]),"Nonempty initial surface.");Open(i,hit);return;}
        Require(surfaces[i]!=IntPtr.Zero&&result.outputs[i].savedMs<0,"Event order changed.");
        if(f[1]=="save"){
            Require(f[4]==result.outputs[i].expected,"Save receipt digest mismatch.");
            Require(Bounds(panels[i]).Contains(p)&&Own(hit)&&GetAncestor(hit,2)==root,"Save target outside the owned pane.");
            Require(i!=0||sorted,"Table was not sorted.");
            Require(i!=2||draftPrefix==expected[2].Length,"No final editor readback.");
            result.outputs[i].savedMs=clock.ElapsedMilliseconds;
            return;
        }
        Require(hit==surfaces[i]&&Own(hit),"Update missed its original live widget.");
        if(i==0&&f[1]=="sort"){Require(!sorted&&updates[0]==12&&f[4]==result.outputs[0].expected,"Invalid sort.");sorted=true;return;}
        Require(f[1]==new[]{"row","check","insert"}[i],"Unexpected action.");
        if(i<2){
            Require(updates[i]<12&&(i==0?rowHashes:checkHashes)[updates[i]]==f[4],"Intermediate table or review mismatch.");
        }else{
            int end=draftPrefix+1;
            while(end<=expected[2].Length&&Hash(utf.GetBytes(expected[2].Substring(0,end)))!=f[4])end++;
            Require(end<=expected[2].Length,"Draft is not a longer prefix of the expected text.");
            draftPrefix=end;
        }
        updates[i]++;
        if(result.swappedMs>=0&&result.after[i].Contains(p)){
            if(i==0)result.continuedRows=true;
            if(i==2)result.continuedDraft=true;
        }
    }
    public Evidence Run(string exe,string dir,string display,string pin,int x,int y,int width,int height,int timeout){
        result.work=new Box{left=x,top=y,right=x+width,bottom=y+height};
        string payload=Payload(display);
        using(var proc=new Process()){
            proc.StartInfo=new ProcessStartInfo(exe,"project --display"){WorkingDirectory=dir,UseShellExecute=false,
                CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true};
            proc.StartInfo.EnvironmentVariables["SWARM_APPROVED_DISPLAY"]=pin;
            var old=SetThreadDpiAwarenessContext(new IntPtr(-4));
            try{
                Require(old!=IntPtr.Zero,"DPI context unavailable.");
                clock.Start();proc.Start();id=proc.Id;
                var errors=proc.StandardError.ReadToEndAsync();
                proc.StandardInput.Write(payload);proc.StandardInput.Close();
                var next=proc.StandardOutput.ReadLineAsync();
                while(clock.Elapsed.TotalSeconds<timeout){
                    if(next.Wait(12)){
                        if(next.Result==null)break;
                        Receive(next.Result);next=proc.StandardOutput.ReadLineAsync();
                    }
                    Observe();
                }
                Require(proc.WaitForExit(Math.Max(0,timeout*1000-(int)clock.ElapsedMilliseconds)),"Companion timeout.");
                result.exitCode=proc.ExitCode;
                Require(result.exitCode==0&&errors.Wait(500)&&errors.Result.Length==0,"Companion stopped or returned an error.");
                Require(result.stableControls&&result.continuedRows&&result.continuedDraft,
                    "No verified live swap. Drag Analyst to Writer earlier, while the first rows appear.");
                Require(updates[0]==12&&updates[1]==12&&updates[2]>1,"Missing table, checklist or editor operations.");
            } catch(Exception error){result.errors.Add(error.Message);}
            finally{
                if(old!=IntPtr.Zero)SetThreadDpiAwarenessContext(old);
                if(id!=0&&!proc.HasExited){proc.Kill();proc.WaitForExit(2000);}
                if(id!=0&&proc.HasExited)result.exitCode=proc.ExitCode;
            }
        }
        foreach(var file in result.outputs){
            var path=Path.Combine(dir,file.name);
            if(File.Exists(path))file.actual=Hash(File.ReadAllBytes(path));
            if(file.savedMs<0||file.actual!=file.expected)result.errors.Add("Missing or mismatched output: "+file.name);
        }
        result.passed=result.errors.Count==0;
        return result;
    }
}
'@
}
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
        throw 'The trusted companion could not enumerate displays.'
    }
    $records = @($raw.Result | ConvertFrom-Json)
} finally {
    if (-not $inventory.HasExited) { $inventory.Kill() }
    $inventory.Dispose()
}
$matchesDisplay = @($records | Where-Object { if ($DisplayId) { $_.id -ceq $DisplayId } else { $_.primary } })
if ($matchesDisplay.Count -ne 1) { throw 'Select exactly one available display.' }
$d = $matchesDisplay[0]
$pin = $d | ConvertTo-Json -Compress
if (-not $raw.Result.Contains($pin)) { throw 'Unable to reproduce the exact approved display record.' }
$folder = Join-Path $outputRoot ('swarmos-swap-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $folder
Write-Host "Evidence folder $folder"
Write-Host 'As rows appear, hold Analyst by its title for half a second. Drag to Writer and release once.'
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash.ToLowerInvariant() -cne $digest) { throw 'Build changed after inventory.' }
$witness = [SwarmSwapWitness]::new()
$report = $witness.Run($exe,$folder,$d.id,$pin,$d.x,$d.y,$d.width,$d.height,$TimeoutSeconds)
$report | Add-Member -NotePropertyName companionSha256 -NotePropertyValue $digest
$report | Add-Member -NotePropertyName display -NotePropertyValue $d
$report | Add-Member -NotePropertyName mode -NotePropertyValue 'operator-assisted'
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $folder 'report.json') -Encoding UTF8
$report.outputs | Format-Table name,length,savedMs,actual -AutoSize
if (-not $report.passed) { throw ($report.errors -join ' / ') }
Write-Output "Observed live swap after $($report.swappedMs) ms and verified all three outputs."
