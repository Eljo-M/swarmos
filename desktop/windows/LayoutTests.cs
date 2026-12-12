// SPDX-License-Identifier: MIT
// No UI by default. --owned creates only short-lived test children and
// inspects their exact HWNDs. It never enumerates, activates or closes apps.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;

static class LayoutTests {
    static readonly BindingFlags Static = BindingFlags.Static|BindingFlags.NonPublic|BindingFlags.Public;
    static Type access,window;
    static void Assert(bool ok){
        if(!ok)throw new InvalidOperationException("Layout check failed");
    }
    static object Call(string name,params object[] values){
        return access.GetMethod(name,Static).Invoke(null,values);
    }
    static void Refuses(Action action){
        try{action();}
        catch(TargetInvocationException e){
            if(e.InnerException.GetType().Name=="Refusal")return;
            throw;
        }
        throw new InvalidOperationException("Expected refusal");
    }
    static Rectangle[] Tiles(Rectangle work,int dpi,int count){
        return (Rectangle[])Call("Tiles",work,dpi,count);
    }
    static void Arithmetic(){
        foreach(int dpi in new[]{96,120,144,192})
        foreach(int count in new[]{2,3,4})
        foreach(var work in new[]{new Rectangle(-2374,-450,2320,1260),new Rectangle(800,-1723,1540,1643)}){
            var rectangles=Tiles(work,dpi,count);
            Assert(rectangles.Length==count);
            for(int i=0;i<count;i++){
                var r=rectangles[i];
                Assert(work.Contains(r)&&r.Width>=320*dpi/96&&r.Height>=200*dpi/96);
                Assert((bool)Call("InWorkArea",r,work));
                Assert((Rectangle)Call("Previous",Call("RectangleText",r))==r);
                for(int j=0;j<i;j++)Assert(!rectangles[j].IntersectsWith(r));
            }
        }
        var area=new Rectangle(-800,-200,800,600);
        foreach(int n in new[]{0,1,5})Refuses(()=>Tiles(area,96,n));
        Refuses(()=>Tiles(area,192,4));
        Refuses(()=>Call("Previous","-0,2,400,300"));
        Assert(!(bool)Call("InWorkArea",new Rectangle(Int32.MaxValue,0,400,200),area));
        const int normal=0x10cf0000;
        Assert((bool)Call("StandardFrame",normal,0));
        foreach(int flag in new[]{0x40000000,0x20000000,0x08000000,0x01000000})
            Assert(!(bool)Call("StandardFrame",normal|flag,0));
        foreach(int bit in new[]{8,32,128,0x80000,0x08000000})
            Assert(!(bool)Call("StandardFrame",normal,bit));
        Assert(!(bool)Call("StandardFrame",normal&~0x40000,0));
        Console.WriteLine("PASS 24 physical layouts, negative coordinates, scaling and eligibility guards.");
    }

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr dpi);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowEx(
        uint ex,string cls,string title,uint style,int x,int y,int w,int h,IntPtr parent,IntPtr menu,IntPtr module,IntPtr parameter);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr w);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr w,IntPtr after,int x,int y,int width,int height,uint flags);
    [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd,out int pid);
    [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Input input);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Edges bounds);
    [StructLayout(LayoutKind.Sequential)] struct Input {public int size;public uint tick;}
    [StructLayout(LayoutKind.Sequential)] struct Edges {public int x,y,right,bottom;}
    static uint Last(){
        var input=new Input{size=Marshal.SizeOf(typeof(Input))};
        Assert(GetLastInputInfo(ref input));return input.tick;
    }
    static Rectangle Rect(IntPtr h){
        Edges e;Assert(GetWindowRect(h,out e));
        return Rectangle.FromLTRB(e.x,e.y,e.right,e.bottom);
    }
    static string Caption(string nonce,int slot){return "Layout sample "+nonce+" "+slot;}
    static volatile bool closing;
    static void Child(string nonce,int slot){
        Assert(Console.IsInputRedirected&&Console.IsOutputRedirected&&Regex.IsMatch(nonce,@"\A[a-p]{32}\z")&&slot>=0&&slot<4);
        var work=Screen.PrimaryScreen.WorkingArea;
        Assert(work.Width>=720&&work.Height>=500);
        int x=work.X+16+slot*31,y=work.Y+18+slot*26;
        var h=CreateWindowEx(0,"STATIC",Caption(nonce,slot),0x00cf0000,x,y,430,240,
            IntPtr.Zero,IntPtr.Zero,IntPtr.Zero,IntPtr.Zero);
        Assert(h!=IntPtr.Zero);
        try{
            // Behind every existing window, never activated.
            Assert(SetWindowPos(h,new IntPtr(1),x,y,430,240,0x10|0x40|0x200));
            var stop=new Thread(delegate(){try{Console.ReadLine();}finally{closing=true;}});
            stop.IsBackground=true;stop.Start();
            Application.DoEvents();
            Console.WriteLine(h.ToInt64());Console.Out.Flush();
            var clock=Stopwatch.StartNew();
            while(!closing&&clock.ElapsedMilliseconds<12000){Application.DoEvents();Thread.Sleep(5);}
        }finally{DestroyWindow(h);}
    }
    static void Owned(Assembly host,int n){
        Assert(n>=2&&n<=4);
        Type display=host.GetType("DisplayTarget",true);
        string screen=Screen.PrimaryScreen.DeviceName;
        var original=Console.In;
        Console.SetIn(new StringReader(screen+"\n"));
        object selected;
        try{selected=display.GetMethod("Select",Static).Invoke(null,new object[]{true});}
        finally{Console.SetIn(original);}
        var area=(Rectangle)display.GetField("Work").GetValue(selected);
        var dpi=(int)display.GetField("Dpi").GetValue(selected);
        var tiles=Tiles(area,dpi,n);
        var path=Assembly.GetExecutingAssembly().Location;
        Assert(String.Equals(Path.GetFileName(path),"LayoutTests.exe",StringComparison.OrdinalIgnoreCase));
        string nonce=new string(Guid.NewGuid().ToByteArray().SelectMany(b=>new[]{(char)('a'+b/16),(char)('a'+b%16)}).ToArray());
        var children=new Process[n];
        var handles=new IntPtr[n];
        var prior=new Rectangle[n];
        var foreground=GetForegroundWindow();
        Assert(foreground!=IntPtr.Zero);
        uint last=Last();
        try{
            for(int i=0;i<n;i++){
                children[i]=Process.Start(new ProcessStartInfo(path,"--child "+nonce+" "+i){
                    UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,
                    RedirectStandardOutput=true,RedirectStandardError=true
                });
            }
            for(int i=0;i<n;i++){
                var read=children[i].StandardOutput.ReadLineAsync();
                Assert(read.Wait(4000));
                handles[i]=new IntPtr(Int64.Parse(read.Result,CultureInfo.InvariantCulture));
            }
            Func<Array> confirm=delegate(){
                var targets=Array.CreateInstance(window,n);
                for(int i=0;i<n;i++){
                    var child=children[i];
                    int owner;
                    Assert(!child.HasExited&&String.Equals(child.MainModule.FileName,path,StringComparison.OrdinalIgnoreCase));
                    Assert(GetWindowThreadProcessId(handles[i],out owner)!=0&&owner==child.Id);
                    var target=window.GetMethod("Describe",Static).Invoke(null,new object[]{handles[i]});
                    Assert((string)window.GetField("FullTitle").GetValue(target)==Caption(nonce,i));
                    Assert((int)window.GetField("PidValue").GetValue(target)==owner);
                    Assert((long)window.GetField("Ticks").GetValue(target)==child.StartTime.ToUniversalTime().Ticks);
                    Call("Eligible",target);
                    targets.SetValue(target,i);
                }
                Assert(GetForegroundWindow()==foreground&&Last()==last);
                return targets;
            };
            var before=confirm();
            for(int i=0;i<n;i++){
                // Production trust MUST exclude the unsigned test binary.
                Refuses(()=>Call("SignedApp",before.GetValue(i)));
                prior[i]=Rect(handles[i]);
                Assert(area.Contains(prior[i])&&prior[i]!=tiles[i]);
            }
            before=confirm();
            Call("ApplyTiles",before,tiles,foreground);
            var tiled=confirm();
            for(int i=0;i<n;i++){
                Assert(Rect(handles[i])==tiles[i]);
                Assert((string)window.GetField("Id").GetValue(tiled.GetValue(i))==
                    (string)Call("Repositioned",before.GetValue(i),tiles[i]));
                Assert((string)window.GetField("Id").GetValue(before.GetValue(i))==
                    (string)Call("Repositioned",tiled.GetValue(i),prior[i]));
            }
            tiled=confirm();
            Call("ApplyTiles",tiled,prior,foreground);
            confirm();
            for(int i=0;i<n;i++)Assert(Rect(handles[i])==prior[i]);
            Console.WriteLine("PASS {0} owned windows. Unsigned refusal, placement, inverse and foreground readbacks.",n);
        }finally{
            foreach(var p in children)if(p!=null){
                p.StandardInput.Close();
                Assert(p.WaitForExit(3000)&&p.ExitCode==0);
                p.Dispose();
            }
        }
    }
    [STAThread]
    static int Main(string[] args){
        try{
            if(args.Length==3&&args[0]=="--child"){
                Assert(SetProcessDpiAwarenessContext(new IntPtr(-4)));
                Child(args[1],int.Parse(args[2]));return 0;
            }
            Assert(args.Length==1||(args.Length==3&&args[1]=="--owned"));
            var host=Assembly.LoadFrom(args[0]);
            access=host.GetType("Host+Access",true);
            window=host.GetType("Host+Access+Window",true);
            Arithmetic();
            if(args.Length==3){
                Assert(SetProcessDpiAwarenessContext(new IntPtr(-4)));
                Owned(host,int.Parse(args[2]));
            }
            return 0;
        }catch(Exception e){
            Console.Error.WriteLine(e.GetBaseException().GetType().Name);
            Console.Error.WriteLine(e.GetBaseException().StackTrace);
            return 1;
        }
    }
}
