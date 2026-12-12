// SPDX-License-Identifier: MIT
// Pass the companion path for headless policy tests. --fixture creates only
// our own interactive Windows Forms app. If necessary activate it manually.
// --inactive checks that an untouched inactive fixture cannot receive input.
// This harness never calls the desktop enumerator and never installs trust.
using System;
using System.Collections;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Forms;
using System.Text;

static class AccessTests {
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr mode);
    static Type access;
    static object Call(object o,string name,params object[] args){
        return (o as Type??o.GetType()).GetMethod(name,BindingFlags.Public|BindingFlags.NonPublic|BindingFlags.Static|BindingFlags.Instance).Invoke(o is Type?null:o,args);
    }
    static void Check(bool ok,string label){if(!ok)throw new InvalidDataException(label);}
    static void Headless(){
        var client=access.GetNestedType("Client",BindingFlags.NonPublic);
        var element=access.GetNestedType("NativeElement",BindingFlags.NonPublic);
        Check(Marshal.GetComSlotForMethodInfo(client.GetMethod("ElementFromPoint"))==7&&
              Marshal.GetComSlotForMethodInfo(client.GetMethod("GetAutoSetFocus"))==58&&
              Marshal.GetComSlotForMethodInfo(client.GetMethod("PutAutoSetFocus"))==59&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetRuntimeId"))==4&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetCurrentPattern"))==16&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetProcessId"))==20,"COM slots");
        Check(Call(access,"BackgroundClient")!=null,"cannot turn off automatic focus");
        foreach(var role in new[]{"Edit","TabItem","TreeItem","Group","Button","CheckBox","RadioButton"})
            foreach(var label in new[]{"Send","Delete","Share","Open","Run","Publish","Save","Buy","My password","Enter command","Security","Show details\n","Zoom in and send"})
                Check(Call(access,"Allowed",role,label)==null,"unsafe action accepted");
        foreach(var item in new[]{"Button:Show details","CheckBox:Show preview","TabItem:Overview","Group:Details","Edit:Notes","RadioButton:Layout","TreeItem:Preview"})
            Check(Call(access,"Allowed",item.Split(':')[0],item.Split(':')[1])!=null,"view operation missing");
        foreach(var text in new[]{"","abc.example","C:\\temp","note\n","x@a","unsafe;","=2+2","/run","123456","  note","-abc","Password","git://url",new string('a',513)})
            Check(!(bool)Call(access,"Plain",text),"unsafe input");
        const string draft="Review notes 42, 東京.";
        Check((string)Call(access,"Body","write",Convert.ToBase64String(Encoding.UTF8.GetBytes(draft)))==draft,"literal roundtrip");
        foreach(var line in new[]{"password","bank","confidential","https://example","person@example","medical","C:\\temp","private data"})
            Check((string)Call(access,"Title",line)=="","sensitive title");
        Check(!(bool)Call(access,"Trusted",Assembly.GetExecutingAssembly().Location),"unsigned fixture was trusted");
        Check((bool)Call(access,"SignedPackage","Store",false,false,false),"Store package");
        foreach(var bad in new[]{"Developer","Unsigned","None","Enterprise","Unknown"})
            Check(!(bool)Call(access,"SignedPackage",bad,false,false,false),"unsupported signature");
        foreach(var bits in new[]{1,2,4})
            Check(!(bool)Call(access,"SignedPackage","Store",bits==1,bits==2,bits==4),"unsupported mode");
        Check(Call(access,"Registration","FakeCalculatorApp.exe")==null,"package alias");
        Console.WriteLine("PASS positive control grammar, 98 hostile combinations, text and title guards, offline unsigned refusal.");
    }
    // Explicit --packages is metadata-only. It expects these three optional
    // Windows packages to be installed. Does not launch or automate them.
    static void Packages(){
        foreach(var image in new[]{"CalculatorApp.exe","Time.exe","mspaint.exe"}){
            object package=Call(access,"Registration",image);
            Check(package!=null,"No trusted registration for "+image);
            string family=Field(package,"FamilyName"),full=Field(package,"FullName"),path=Field(package,"Location");
            Check((bool)Call(package,"Match",family,full,path),"registered package refused");
            Check(!(bool)Call(package,"Match",family+".test",full,path),"wrong family");
            Check(!(bool)Call(package,"Match",family,full+"0",path),"wrong version");
            Check(!(bool)Call(package,"Match",family,full,path+".bak"),"renamed file");
            Check(!(bool)Call(package,"Match",family,full,Path.Combine(Path.GetTempPath(),image)),"different directory");
            Console.WriteLine("PASS "+image+" OS registration and four conflicting identity refusals.");
        }
    }
    sealed class InactivePanel:Form{
        protected override bool ShowWithoutActivation{get{return true;}}
        protected override CreateParams CreateParams{get{var p=base.CreateParams;p.ExStyle|=0x08000000;return p;}}
    }
    static int Child(bool inactive){
        Application.EnableVisualStyles();
        int forbidden=0;
        using(var f=inactive?(Form)new InactivePanel():new Form()){
            f.Text="Native test fixture";
            f.Size=new Size(410,332);f.StartPosition=FormStartPosition.Manual;
            f.Location=new Point(Screen.PrimaryScreen.WorkingArea.Left+45,Screen.PrimaryScreen.WorkingArea.Top+45);
            var toggle=new CheckBox{Text="Show grid",AccessibleName="Show grid",Bounds=new Rectangle(18,15,200,36)};
            var button=new Button{Text="Show details",AccessibleName="Show details",Bounds=new Rectangle(18,56,180,36)};
            button.Click+=delegate{button.Text=button.AccessibleName="Hide details";};
            var edit=new TextBox{AccessibleName="Notes",Bounds=new Rectangle(18,105,280,34)};
            var denied=new Button{Text="Delete",AccessibleName="Delete",Bounds=new Rectangle(18,143,125,34)};
            denied.Click+=delegate{forbidden++;};
            var password=new TextBox{AccessibleName="Description",UseSystemPasswordChar=true,Bounds=new Rectangle(18,190,280,34)};
            var existing=new TextBox{AccessibleName="Draft",Text="untouched",Bounds=new Rectangle(18,232,280,34)};
            f.Controls.AddRange(new System.Windows.Forms.Control[]{toggle,button,edit,denied,password,existing});
            var timer=new System.Windows.Forms.Timer{Interval=22000};timer.Tick+=delegate{f.Close();};timer.Start();
            f.Shown+=delegate{
                Console.WriteLine(f.Handle.ToInt64());Console.Out.Flush();
                var shutdown=new Thread(delegate(){
                    try{
                        Console.ReadLine();
                        if(!f.IsDisposed)f.BeginInvoke((Action)(()=>f.Close()));
                    }catch{}
                });shutdown.IsBackground=true;shutdown.Start();
            };
            f.FormClosing+=delegate{
                Console.WriteLine("toggle="+toggle.Checked+" button="+(button.Text=="Hide details")+" note="+(edit.Text=="Fixture text 42")+" protected="+(forbidden==0&&password.Text==""&&existing.Text=="untouched"));
            };
            Application.Run(f);
            return 0;
        }
    }
    static string Field(object o,string name){return (string)o.GetType().GetField(name).GetValue(o);}
    static object[] Inspect(object target){
        var scan=Activator.CreateInstance(access.GetNestedType("Scan",BindingFlags.NonPublic),new object[]{target});
        return ((IEnumerable)Call(scan,"Read")).Cast<object>().ToArray();
    }
    static void Live(bool inactive){
        var foreground=GetForegroundWindow();
        Check(foreground!=IntPtr.Zero,"no foreground");
        Call(access.Assembly.GetType("DisplayTarget"),"Select",false);
        var start=new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,inactive?"--child-inactive":"--child"){
            UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true
        };
        using(var child=Process.Start(start)){
            try{
                long handle;
                Check(Int64.TryParse(child.StandardOutput.ReadLine(),out handle),"fixture startup");
                Thread.Sleep(320);
                if(inactive)Check(GetForegroundWindow()==foreground,"foreground changed, no action");
                object target=Call(access.GetNestedType("Window",BindingFlags.NonPublic),"Describe",new IntPtr(handle));
                Check((int)target.GetType().GetField("PidValue").GetValue(target)==child.Id,"unexpected owner");
                if(inactive){
                    bool denied=false;
                    try{Call(access,"Handoff",target);}
                    catch(TargetInvocationException ex){
                        denied=(int)ex.InnerException.GetType().GetField("Code").GetValue(ex.InnerException)==10;
                    }
                    Check(denied&&GetForegroundWindow()==foreground,"expected inactive refusal");
                    return;
                }
                Call(access,"Handoff",target);
                foreground=new IntPtr(handle);
                // Exercise pattern code directly against our own known unsigned
                // fixture. No production exception, signer or enumerator change.
                var controls=Inspect(target);
                Console.WriteLine("Offered: "+String.Join(", ",controls.Select(x=>Field(x,"Action")+" "+Field(x,"Label"))));
                Check(!controls.Any(c=>new[]{"Description","Draft","Delete"}.Contains(Field(c,"Label"))),"protected control offered");
                int changed=0;
                foreach(string action in new[]{"toggle","invoke","write"}){
                    var c=Inspect(target).SingleOrDefault(i=>Field(i,"Action")==action);
                    Check(c!=null,"missing "+action);
                    Check(GetForegroundWindow()==foreground,"foreground changed");
                    string result;
                    try{result=(string)Call(c,"Act",target,action=="write"?"Fixture text 42":"");}
                    finally{Console.WriteLine("same foreground="+(GetForegroundWindow()==foreground)+" fixture foreground="+(GetForegroundWindow().ToInt64()==handle));}
                    Check(result.Contains("\"observed\":"),"no observed change");
                    Console.WriteLine(result);changed++;
                    if(action=="toggle"){
                        bool blocked=false;
                        try{Call(c,"Act",target,"");}catch(TargetInvocationException){blocked=true;}
                        Check(blocked,"stale toggle accepted");
                    }
                }
                Check(changed==3&&GetForegroundWindow()==foreground,"no real patterns verified");
            }finally{
                child.StandardInput.Close();
                Check(child.WaitForExit(5000),"fixture not closed");
                string answer=child.StandardOutput.ReadToEnd();
                Console.WriteLine(answer);
                Check(child.ExitCode==0&&answer.Contains("protected=True"),"sentinels");
                if(inactive)Check(answer.Contains("toggle=False button=False note=False"),"unapproved change");
            }
        }
    }
    [STAThread] static int Main(string[] args){
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        if(args.Length==1&&(args[0]=="--child"||args[0]=="--child-inactive"))return Child(args[0]=="--child-inactive");
        try{
            access=Assembly.Load(File.ReadAllBytes(args[0])).GetType("Host+Access",true);
            Headless();
            if(args.Length==2&&(args[1]=="--fixture"||args[1]=="--inactive"||args[1]=="--packages")){
                Exception error=null;
                var worker=new Thread(delegate(){try{if(args[1]=="--packages")Packages();else Live(args[1]=="--inactive");}catch(Exception e){error=e;}});
                worker.SetApartmentState(ApartmentState.MTA);
                worker.Start();worker.Join();if(error!=null)throw error;
                if(args[1]!="--packages")Console.WriteLine("PASS own-process fixture and untouched foreground.");
            }
            return 0;
        }catch(Exception e){
            Console.Error.WriteLine(e.ToString());
            var field=e.GetBaseException().GetType().GetField("Code");
            if(field!=null)Console.Error.WriteLine("refusal="+field.GetValue(e.GetBaseException()));
            return 1;
        }
    }
}
