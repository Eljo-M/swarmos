# SPDX-License-Identifier: MIT
<#
.SYNOPSIS
Run a single visible Windows notes regression with one through four specialist editors.
.DESCRIPTION
Use the Windows x64 desktop and a trusted, locally built SwarmActions.exe. The test
opens one temporary notes form. Keep it unobscured. No global input is generated.
Only the spawned process's editor controls are read. The test samples contrast at
owned control locations and stores no screen captures. It checks exact Unicode text
through WM_GETTEXT and reads the saved files independently. Times represent receipt
of the event by the test process. The output folder gets a new subfolder for each run.
Pass an exact inventory ID with -DisplayId to test a selected monitor. The default
remains the current primary display and exercises the legacy notes invocation.
.EXAMPLE
./desktop/windows/test-visibility.ps1 -RuntimeDirectory ./work/desktop-runtime -Count 4
#>
#Requires -Version 5.1
[CmdletBinding()]
param(
    [ValidateNotNullOrEmpty()][string]$RuntimeDirectory = (Join-Path $PSScriptRoot '..\..\work\desktop-runtime'),
    [ValidateNotNullOrEmpty()][string]$OutputDirectory = [System.IO.Path]::GetTempPath(),
    [ValidatePattern('\A\\\\\.\\DISPLAY[0-9]{1,10}\z')][string]$DisplayId,
    [ValidateRange(1,4)][int]$Count = 3,
    [ValidateRange(10,120)][int]$TimeoutSeconds = 45
)
$ErrorActionPreference = 'Stop'
if ($env:OS -ne 'Windows_NT' -or -not [Environment]::UserInteractive) { throw 'Use an interactive Windows session.' }
$binary = (Resolve-Path -LiteralPath (Join-Path $RuntimeDirectory 'SwarmActions.exe')).ProviderPath
if (-not [System.IO.File]::Exists($binary) -or $binary.StartsWith('\\')) { throw 'Select a locally built SwarmActions.exe.' }
$outputRoot = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if ($outputRoot.StartsWith('\\')) { throw 'Use a local output directory.' }
$null = [System.IO.Directory]::CreateDirectory($outputRoot)
$runDir = Join-Path $outputRoot ('swarmos-visibility-' + [Guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $runDir
Write-Host "Evidence folder $runDir"
if (-not ('SwarmWindowsNotesProbe' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Runtime.InteropServices;
using System.Collections.Generic;
using System.Security.Cryptography;


public static class SwarmWindowsNotesProbe {
    [StructLayout(LayoutKind.Sequential)] struct Pt { public int X,Y; }
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int L,T,R,B; }
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr ctx);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Pt p);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rect r);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder b,int n);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr h,uint msg,IntPtr p,StringBuilder b,uint flags,uint timeout,out IntPtr result);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
    [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h,IntPtr dc);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc,int x,int y);

    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h,uint flags);
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct ScreenInfo {
        public uint size;
        public Rect bounds,work;
        public uint flags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)]public string name;
    }
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,uint flags);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr monitor,ref ScreenInfo info);
    static bool Placement(IntPtr window,string display,out ScreenInfo info){
        info=new ScreenInfo{size=(uint)Marshal.SizeOf(typeof(ScreenInfo))};
        Rect rect;
        if(!GetMonitorInfo(MonitorFromWindow(window,0),ref info)||!GetWindowRect(window,out rect))return false;
        bool selected=String.IsNullOrEmpty(display)?(info.flags&1)!=0:info.name==display;
        return selected && rect.L>=info.work.L && rect.T>=info.work.T && rect.R<=info.work.R && rect.B<=info.work.B;
    }
    [DllImport("user32.dll",EntryPoint="GetWindowLongW")] static extern int GetWindowLong(IntPtr h,int index);
    delegate bool Visit(IntPtr h,IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint threadId,Visit visit,IntPtr context);
    const int PointerOrigin=32; // Near the monitor edge, the marker shifts inside the work area.
    const int OverlayStyles=0x080800A0; // NOACTIVATE, LAYERED, TOOLWINDOW, TRANSPARENT
    const int Root=2;
    static IntPtr PointerAt(IntPtr editor,int pid,int x,int y,string display){
        int owner;
        uint thread=GetWindowThreadProcessId(editor,out owner);
        if(thread==0 || owner!=pid)return IntPtr.Zero;
        IntPtr hit=IntPtr.Zero;
        EnumThreadWindows(thread,delegate(IntPtr h,IntPtr context){
            Rect r;ScreenInfo info;
            if(Own(h,pid) && (GetWindowLong(h,-20)&OverlayStyles)==OverlayStyles &&
               GetWindowRect(h,out r) && Placement(h,display,out info) &&
               x>=r.L && x<r.R && y>=r.T && y<r.B &&
               r.L==Math.Max(info.work.L,Math.Min(info.work.R-(r.R-r.L),x-PointerOrigin)) &&
               r.T==Math.Max(info.work.T,Math.Min(info.work.B-(r.B-r.T),y-PointerOrigin))){
                hit=h;return false;
            }
            return true;
        },IntPtr.Zero);
        return hit;
    }
    public class Sample {
        public double ms; public int agent,x,y; public string op,sha256;
        public bool owned; public string windowClass;
    }
    public class Lane {
        public int agent,inserts,byteLength; public string role,expected,actual;
        public double opened=-1,firstInsert=-1,lastInsert=-1,saved=-1;
        public bool editorExposed,controlMatches,visibleInk,bytesMatch,pointerAtSave;
    }
    public class Report {
        public string observedDisplay;
        public int count,processId,exitCode,uniqueEditors,uniquePointers; public bool passed,overlap,singleForm;
        public Lane[] agents; public List<Sample> events=new List<Sample>();
        public List<string> failures=new List<string>();
    }
    static string Digest(byte[] data){
        using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(data)).Replace("-","").ToLowerInvariant();
    }
    static bool Own(IntPtr h,int id) {
        int pid;
        return h!=IntPtr.Zero && GetWindowThreadProcessId(h,out pid)!=0 && pid==id && IsWindowVisible(h);
    }
    // Probe only visible pixels whose hit test is the exact owned RichEdit. Never store pixels.
    static bool Ink(IntPtr h,int id) {
        Rect r;
        if(!Own(h,id)||!GetWindowRect(h,out r))return false;
        var dc=GetDC(IntPtr.Zero);
        if(dc==IntPtr.Zero)return false;
        try {
            int bright=0;
            for(int y=r.T+4;y<Math.Min(r.B,r.T+34);y+=3)
                for(int x=r.L+3;x<Math.Min(r.R,r.L+98);x+=3) {
                    if(WindowFromPoint(new Pt{X=x,Y=y})!=h || !Own(h,id))continue;
                    uint c=GetPixel(dc,x,y);
                    if(c!=0xffffffff && (c&255)>164 && ((c>>8)&255)>164 && ((c>>16)&255)>164 && ++bright>=4)return true;
                }
        } finally {ReleaseDC(IntPtr.Zero,dc);}
        return false;
    }
    static string ReadEditor(IntPtr h,int pid){
        if(!Own(h,pid))return null;
        var b=new StringBuilder(4096); IntPtr result;
        if(SendMessageTimeout(h,13,(IntPtr)b.Capacity,b,2,250,out result)==IntPtr.Zero)return null;
        return b.ToString().Replace("\r\n","\n").Replace('\r','\n');
    }
    public static Report Run(string exe,string dir,int count,int timeout,string display){
        var report=new Report{count=count,agents=new Lane[count]};
        var roles=new[]{"Analyst","Editor","Auditor","Planner"};
        var utf=new UTF8Encoding(false,true);
        var payload=new StringBuilder().AppendLine(count.ToString());
        var root=IntPtr.Zero;
        var editors=new HashSet<IntPtr>();var pointers=new HashSet<IntPtr>();
        var bodies=new string[count];var handles=new IntPtr[count];var prefix=new int[count];
        for(int i=0;i<count;i++) {
            bodies[i]="Editor "+(i+1)+" "+roles[i]+" \u2014 caf\u00e9 \u00eb \u03a9 \u6771\u4eac "+Char.ConvertFromUtf32(0x1f680)+"\nLine two "+new string((char)('A'+i),6+i*7)+".";
            var data=utf.GetBytes(bodies[i]);
            payload.AppendLine(roles[i]).AppendLine(Convert.ToBase64String(data));
            report.agents[i]=new Lane{agent=i+1,role=roles[i],byteLength=data.Length,expected=Digest(data)};
        }
        using(var proc=new Process()){
            bool targeted=!String.IsNullOrEmpty(display);
            if(targeted)payload.AppendLine(display);
            proc.StartInfo=new ProcessStartInfo(exe,targeted?"notes --display":"notes"){WorkingDirectory=dir,UseShellExecute=false,CreateNoWindow=true,
                RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true};
            var timer=Stopwatch.StartNew();
            proc.Start();report.processId=proc.Id;
            var old=SetThreadDpiAwarenessContext((IntPtr)(-4));
            try {
                var errors=proc.StandardError.ReadToEndAsync();
                proc.StandardInput.Write(payload.ToString());proc.StandardInput.Close();
                var next=proc.StandardOutput.ReadLineAsync();
                while(timer.Elapsed.TotalSeconds<timeout){
                    if(!next.Wait(25))continue;
                    string line=next.Result;
                    if(line==null)break;
                    var sample=new Sample{ms=Math.Round(timer.Elapsed.TotalMilliseconds,2)};
                    next=proc.StandardOutput.ReadLineAsync();
                    var fields=line.Split('|');
                    if(fields.Length!=5)throw new InvalidDataException("Companion event format");
                    int i=int.Parse(fields[0]);var lane=report.agents[i];
                    sample.agent=i+1;sample.op=fields[1];sample.x=int.Parse(fields[2]);sample.y=int.Parse(fields[3]);sample.sha256=fields[4];
                    var h=WindowFromPoint(new Pt{X=sample.x,Y=sample.y});
                    sample.owned=Own(h,report.processId);
                    if(sample.owned){
                        var cls=new StringBuilder(256);GetClassName(h,cls,cls.Capacity);sample.windowClass=cls.ToString();
                    }
                    report.events.Add(sample);
                    if(sample.op=="open"||sample.op=="insert"){
                        bool editor=sample.owned && sample.windowClass.IndexOf("richedit",StringComparison.OrdinalIgnoreCase)>=0;
                        if(!editor)report.failures.Add("Agent "+(i+1)+" editor obscured or unexpected class at "+sample.ms);
                        else if(handles[i]==IntPtr.Zero){
                            handles[i]=h;editors.Add(h);
                            var parent=GetAncestor(h,Root);
                            if(!Own(parent,report.processId))report.failures.Add("Invalid editor parent");
                            ScreenInfo info;
                            if(!Placement(parent,display,out info))report.failures.Add("The notes form is outside the selected work area");
                            report.observedDisplay=info.name;
                            if(root==IntPtr.Zero)root=parent;
                            if(root!=parent)report.failures.Add("Editors do not share one notes form");
                        }
                        else if(handles[i]!=h)report.failures.Add("Editor handle changed");
                    }
                    if(sample.op=="open"){
                        if(lane.opened>=0||sample.sha256!=Digest(new byte[0]))report.failures.Add("Invalid open event");
                        lane.opened=sample.ms;
                    }else if(sample.op=="insert"){
                        if(lane.opened<0||lane.saved>=0)report.failures.Add("Invalid insert order");
                        lane.inserts++;if(lane.firstInsert<0)lane.firstInsert=sample.ms;lane.lastInsert=sample.ms;
                        bool match=false;
                        for(int n=prefix[i]+1;n<=bodies[i].Length;n++){
                            if(Char.IsHighSurrogate(bodies[i][n-1]))continue;
                            if(Digest(utf.GetBytes(bodies[i].Substring(0,n)))==sample.sha256){prefix[i]=n;match=true;break;}
                        }
                        if(!match)report.failures.Add("Insert hash is not a longer prefix of expected text");
                        if(sample.sha256==lane.expected&&handles[i]!=IntPtr.Zero){
                            lane.editorExposed=sample.owned && h==handles[i];
                            lane.controlMatches=ReadEditor(handles[i],report.processId)==bodies[i];
                        }
                    }else if(sample.op=="save"){
                        if(lane.saved>=0||lane.inserts==0||sample.sha256!=lane.expected||prefix[i]!=bodies[i].Length)
                            report.failures.Add("Invalid save order or hash");
                        lane.saved=sample.ms;
                        var pointer=PointerAt(handles[i],report.processId,sample.x,sample.y,display);
                        lane.pointerAtSave=pointer!=IntPtr.Zero;
                        if(lane.pointerAtSave)pointers.Add(pointer);
                        lane.visibleInk=Ink(handles[i],report.processId);
                    }else report.failures.Add("Unknown companion event");
                }
                int remaining=Math.Max(0,timeout*1000-(int)timer.ElapsedMilliseconds);
                if(!proc.WaitForExit(remaining))report.failures.Add("Timed out");
                if(proc.HasExited && errors.Wait(250)&&errors.Result.Length!=0)report.failures.Add("Companion reported an error");
            }finally{
                SetThreadDpiAwarenessContext(old);
                if(!proc.HasExited){proc.Kill();proc.WaitForExit(2000);}
            }
            report.exitCode=proc.ExitCode;
        }
        report.uniqueEditors=editors.Count;report.uniquePointers=pointers.Count;
        report.singleForm=root!=IntPtr.Zero && editors.Count==count &&
            !report.failures.Contains("Editors do not share one notes form") && !report.failures.Contains("Invalid editor parent");
        if(!report.singleForm)report.failures.Add("Expected distinct RichEdit controls on one notes form");
        if(pointers.Count!=count)report.failures.Add("Each Save target must have a different visible click-through pointer");
        if(report.exitCode!=0)report.failures.Add("Companion exit code "+report.exitCode);
        double latestStart=0,earliestSave=Double.MaxValue;
        for(int i=0;i<count;i++){
            var lane=report.agents[i];var file=Path.Combine(dir,"Agent-"+(i+1)+".txt");
            if(File.Exists(file)){
                var bytes=File.ReadAllBytes(file);
                lane.actual=Digest(bytes);
                lane.bytesMatch=lane.expected==lane.actual && bytes.Length==lane.byteLength && utf.GetString(bytes)==bodies[i];
            }
            if(!lane.pointerAtSave||!lane.bytesMatch||!lane.editorExposed||!lane.controlMatches||!lane.visibleInk||lane.saved<0)
                report.failures.Add("Agent "+(i+1)+" failed visibility, event or saved-text checks");
            latestStart=Math.Max(latestStart,lane.firstInsert);earliestSave=Math.Min(earliestSave,lane.saved);
        }
        report.overlap=count>1 && latestStart>=0 && earliestSave>0 && latestStart<earliestSave;
        if(count>1&&!report.overlap)report.failures.Add("No common interval between first insert and save");
        report.passed=report.failures.Count==0;
        return report;
    }
}
'@
}
$report = [SwarmWindowsNotesProbe]::Run($binary, $runDir, $Count, $TimeoutSeconds, $DisplayId)
$report | Add-Member -NotePropertyName companionSha256 -NotePropertyValue ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant())
$evidence = Join-Path $runDir 'report.json'
$report | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath $evidence -Encoding UTF8
$report.agents | Format-Table agent,role,inserts,controlMatches,visibleInk,pointerAtSave,bytesMatch -AutoSize
Write-Output ("Report {0} | exit {1} | events {2} | overlap {3} | passed {4}" -f $evidence,$report.exitCode,$report.events.Count,$report.overlap,$report.passed)
if (-not $report.passed) { throw ($report.failures -join ' / ') }
