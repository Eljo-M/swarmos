// SPDX-License-Identifier: MIT
// Only an invisible, application-owned raw provider. No product code,
// model, editor, keyboard/mouse injection, screenshots or physical output.
using System;
using System.Diagnostics;
using System.Windows.Automation;
using System.Windows.Automation.Provider;
using System.Windows.Forms;
using System.Threading;
using System.Runtime.InteropServices;
using System.Reflection;

[ComVisible(true),ClassInterface(ClassInterfaceType.None)]
public sealed class HiddenChoice : NativeWindow, IRawElementProviderSimple, ISelectionItemProvider {
    public int inputMessages, selected, requests;
    public void Start() {
        var p=new CreateParams{ Caption="SwarmOS synthetic hidden choice",
            Style=unchecked((int)0x80000000), ExStyle=0x08000080, Width=1, Height=1 };
        CreateHandle(p); // no WS_VISIBLE or Show
    }
    protected override void WndProc(ref Message m) {
        if(m.Msg==0x3D && m.LParam.ToInt64()==AutomationInteropProvider.RootObjectId) {
            m.Result=AutomationInteropProvider.ReturnRawElementProvider(Handle,m.WParam,m.LParam,this);
            return;
        }
        if(m.Msg==7 || (m.Msg>=0x100&&m.Msg<=0x109) || (m.Msg>=0x200&&m.Msg<=0x20E))
            Interlocked.Increment(ref inputMessages);
        base.WndProc(ref m);
    }
    public ProviderOptions ProviderOptions {get{return ProviderOptions.ServerSideProvider;}}
    public IRawElementProviderSimple HostRawElementProvider {get{return AutomationInteropProvider.HostProviderFromHandle(Handle);}}
    public object GetPatternProvider(int id){return id==10010?this:null;}
    public object GetPropertyValue(int id) {
        if(id==30003)return 50019;
        if(id==30005)return "Overview";
        if(id==30010)return true;
        if(id==30022)return true;
        return null;
    }
    public IRawElementProviderSimple SelectionContainer {get{return null;}}
    public bool IsSelected {get{return Volatile.Read(ref selected)==1;}}
    public void AddToSelection(){throw new InvalidOperationException();}
    public void RemoveFromSelection(){throw new InvalidOperationException();}
    public void Select() {
        if(Interlocked.Increment(ref requests)!=1)throw new InvalidOperationException();
        Interlocked.Exchange(ref selected,1);
    }
}
static class Regression {
    [DllImport("user32.dll")]static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")]static extern int GetWindowThreadProcessId(IntPtr w,out int pid);
    [DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr w);
    [ComImport,Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Client {
        void _VtblGap1_3();
        void ElementFromHandle(IntPtr hwnd,out Element target);
        void _VtblGap2_51();
        void GetAutoSetFocus(out int enabled);
        void PutAutoSetFocus(int enabled);
    }
    [ComImport,Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Element {
        void _VtblGap1_13();
        void GetCurrentPattern(int id,[MarshalAs(UnmanagedType.IUnknown)]out object pattern);
        void _VtblGap2_3();
        void GetProcessId(out int id);
    }
    [ComImport,Guid("a8efa66a-0fda-421a-9194-38021f3578ea"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface Item { void Select(); void _VtblGap1_2(); void GetSelected(out int state); }
    static void Check(bool ok,string message){if(!ok)throw new InvalidOperationException(message);}
    static int Provider() {
        var choice=new HiddenChoice();
        var quit=new ManualResetEvent(false);
        var reader=new Thread(delegate(){Console.ReadLine();quit.Set();});
        reader.IsBackground=true;
        var timer=new System.Windows.Forms.Timer {Interval=25};
        timer.Tick+=delegate{
            if(quit.WaitOne(0)){
                timer.Stop();Application.ExitThread();
            }
        };
        choice.Start();
        Check(!IsWindowVisible(choice.Handle),"visibility");
        Console.WriteLine(choice.Handle.ToInt64());Console.Out.Flush();
        reader.Start();timer.Start();Application.Run();
        choice.DestroyHandle();
        Console.WriteLine("selected="+choice.selected+" calls="+choice.requests+" input="+choice.inputMessages);
        return 0;
    }
    static Item Read(Client client,IntPtr hwnd,int expected) {
        int pid;
        Check(GetWindowThreadProcessId(hwnd,out pid)!=0&&pid==expected&&!IsWindowVisible(hwnd),"wrong process");
        Element target;client.ElementFromHandle(hwnd,out target);
        target.GetProcessId(out pid);Check(pid==expected,"wrong provider");
        object pattern;target.GetCurrentPattern(10010,out pattern);
        Check(pattern is Item,"no selection pattern");
        return (Item)pattern;
    }
    static int ClientCheck(){
        Check(Marshal.GetComSlotForMethodInfo(typeof(Client).GetMethod("ElementFromHandle"))==6&&
              Marshal.GetComSlotForMethodInfo(typeof(Client).GetMethod("PutAutoSetFocus"))==59&&
              Marshal.GetComSlotForMethodInfo(typeof(Element).GetMethod("GetCurrentPattern"))==16&&
              Marshal.GetComSlotForMethodInfo(typeof(Element).GetMethod("GetProcessId"))==20&&
              Marshal.GetComSlotForMethodInfo(typeof(Item).GetMethod("GetSelected"))==6,"invalid dispatch slots");
        var start=new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,"--provider"){
            UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true
        };
        var fg=GetForegroundWindow();
        using(var child=Process.Start(start)) {
            try{
                var hwnd=new IntPtr(long.Parse(child.StandardOutput.ReadLine()));
                var client=(Client)Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("e22ad333-b25f-460c-83d0-0581107395c9"),true));
                client.PutAutoSetFocus(0);int enabled;client.GetAutoSetFocus(out enabled);Check(enabled==0,"autofocus");
                var item=Read(client,hwnd,child.Id);
                int value;item.GetSelected(out value);Check(value==0,"wrong initial state");
                Check(GetForegroundWindow()==fg,"foreground changed before");
                item.Select();
                Read(client,hwnd,child.Id).GetSelected(out value);Check(value!=0,"selection missing");
                Check(GetForegroundWindow()==fg&&!IsWindowVisible(hwnd),"foreground changed after");
            }finally{
                child.StandardInput.Close();
                Check(child.WaitForExit(3000)&&child.ExitCode==0,"child cleanup");
            }
            string output=child.StandardOutput.ReadToEnd().Trim();
            Check(output=="selected=1 calls=1 input=0","invalid readback "+output);
            Console.WriteLine("PASS synthetic SelectionItem "+output+" visible=0 foreground_stable=1");
        }
        return 0;
    }
    [MTAThread]static int Main(string[] args){
        var timeout=new Thread(delegate(){Thread.Sleep(12000);Environment.Exit(88);});
        timeout.IsBackground=true;timeout.Start();
        try {
            if(args.Length==0)return ClientCheck();
            if(args.Length==1&&args[0]=="--provider"&&Console.IsInputRedirected&&Console.IsOutputRedirected)return Provider();
            return 2;
        }catch(Exception e){Console.Error.WriteLine(e.GetType().Name+" "+e.Message);return 1;}
    }
}
