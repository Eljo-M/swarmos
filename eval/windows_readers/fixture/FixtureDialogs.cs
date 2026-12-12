// SPDX-License-Identifier: MIT
// TEST ONLY. The generated executable can approve exactly two literal
// fixture confirmations belonging to the pinned lab subject and no others.
using System;
using System.Diagnostics;
using System.IO;
using System.Security.Cryptography;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
public static class SwarmFixtureWindow {
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr h);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int width,int height,uint flags);
    [StructLayout(LayoutKind.Sequential)] struct Rect {public int Left,Top,Right,Bottom;}
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rect r);
    delegate bool Visit(IntPtr h, IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumThreadWindows(uint t, Visit f, IntPtr d);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr h, Visit f, IntPtr d);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr h, uint cmd);
    [DllImport("user32.dll",EntryPoint="GetWindowLongW")] static extern int GetWindowLong(IntPtr h,int index);
    [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr h);
    [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr h,int id);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr h);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h,StringBuilder b,int n);
    [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",ExactSpelling=true)]
    static extern IntPtr Text(IntPtr h,uint msg,UIntPtr count,StringBuilder s,uint flags,uint time,out UIntPtr n);
    [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",ExactSpelling=true)]
    static extern IntPtr Click(IntPtr h,uint msg,UIntPtr a,IntPtr b,uint flags,uint time,out UIntPtr n);

    static bool Owned(IntPtr h,int pid) {
        uint found;
        return h!=IntPtr.Zero && GetWindowThreadProcessId(h,out found)!=0 && found==(uint)pid;
    }
    static string ClassOf(IntPtr h){
        var b=new StringBuilder(80);
        return GetClassName(h,b,b.Capacity)>0? b.ToString():"";
    }
    static string Value(IntPtr h){
        var b=new StringBuilder(4096);
        UIntPtr n;
        if(Text(h,13,(UIntPtr)4096,b,2,600,out n)==IntPtr.Zero || n.ToUInt64()>=4095)return null;
        return b.ToString().Replace("\r\n","\n");
    }
    static bool Match(IntPtr h,int pid,string title,string message){
        if(!Owned(h,pid) || ClassOf(h)!="#32770" || !IsWindowVisible(h) || !IsWindowEnabled(h))return false;
        IntPtr owner=GetWindow(h,4);
        if(!Owned(owner,pid) || Value(h)!=title)return false;
        int exact=0;
        bool unexpected=false;
        EnumChildWindows(h,delegate(IntPtr c,IntPtr arg){
            if(Owned(c,pid) && GetParent(c)==h && ClassOf(c)=="Static" && IsWindowVisible(c)){
                if((GetWindowLong(c,-16)&31)==3)return true;
                var text=Value(c);
                if(text==message)exact++;
                else if(!String.IsNullOrEmpty(text))unexpected=true;
            }
            return true;
        },IntPtr.Zero);
        return exact==1 && !unexpected;
    }
    static string Digest(string file){
        using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(File.ReadAllBytes(file))).Replace("-","").ToLowerInvariant();
    }
    static int Main(string[] arguments){
        if(!Console.IsOutputRedirected||arguments.Length!=3)return 2;
        int pid=Int32.Parse(arguments[0]);
        var device=arguments[1];
        if(!System.Text.RegularExpressions.Regex.IsMatch(device,@"\A\\\\\.\\DISPLAY[0-9]{1,10}\z"))return 2;
        bool allow=arguments[2]=="--approve-synthetic-only";
        if(!allow&&arguments[2]!="--manual")return 2;
        var root=AppDomain.CurrentDomain.BaseDirectory;
        var exe=Path.Combine(root,"subject","SwarmOS.exe");
        if(Digest(exe)!=TestIdentity.Subject||Digest(Path.Combine(root,"subject","runtime","SwarmActions.exe"))!=TestIdentity.Reader)return 3;
        const string title="SwarmOS · Allow one parallel inspection?";
        string question="Read supported control names, roles and states once on "+device+"?\n\n"+
          "Reader 1   Owned.exe   ·   Atlas Reader Fixture\nReader 2   Owned.exe   ·   Maple Reader Fixture\n";
        const string overlay="\nShow temporary read markers over verified controls and include those screen coordinates in the local record.\n";
        const string tail="\nKeep these windows visible. No clicks, typing, focus requests, screen capture or model calls. Only supported control details and timings are recorded locally. Window titles are omitted. Press Esc to stop.";
        var expected=new[]{title,question+tail,title,question+overlay+tail};
        using(var p=Process.GetProcessById(pid)){
            if(!String.Equals(p.MainModule.FileName,exe,StringComparison.OrdinalIgnoreCase))
                throw new Exception("Executable mismatch.");
            if(SetThreadDpiAwarenessContext(new IntPtr(-4))==IntPtr.Zero)throw new Exception("DPI mismatch.");
            var work=System.Windows.Forms.Screen.PrimaryScreen.WorkingArea;
            if(System.Windows.Forms.Screen.AllScreens.Length!=1||System.Windows.Forms.Screen.PrimaryScreen.DeviceName!=device)return 4;
            int width=Math.Min(work.Width-40,1760),height=Math.Min(work.Height-416,1080);
            var target=p.MainWindowHandle;
            if(p.HasExited||!Owned(target,pid)||!IsWindowVisible(target)||Value(target)!="SwarmOS"
                ||GetWindow(target,4)!=IntPtr.Zero||!SetWindowPos(target,IntPtr.Zero,work.Left+(work.Width-width)/2,work.Top+400,width,height,0x14))
                throw new Exception("No owned SwarmOS lab window.");
            Rect actual;
            if(!GetWindowRect(target,out actual)||actual.Top<work.Top+390||actual.Bottom>work.Bottom||
               actual.Left<work.Left||actual.Right>work.Right)return 5;
            Console.WriteLine("placed-lab");
            if(!allow)return 0;
            for(int i=0;i<expected.Length;i+=2){
                bool approved=false;
                var timer=Stopwatch.StartNew();
                while(!approved && timer.ElapsedMilliseconds<45000){
                    if(p.HasExited)throw new Exception("The fixture process ended.");
                    p.Refresh();
                    IntPtr dialog=IntPtr.Zero;
                    foreach(ProcessThread t in p.Threads){
                        EnumThreadWindows((uint)t.Id,delegate(IntPtr h,IntPtr arg){
                            if(Match(h,pid,expected[i],expected[i+1]))dialog=h;
                            return dialog==IntPtr.Zero;
                        },IntPtr.Zero);
                        if(dialog!=IntPtr.Zero)break;
                    }
                    if(dialog!=IntPtr.Zero && !p.HasExited && Match(dialog,pid,expected[i],expected[i+1])){
                        var yes=GetDlgItem(dialog,6);
                        var no=GetDlgItem(dialog,7);
                        if(!Owned(yes,pid) || !Owned(no,pid) || GetParent(yes)!=dialog || GetParent(no)!=dialog ||
                           ClassOf(yes)!="Button" || ClassOf(no)!="Button" || !IsWindowVisible(yes) || !IsWindowEnabled(yes))
                            throw new Exception("Unexpected dialog controls.");
                        UIntPtr n;
                        // BM_CLICK targets only this PID's exact dialog button.
                        if(Click(yes,0xf5,UIntPtr.Zero,IntPtr.Zero,2,2000,out n)==IntPtr.Zero)
                            throw new Exception("Fixture button did not acknowledge.");
                        approved=true;
                        Console.WriteLine("accepted-fixture-"+(i/2+1));
                    } else Thread.Sleep(60);
                }
                if(!approved)throw new Exception("No matching fixture dialog.");
            }
        }
        return 0;
    }
}
