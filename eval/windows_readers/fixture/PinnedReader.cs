// SPDX-License-Identifier: MIT
// TEST ONLY. No desktop enumeration, actions, remote requests or captures.
// No credentials or signing exceptions. Calls the unmodified release
// observer against the two exact pre-pinned synthetic child windows only.
using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Threading;
using System.Text;
static class PinnedReader {
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    static Assembly lib;
    static object Call(object o,string name,params object[] args){
        return (o as Type??o.GetType()).GetMethod(name,BindingFlags.Public|BindingFlags.NonPublic|BindingFlags.Static|BindingFlags.Instance).Invoke(o is Type?null:o,args);
    }
    static void Need(bool b){if(!b)throw new InvalidDataException();}
    static byte[] Pin(string path,string sha){
        var bytes=File.ReadAllBytes(path);
        using(var algo=SHA256.Create())Need(BitConverter.ToString(algo.ComputeHash(bytes)).Replace("-","").ToLowerInvariant()==sha);
        return bytes;
    }
    static int Read(string mode,string root){
        var access=lib.GetType("Host+Access",true);
        var win=access.GetNestedType("Window",BindingFlags.NonPublic);
        bool observe=mode=="access-observe";
        string id=observe?Console.ReadLine():null;
        string slot=observe?Console.ReadLine():null;
        string enabled=observe?Console.ReadLine():null;
        Need(!observe||((slot=="0"||slot=="1")&&(enabled=="0"||enabled=="1")&&id!=null&&id.Length==64));
        Need(!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")));
        Call(lib.GetType("DisplayTarget",true),"Select",true);
        var cancel=new Thread(delegate(){try{if(Console.ReadLine()!=null)Environment.Exit(5);}catch{Environment.Exit(5);}});
        cancel.IsBackground=true;cancel.Start();
        string fixture=Path.Combine(root,"Owned.exe");
        Need(!(bool)Call(access,"Trusted",fixture)); // test-only unsigned fixture is denied by production trust.
        var lines=File.ReadAllLines(Path.Combine(root,"owned.lease"));
        Need(lines.Length==2&&lines[0]!=lines[1]);
        string[] selected=new string[2];object[] windows=new object[2];int last=0;
        for(int i=0;i<2;i++){
            string[] lease=lines[i].Split('|');Need(lease.Length==3);
            var handle=new IntPtr(Int64.Parse(lease[0]));int pid;
            Need(GetWindowThreadProcessId(handle,out pid)>0&&pid==Int32.Parse(lease[1])&&pid!=last);last=pid;
            using(var process=Process.GetProcessById(pid)){
                Need(String.Equals(fixture,process.MainModule.FileName,StringComparison.OrdinalIgnoreCase));
                Need(process.StartTime.ToUniversalTime().Ticks==Int64.Parse(lease[2]));
            }
            Pin(fixture,FixtureHashes.Owned);
            object w=Call(win,"Describe",handle);
            Need((string)win.GetField("FullTitle").GetValue(w)==(i==0?"Atlas Reader Fixture":"Maple Reader Fixture"));
            Need((int)win.GetField("PidValue").GetValue(w)==pid);
            Need((long)win.GetField("Ticks").GetValue(w)==Int64.Parse(lease[2]));
            windows[i]=w;selected[i]=(string)win.GetField("Id").GetValue(w);
        }
        if(!observe)Console.WriteLine("["+String.Join(",",windows.Select(w=>(string)Call(w,"Json")))+"]");
        else{
            int index=Array.IndexOf(selected,id);
            if(index<0)return 12;
            Console.WriteLine((string)Call(access,"Observe",windows[index],Int32.Parse(slot),enabled=="1"));
        }
        Console.Out.Flush();
        return 0;
    }
    [STAThread] static int Main(string[] args){
        if(!Console.IsInputRedirected||!Console.IsOutputRedirected||!SetProcessDpiAwarenessContext(new IntPtr(-4)))return 2;
        string root=FixtureHashes.Root;
        lib=Assembly.Load(Pin(Path.Combine(root,"runtime","SwarmActions.exe"),FixtureHashes.Release));
        if(args.Length==1&&args[0]=="displays")return (int)Call(lib.GetType("DisplayTarget",true),"Inventory");
        if(args.Length!=2||args[1]!="--display"||(args[0]!="access-list"&&args[0]!="access-observe"))return 2;
        var timer=new Thread(delegate(){var t=Stopwatch.StartNew();for(;;){
            if(GetAsyncKeyState(27)<0)Environment.Exit(5);
            if(t.ElapsedMilliseconds>14500)Environment.Exit(15);Thread.Sleep(12);
        }});timer.IsBackground=true;timer.Start();
        int code=6;
        var worker=new Thread(delegate(){
            try{Console.OutputEncoding=new UTF8Encoding(false);code=Read(args[0],root);}
            catch(Exception e){
                code=6;
                for(;e!=null;e=e.InnerException){
                   Console.Error.WriteLine(e.GetType().Name+" in "+String.Join("<",new StackTrace(e).GetFrames().Select(f=>f.GetMethod().Name)));
                }
            }
        });
        worker.SetApartmentState(ApartmentState.MTA);worker.Start();worker.Join();return code;
    }
}
