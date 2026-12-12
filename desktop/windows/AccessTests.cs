// SPDX-License-Identifier: MIT
// Pass the companion path for headless policy tests. --fixture creates only
// our own interactive Windows Forms app. If necessary activate it manually.
// --inactive checks that an untouched inactive fixture cannot receive input.
// --propose checks only read-only UIA discovery on a non-activating fixture.
// --observe paints measured reader targets on the same inactive fixture.
// --readers compares captured native clock intervals on two owned windows.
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
    static int[] Coverage(Rectangle area,Point[] points,string[] kinds){
        return (int[])Call(access,"ReaderCoverage",area,points,kinds);
    }
    static void MarkerGeometry(){
        var view=new Rectangle(-1300,-300,1000,600);
        var points=new[]{
            new Point(-1250,-275),new Point(-1225,-275),new Point(-1200,-275),
            new Point(-1175,-275),new Point(-1150,-275),new Point(-1125,-275),
            new Point(-800,0),new Point(-825,-8),new Point(-380,190),
            new Point(-800,0),new Point(-300,0),new Point(-800,300)
        };
        string[] roles=points.Select((p,i)=>i==6?"Edit":i==7?"CheckBox":"Button").ToArray();
        var order=Coverage(view,points,roles);
        Check(order.Length==6&&order[0]==6&&order[1]==0&&order[2]==8&&order[3]==7,"control diversity");
        Check(order.All(i=>view.Contains(points[i]))&&order.Select(i=>points[i]).Distinct().Count()==order.Length,
            "out-of-window or repeated point");
        var mirrored=points.Select(p=>new Point(-p.X,p.Y)).ToArray();
        var right=new Rectangle(300,-300,1000,600);
        var second=Coverage(right,mirrored,roles);
        Check(mirrored[second[1]].X>mirrored[second[0]].X&&points[order[1]].X<points[order[0]].X,"different layouts");
        Check(order.SequenceEqual(Coverage(view,points,roles)),"unstable reader order");
        Check(Coverage(view,points,points.Select(_=>"Button").ToArray())[0]==6,"centered body control overlooked");
        Check(Coverage(view,new Point[0],new string[0]).Length==0,"empty display");
        Check(Coverage(view,Enumerable.Repeat(points[6],64).ToArray(),Enumerable.Repeat("Edit",64).ToArray()).Length==1,"coincident controls");
        var motion=access.Assembly.GetType("PointerMotion",true);
        int seen=0;
        Func<Point,bool> visible=p=>{seen++;return p.X!=-700;};
        foreach(int x in new[]{-800,-700,-600,-300}){
            bool ok=(bool)Call(motion,"ObserverVisible",view,new Point(x,0),visible);
            Check(ok==(x==-800||x==-600),"occluded intermediate pixel accepted");
        }
        Check(seen==3,"tested a point outside the approved window");
        var quick=(int)Call(motion,"Duration",446.0,1024,200,true);
        var review=(int)Call(motion,"Duration",446.0,1024,460,true);
        Check(quick==200&&review==460&&(int)Call(motion,"Duration",446.0,1024,460,false)==0,"observed-target pacing");
        Console.WriteLine("PASS read marker geometry, diversity, visibility and timing.");
    }
    static void Headless(){
        MarkerGeometry();
        var view=new Rectangle(-1500,-20,960,720);
        Check((bool)Call(access,"Interior",view,new Rectangle(-1499,-19,958,718)),"fully visible excerpt");
        foreach(var edge in new[]{new Rectangle(-1500,100,80,16),new Rectangle(-1000,-20,80,16),
            new Rectangle(-620,100,80,16),new Rectangle(-1000,684,80,16),new Rectangle(-900,150,0,16)})
            Check(!(bool)Call(access,"Interior",view,edge),"boundary-clipped excerpt accepted");
        Check((bool)Call(access,"EditorClass","notepad.exe","RichEditD2DPT"),"modern editor");
        Check((bool)Call(access,"EditorClass","notepad++.exe","Scintilla"),"editor class");
        Check(!(bool)Call(access,"EditorClass","notepad.exe","Scintilla"),"mismatched class");
        Check(!(bool)Call(access,"EditorClass","other.exe","Edit"),"arbitrary host");
        string excerpt="Café – المدينة\r\n第二段";
        Check((bool)Call(access,"AcceptSelection",excerpt)&&
            (int)Call(access,"SelectionLines",excerpt)==2,"non-English exact comparison");
        foreach(string denied in new[]{"","   ","900024","PIN is 55","password","login","token",
             "name@example.test","http://localhost","contraseña","foo\u202ebar","zero\u200bwidth",
             "value\0","secret","account","private key","api key","ABCD1234EFGH1234IJKL1234MNOP1234",
             String.Concat(Enumerable.Repeat("片 ",1025)),String.Concat(Enumerable.Repeat("a\n",32))})
            Check(!(bool)Call(access,"AcceptSelection",denied),"unsafe selection accepted");
        string key=new string('a',64);
        string mac=(string)Call(access,"SelectionMac",key,excerpt);
        Check(mac.Length==64&&mac==(string)Call(access,"SelectionMac",key,excerpt)&&
            mac!=(string)Call(access,"SelectionMac",new string('b',64),excerpt)&&
            mac!=(string)Call(access,"SelectionMac",key,excerpt.Replace("\r\n","\n")),"comparison key or exact bytes ignored");
        var marker=access.GetNestedType("ResultMarker",BindingFlags.NonPublic);
        var clip=new Rectangle(-1600,120,900,570);
        foreach(var tip in new[]{new Point(-1600,120),new Point(-701,689),new Point(-1100,300)}){
            var footprint=(Rectangle)Call(marker,"Footprint",clip,tip,new Size(230,128));
            Check(clip.Contains(footprint)&&footprint.Contains(tip),"marker escapes negative monitor bounds");
        }
        Check(((Rectangle)Call(marker,"Footprint",clip,new Point(300,400),new Size(230,128))).IsEmpty,"marker crosses displays");
        Check((bool)Call(access,"TabIndex",2,0,1,false),"inactive tab");
        Check((bool)Call(access,"TabIndex",2,1,1,true),"active tab");
        foreach(var bad in new[]{new[]{0,0,0},new[]{2,-1,0},new[]{2,0,2},new[]{33,0,1},new[]{2,0,0}})
            Check(!(bool)Call(access,"TabIndex",bad[0],bad[1],bad[2],false),"invalid or stale tab");
        Check(!(bool)Call(access,"TabIndex",2,1,0,true),"native selection changed");
        bool blocked=false;
        try{Call(access,"Body","observe","-");}
        catch(TargetInvocationException ex){blocked=ex.InnerException.GetType().Name=="Refusal";}
        Check(blocked,"observation granted action");
        var client=access.GetNestedType("Client",BindingFlags.NonPublic);
        var element=access.GetNestedType("NativeElement",BindingFlags.NonPublic);
        Check(Marshal.GetComSlotForMethodInfo(client.GetMethod("ElementFromPoint"))==7&&
              Marshal.GetComSlotForMethodInfo(client.GetMethod("GetAutoSetFocus"))==58&&
              Marshal.GetComSlotForMethodInfo(client.GetMethod("PutAutoSetFocus"))==59&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetRuntimeId"))==4&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetCurrentPattern"))==16&&
              Marshal.GetComSlotForMethodInfo(element.GetMethod("GetProcessId"))==20,"COM slots");
        Check(Call(access,"BackgroundClient")!=null,"cannot turn off automatic focus");
        foreach(var host in new[]{"dotnet.exe","DOTNET","PYTHON3.14.EXE","pythonw.exe","javaw.exe","node.exe","pwsh.exe","AutoHotkeyU64.exe","Perl.exe","mshta.exe","Ruby.exe","rundll32.exe","msbuild.exe","tclsh86.exe"})
            Check((bool)Call(access,"HostedName",host),"missing hosted runtime veto");
        foreach(var direct in new[]{"CalculatorApp.exe","notepad.exe","mspaint.exe","Clock.exe","notepad++.exe"})
            Check(!(bool)Call(access,"HostedName",direct),"direct executable misclassified");
        foreach(var direct in new[]{"notepad++.exe","Notepad++.EXE","Charts.exe"})
            Check((bool)Call(access,"ValidImage",direct),"narrow app grammar");
        foreach(var bad in new[]{"notepad+.exe","notepad+++.exe","Notepad++.exe.exe","notepad++.exe ","notepad++.exe\n","other++.exe","notepad＋＋.exe","node++.exe","powershell.exe","cmd.exe"})
            Check(!(bool)Call(access,"ValidImage",bad),"unsafe image alias");
        Check(!(bool)Call(access,"EditorIdentity",Assembly.GetExecutingAssembly().Location),"unsigned fixture accepted as editor");
        foreach(var invalid in new[]{""," Show grid","Show  grid","Show grid ","Show grid\n","Show\tgrid","Show\u00a0grid","Show\u200b grid","Ｓhow grid",new String('a',49)})
            Check(!(bool)Call(access,"ExactCaption",invalid),"unsafe exact caption");
        foreach(var alias in new[]{"Show  grid","Show\u00a0grid","Sho\u200bw grid","Ｓhow grid","Show\tgrid"})
            Check((string)Call(access,"Shadow",alias)=="Showgrid","ambiguous alias");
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
    static int Child(bool inactive,bool proposals,bool right){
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
            if(proposals){
                f.Activated+=delegate{forbidden++;};
                f.Size=new Size(545,332);
                if(right){
                    // Distinct real geometry makes a second measured route.
                    f.Left=Screen.PrimaryScreen.WorkingArea.Right-590;
                    toggle.Bounds=new Rectangle(155,17,125,34);
                    button.Bounds=new Rectangle(17,62,124,35);
                    edit.Bounds=new Rectangle(165,111,119,33);
                }
                string[] peers={"Show preview","SHOW PREVIEW","Show ruler","Show\u200b ruler"};
                for(int i=0;i<peers.Length;i++){
                    var peer=new CheckBox{Text=peers[i],AccessibleName=peers[i],Bounds=new Rectangle(320,15+44*i,180,36),Enabled=i!=1};
                    if(right)peer.Top=231-51*i;
                    peer.CheckedChanged+=delegate{forbidden++;};
                    f.Controls.Add(peer);
                }
            }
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
    static void Proposals(object target){
        var before=Inspect(target);
        string pin=Field(before.Single(c=>Field(c,"Label")=="Show grid"),"Id");
        foreach(var label in new[]{"SHOW GRID","show grid","Show preview","Show ruler","Delete","Description","Draft","Show"}){
            var scan=Activator.CreateInstance(access.GetNestedType("Scan",BindingFlags.NonPublic),new object[]{target});
            string json=(string)Call(scan,"Propose",label);
            string match=label.ToLowerInvariant()=="show grid"?"\""+pin+"\"":"null";
            Check(json.EndsWith("\"matched\":"+match+"}"),"unexpected suggestion for "+label);
        }
        Check(before.Select(c=>Field(c,"Id")).SequenceEqual(Inspect(target).Select(c=>Field(c,"Id"))),"control state changed");
    }
    static long[] Observations(object target,int slot,Barrier gate){
        var initial=Inspect(target);
        Check(initial.Length>=3,"fixture shape or visibility");
        string off=(string)Call(access,"Observe",target,slot,false);
        Check(off.Contains("\"marked\":[]"),"opt-out visual claim");
        if(gate!=null)Check(gate.SignalAndWait(5000),"reader readiness");
        string on=(string)Call(access,"Observe",target,slot,true);
        Check(on.StartsWith("{\"target\":\""+Field(target,"Id")+"\",\"slot\":"+slot+",\"overlay\":true,"),"wrong read identity");
        var markers=System.Text.RegularExpressions.Regex.Matches(on,
            "\\{\"id\":\"([0-9a-f]{64})\",\"elapsed_ms\":([0-9]+)\\}");
        var span=System.Text.RegularExpressions.Regex.Match(on,
            "\"start_tick\":([0-9]+),\"end_tick\":([0-9]+),\"hz\":([0-9]+)");
        Check(span.Success,"native scan timeline");
        long start=Int64.Parse(span.Groups[1].Value),end=Int64.Parse(span.Groups[2].Value);
        Check(start>0&&end>start&&Int64.Parse(span.Groups[3].Value)==Stopwatch.Frequency,"native clock");
        long previous=(end-start)*1000/Stopwatch.Frequency;
        var area=(Rectangle)target.GetType().GetField("Area").GetValue(target);
        var display=access.Assembly.GetType("DisplayTarget",true).GetProperty("Active").GetValue(null,null);
        area=Rectangle.Intersect(area,(Rectangle)display.GetType().GetField("Work").GetValue(display));
        var order=Coverage(area,initial.Select(c=>(Point)c.GetType().GetField("Point").GetValue(c)).ToArray(),
            initial.Select(c=>Field(c,"RoleName")).ToArray());
        Console.WriteLine("Reader "+(slot+1)+" scan ms="+previous+" observed markers="+markers.Count);
        Check(markers.Count>=2&&markers.Count<=order.Length&&order.Length<=Math.Min(6,initial.Length),"rendered controls");
        for(int i=0;i<markers.Count;i++){
            var m=markers[i];
            long elapsed=Int64.Parse(m.Groups[2].Value);
            Check(m.Groups[1].Value==Field(initial[order[i]],"Id")&&elapsed>=previous&&elapsed<=14500,"marker binding");
            previous=elapsed;
            Console.WriteLine("Reader "+(slot+1)+" observed "+Field(initial[order[i]],"RoleName")+" after "+elapsed+" ms");
        }
        Check(initial.Select(c=>Field(c,"Id")).SequenceEqual(Inspect(target).Select(c=>Field(c,"Id"))),"read-only state changed");
        return new[]{start,end};
    }
    static void Readers(object left,IntPtr foreground){
        Check(Screen.PrimaryScreen.WorkingArea.Width>=1190,"need 1190 physical pixels");
        var start=new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,"--child-right"){
            UseShellExecute=false,CreateNoWindow=true,RedirectStandardInput=true,RedirectStandardOutput=true
        };
        using(var child=Process.Start(start)){
            try{
                long handle;
                Check(Int64.TryParse(child.StandardOutput.ReadLine(),out handle),"fixture startup");
                Thread.Sleep(300);
                object right=Call(access.GetNestedType("Window",BindingFlags.NonPublic),"Describe",new IntPtr(handle));
                Check((int)right.GetType().GetField("PidValue").GetValue(right)==child.Id,"unexpected owner");
                Check(GetForegroundWindow()==foreground,"startup focus");
                using(var gate=new Barrier(2)){
                    var windows=new[]{left,right};
                    var times=new long[2][];
                    var errors=new Exception[2];
                    var workers=Enumerable.Range(0,2).Select(i=>new Thread(delegate(){
                        try{times[i]=Observations(windows[i],i,gate);}catch(Exception e){errors[i]=e;}
                    })).ToArray();
                    foreach(var worker in workers){worker.SetApartmentState(ApartmentState.MTA);worker.Start();}
                    bool stable=true;
                    while(workers.Any(t=>t.IsAlive)){stable&=GetForegroundWindow()==foreground;Thread.Sleep(6);}
                    foreach(var worker in workers)worker.Join();
                    foreach(var ex in errors)if(ex!=null)throw ex;
                    var overlap=times.Min(t=>t[1])-times.Max(t=>t[0]);
                    Check(stable&&overlap>0,"foreground or overlap");
                    Console.WriteLine("PASS measured simultaneous UIA scan ms="+(overlap*1000/Stopwatch.Frequency));
                }
            }finally{
                child.StandardInput.Close();
                Check(child.WaitForExit(5000),"reader fixture not closed");
                var answer=child.StandardOutput.ReadToEnd();
                Check(child.ExitCode==0&&answer.Contains("toggle=False button=False note=False protected=True"),"reader sentinel");
            }
        }
    }
    static void Live(bool inactive,bool proposals,bool observe,bool pair){
        var foreground=GetForegroundWindow();
        Check(foreground!=IntPtr.Zero,"no foreground");
        Call(access.Assembly.GetType("DisplayTarget"),"Select",false);
        var start=new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,proposals?"--child-propose":inactive?"--child-inactive":"--child"){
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
                if(observe){
                    if(pair)Readers(target,foreground);else Observations(target,1,null);
                    Check(GetForegroundWindow()==foreground,"foreground changed during observation");
                    return;
                }
                if(proposals){
                    Proposals(target);
                    Check(GetForegroundWindow()==foreground,"foreground changed during proposal");
                    Console.WriteLine("PASS case variants, ambiguous, disabled, invisible and protected labels with no state change.");
                    return;
                }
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
        if(args.Length==1&&(args[0]=="--child"||args[0]=="--child-inactive"||args[0]=="--child-propose"||args[0]=="--child-right"))
            return Child(args[0]!="--child",args[0]=="--child-propose"||args[0]=="--child-right",args[0]=="--child-right");
        try{
            access=Assembly.Load(File.ReadAllBytes(args[0])).GetType("Host+Access",true);
            Headless();
            // Read metadata only. Do not start the editor or inspect windows.
            if(args.Length==3&&args[1]=="--editor-metadata"){
                string path=Path.GetFullPath(args[2]);
                Check(path[1]==':'&&String.Equals(Path.GetFileName(path),"notepad++.exe",StringComparison.OrdinalIgnoreCase),"unexpected editor test image");
                Check((bool)Call(access,"Trusted",path)&&(bool)Call(access,"EditorIdentity",path),"editor provenance");
                Console.WriteLine("PASS offline editor signature, publisher, product and executable metadata.");
            }
            if(args.Length==2&&(args[1]=="--fixture"||args[1]=="--inactive"||args[1]=="--packages"||args[1]=="--propose"||args[1]=="--observe"||args[1]=="--readers")){
                Exception error=null;
                bool pair=args[1]=="--readers",observe=pair||args[1]=="--observe";
                var worker=new Thread(delegate(){try{if(args[1]=="--packages")Packages();else Live(args[1]!="--fixture",args[1]=="--propose"||observe,observe,pair);}catch(Exception e){error=e;}});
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
