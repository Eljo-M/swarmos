// SPDX-License-Identifier: MIT
// One new Notepad draft. Never open a menu, close a tab, save over a path,
// focus a window or inject keyboard/mouse input. The supervisor separately
// persists a copy only after two exact editor readbacks.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Automation.Text;

static partial class Host {
    sealed class Notepad {
        const int Max=32000; // LF may double to CRLF.
        sealed class Refused:Exception{
            public readonly int Code;
            public Refused(int code){Code=code;}
        }
        static void Require(bool ok,int code=14){if(!ok)throw new Refused(code);}
        [StructLayout(LayoutKind.Sequential)] struct Bounds {public int left,top,right,bottom;}
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Bounds rect);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd,out int pid);
        [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsChild(IntPtr hwnd,IntPtr child);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd,StringBuilder buf,int size);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd,StringBuilder buf,int size);
        [DllImport("user32.dll",EntryPoint="GetWindowLongW")] static extern int Style(IntPtr hwnd,int field);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]
        static extern IntPtr ReadMessage(IntPtr hwnd,uint msg,IntPtr arg,[Out]StringBuilder value,uint flags,uint ms,out IntPtr result);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]
        static extern IntPtr InsertMessage(IntPtr hwnd,uint msg,IntPtr arg,string value,uint flags,uint ms,out IntPtr result);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetPackageFamilyName(IntPtr process,ref uint size,StringBuilder name);
        delegate bool Visitor(IntPtr hwnd,IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumWindows(Visitor visit,IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr hwnd,Visitor visit,IntPtr data);
        static int Pid(IntPtr hwnd){int id;return GetWindowThreadProcessId(hwnd,out id)==0?0:id;}
        static string Class(IntPtr hwnd){
            var b=new StringBuilder(100);Require(GetClassName(hwnd,b,b.Capacity)>0);
            return b.ToString();
        }
        static bool Supported(string value){
            return value=="Edit"||value=="RichEditD2DPT"||value=="RichEdit20W"||value=="RICHEDIT50W";
        }
        static string FileName(string folder){
            Require(Regex.IsMatch(folder,@"\Awindows-[0-9a-f]{32}\z"),6);
            return "Swarm-"+folder.Substring(8)+".txt";
        }
        static bool MatchTitle(string title,string name,bool edited){
            if(edited&&title.StartsWith("*",StringComparison.Ordinal))title=title.Substring(1);
            return title==name+" - Notepad"||title==Path.GetFileNameWithoutExtension(name)+" - Notepad";
        }
        static string Normal(string text){return text.Replace("\r\n","\n").Replace('\r','\n');}
        static string Payload(string data){
            Require(data!=null&&data.Length<=64000,6);
            var raw=Convert.FromBase64String(data);
            string text=WorkUtf8.GetString(raw);
            Require(Convert.ToBase64String(raw)==data&&PlainWorkText(text),6);return text;
        }
        static string Launcher(){return Path.Combine(Environment.SystemDirectory,"notepad.exe");}
        static string State(){
            var group=Process.GetProcessesByName("notepad");
            try{
                if(group.Length!=0)return "running";
                return File.Exists(Launcher())?"ready":"missing";
            }finally{foreach(var p in group)p.Dispose();}
        }
        public static int Status(){
            Console.WriteLine("{\"notepad\":\""+State()+"\"}");return 0;
        }
        static void Event(string stage){
            Console.WriteLine("notepad|"+stage);Console.Out.Flush();
        }
        readonly string name,path,text;
        readonly DisplayTarget display;
        Process owner;
        IntPtr hwnd,native;
        AutomationElement editor;
        Rectangle bounds;
        Notepad(){
            text=Payload(Console.ReadLine());
            Require(!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")),11);
            display=DisplayTarget.Select(true);
            var folder=new DirectoryInfo(Environment.CurrentDirectory);
            name=FileName(folder.Name);path=Path.Combine(folder.FullName,name);
            EmptyFile();
        }
        void EmptyFile(){
            var f=new FileInfo(path);
            for(var d=f.Directory;d!=null;d=d.Parent)Require(d.Exists&&((int)d.Attributes&0x541400)==0,6);
            Require(f.Exists&&((int)f.Attributes&0x541410)==0&&f.Length==0,6);
        }
        static bool Image(Process p,int launched){
            var image=p.MainModule.FileName;
            if(p.Id==launched&&String.Equals(image,Launcher(),StringComparison.OrdinalIgnoreCase))return true;
            // On Windows 11 the System32 launcher may hand off and exit.
            // Accept only a newly created Microsoft package with this family,
            // an exact executable name and our exact one-file window below.
            uint size=256;
            var family=new StringBuilder((int)size);
            return String.Equals(Path.GetFileName(image),"Notepad.exe",StringComparison.OrdinalIgnoreCase)&&
                GetPackageFamilyName(p.Handle,ref size,family)==0&&family.ToString()=="Microsoft.WindowsNotepad_8wekyb3d8bbwe";
        }
        static IntPtr UniqueWindow(int pid){
            IntPtr result=IntPtr.Zero;
            int count=0;
            Require(EnumWindows(delegate(IntPtr w,IntPtr unused){
                if(Pid(w)==pid&&IsWindowVisible(w)){count++;result=w;}
                return true;
            },IntPtr.Zero));
            Require(count<=1);return result;
        }
        bool Caption(bool edited){
            var b=new StringBuilder(200);
            return GetWindowText(hwnd,b,b.Capacity)>0&&MatchTitle(b.ToString(),name,edited);
        }
        void Unfocused(){
            var active=GetForegroundWindow();
            Require(active!=IntPtr.Zero&&Pid(active)!=owner.Id,10);
        }
        void Identity(bool edited){
            display.Check();
            Require(!owner.HasExited&&Pid(hwnd)==owner.Id&&UniqueWindow(owner.Id)==hwnd&&
                Class(hwnd)=="Notepad"&&Caption(edited)&&IsWindowVisible(hwnd)&&IsWindowEnabled(hwnd)&&
                !IsIconic(hwnd)&&!IsZoomed(hwnd),10);
            Unfocused();
        }
        void Open(){
            Require(State()=="ready",12);
            display.Check();EmptyFile();
            Require(GetForegroundWindow()!=IntPtr.Zero&&GetAsyncKeyState(27)>=0,5);
            var start=DateTime.UtcNow;
            Event("launch");
            int launched;
            Require(Int32.TryParse(Console.ReadLine(),NumberStyles.None,CultureInfo.InvariantCulture,out launched)&&launched>0,5);
            // The only valid traffic after the launch PID is cancellation.
            var cancel=new Thread(delegate(){try{Console.ReadLine();}finally{Environment.Exit(5);}});
            cancel.IsBackground=true;cancel.Start();
            var wait=Stopwatch.StartNew();
            while(wait.ElapsedMilliseconds<8000){
                display.Check();
                var group=Process.GetProcessesByName("notepad");
                try{
                    if(group.Length==1){
                        var p=group[0];
                        if(!p.HasExited&&p.StartTime.ToUniversalTime()>=start&&Image(p,launched)){
                            hwnd=UniqueWindow(p.Id);
                            if(hwnd!=IntPtr.Zero&&Caption(false)){
                                owner=p;group[0]=null;break;
                            }
                        }
                    }
                }finally{foreach(var p in group)if(p!=null)p.Dispose();}
                Thread.Sleep(60);
            }
            Require(owner!=null);Identity(false);
        }
        // Check all tabs, including offscreen tabs, before obtaining text.
        // Reject a restored session, extra editor or ambiguous editable child.
        AutomationElement Surface(){
            var root=AutomationElement.FromHandle(hwnd);
            Require(root.Current.ProcessId==owner.Id);
            var tabs=root.FindAll(TreeScope.Descendants,new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.TabItem));
            Require(tabs.Count<=1);
            if(tabs.Count==1){
                var tab=tabs[0].Current;
                Require(tab.ProcessId==owner.Id&&(tab.Name==name||tab.Name==Path.GetFileNameWithoutExtension(name)));
            }
            var candidates=root.FindAll(TreeScope.Descendants,new OrCondition(
                new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Document),
                new PropertyCondition(AutomationElement.ControlTypeProperty,ControlType.Edit)));
            Require(candidates.Count==1);
            var item=candidates[0];var info=item.Current;
            Require(info.IsEnabled&&!info.IsOffscreen&&!info.IsPassword&&info.ProcessId==owner.Id);
            return item;
        }
        IntPtr EditorHandle(){
            var found=IntPtr.Zero;
            int count=0;
            EnumChildWindows(hwnd,delegate(IntPtr child,IntPtr unused){
                if(Pid(child)==owner.Id&&Supported(Class(child))){found=child;count++;}
                return true;
            },IntPtr.Zero);
            Require(count<=1);
            Require(found!=IntPtr.Zero&&IsChild(hwnd,found)&&IsWindowEnabled(found)&&IsWindowVisible(found)&&
                (Style(found,-16)&0x800)==0&&new IntPtr(editor.Current.NativeWindowHandle)==found);
            return found;
        }
        Rectangle Current(){
            Bounds r;Require(GetWindowRect(hwnd,out r),10);
            return Rectangle.FromLTRB(r.left,r.top,r.right,r.bottom);
        }
        void Guard(bool edited){
            Identity(edited);
            Require(Automation.Compare(editor,Surface())&&native==EditorHandle(),10);
            display.ValidateWindow(hwnd);
            Require(bounds==Current()&&display.Work.Contains(bounds),10);
            Identity(edited);
        }
        void Bind(){
            editor=Surface();
            native=EditorHandle();
            // Managed UIA SetValue can activate a provider. Never use it in
            // this background adapter, even as a fallback for newer editors.
            Identity(false);
            // Position only an already-identified empty, single-document window.
            Require(Read()=="");EmptyFile();Identity(false);
            var work=display.Work;
            int w=Math.Min(work.Width,1100),h=Math.Min(work.Height,760);
            Require(w>=480&&h>=320&&SetWindowPos(hwnd,IntPtr.Zero,
                work.Left+(work.Width-w)/2,work.Top+(work.Height-h)/2,w,h,0x0010),10); // SWP_NOACTIVATE
            Frame();bounds=Current();Guard(false);
        }
        string Read(){
            IntPtr result;var data=new StringBuilder(Max+2);
            Require(ReadMessage(native,0x000d,new IntPtr(data.Capacity),data,3,900,out result)!=IntPtr.Zero);
            Require(result.ToInt64()==data.Length&&data.Length<=Max);
            return Normal(data.ToString());
        }
        void Populate(){
            Guard(false);Require(Read()=="");Event("open|"+Hash(""));
            string input=text.Replace("\n","\r\n");
            EmptyFile();Guard(false);Require(Read()=="");Unfocused();
            // EM_REPLACESEL on an empty dedicated native control enables
            // undo and uses Windows marshalling. No WM_CHAR or key events.
            IntPtr ignored;
            Require(InsertMessage(native,0x00c2,new IntPtr(1),input,3,1200,out ignored)!=IntPtr.Zero);
            Guard(true);
            string actual=Read();Require(actual==text);
            Event("populate|"+Hash(actual));
        }
        bool Exposed(Point p){
            if(!bounds.Contains(p)||!display.Work.Contains(p))return false;
            var child=WindowFromPoint(p);
            return child!=IntPtr.Zero&&Pid(child)==owner.Id&&GetAncestor(child,2)==hwnd&&
                (child==native||IsChild(native,child));
        }
        Point? Target(){
            object pattern;
            if(!editor.TryGetCurrentPattern(TextPattern.Pattern,out pattern))return null;
            var provider=(TextPattern)pattern;
            var range=provider.DocumentRange.Clone();
            if(Normal(range.GetText(Max+1))!=text)return null;
            range.MoveEndpointByRange(TextPatternRangeEndpoint.End,range,TextPatternRangeEndpoint.Start);
            // Only the first visible nonblank character is eligible. A line
            // rectangle or the editor's center cannot authorize a marker.
            for(int i=0;i<64;i++){
                if(range.MoveEndpointByUnit(TextPatternRangeEndpoint.End,TextUnit.Character,1)!=1)return null;
                if(!String.IsNullOrWhiteSpace(range.GetText(16)))break;
                range.MoveEndpointByRange(TextPatternRangeEndpoint.Start,range,TextPatternRangeEndpoint.End);
            }
            var rects=range.GetBoundingRectangles();
            if(rects.Length!=1||rects[0].IsEmpty||rects[0].Width<1||rects[0].Height<1||rects[0].Width>128||rects[0].Height>256)return null;
            var r=rects[0];var p=new Point((int)(r.X+r.Width/2),(int)(r.Y+r.Height/2));
            if(!Exposed(p))return null;
            var hit=provider.RangeFromPoint(new System.Windows.Point(p.X,p.Y));
            if(hit==null||range.CompareEndpoints(TextPatternRangeEndpoint.Start,hit,TextPatternRangeEndpoint.Start)>0||
                range.CompareEndpoints(TextPatternRangeEndpoint.End,hit,TextPatternRangeEndpoint.End)<0)return null;
            return p;
        }
        void Observe(){
            Point? checkedPoint;
            try{checkedPoint=Target();}
            catch(COMException){return;}catch(InvalidOperationException){return;}catch(ArgumentException){return;}
            if(!checkedPoint.HasValue)return;
            var p=checkedPoint.Value;
            Guard(true);if(!Exposed(p))return;
            using(var marker=new Beacon("Notepad",0){Enabled=false}){
                marker.MoveTo(p);
                if(!Exposed(p))return;
                Event("show|"+p.X+"|"+p.Y);
                var clock=Stopwatch.StartNew();
                while(clock.ElapsedMilliseconds<300){
                    Frame();Unfocused();
                    if(!Exposed(p)||Current()!=bounds)break;
                }
            }
        }
        void Execute(){
            try{
                Open();Bind();Populate();Observe();
                Guard(true);EmptyFile();string observed=Read();Require(observed==text);
                Event("draft|"+Hash(observed));
            }finally{if(owner!=null)owner.Dispose();}
        }
        public static int Run(){
            try{new Notepad().Execute();return 0;}
            catch(Refused ex){return ex.Code;}
            catch(DisplayUnavailable){return 11;}
            catch(Exception){return 6;}
        }
    }
}
