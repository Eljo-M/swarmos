// SPDX-License-Identifier: MIT
// Explicit per-window native UI Automation. Discovery reads process identities
// and bounded visible titles only. No window activation, key, mouse, shell,
// caller-selected process, selector, automation id or path is accepted.
using System;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Security.Cryptography.X509Certificates;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Automation.Text;

static partial class Host {
    static partial class Access {
        sealed class Refusal:Exception { public readonly int Code;public Refusal(int code){Code=code;} }
        static void Check(bool ok,int code=13){if(!ok)throw new Refusal(code);}
        static readonly CultureInfo Inv=CultureInfo.InvariantCulture;
        static readonly Regex Digest=new Regex(@"\A[0-9a-f]{64}\z");
        static readonly Regex InvalidImage=new Regex(@"(swarm|codex|credential|secure|password|authenticator|keychain|vault|wallet|1password|keepass|bitwarden|lastpass|dashlane|nordpass|logon|consent|shellexperience|applicationframehost|taskmgr|regedit|msconfig|terminal|powershell|conhost|cmd\.exe|pwsh|wscript|cscript|mmc\.exe|installer|settings|security|defender|remote|mstsc|rdclient|teamviewer|anydesk|bank|mail|outlook|slack|teams|discord|signal|whatsapp|telegram|messenger|chrome|firefox|brave|msedge|opera|vivaldi|browser|webview|electron|explorer\.exe)",RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
        static readonly Regex Sensitive=new Regex(@"password|passcode|passkey|credential|secret|security|privacy|incognito|private|wallet|bank|authenticat|two.factor|verification|pin code|token|sign.in|login|log.in|payment|checkout|credit.card|account|administrator|transfer|delete|send|publish|install|approval|medical|health|confidential|encrypt|[0-9]{6}|@|://",RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
        static bool Plain(string text){
            return !String.IsNullOrWhiteSpace(text)&&text.Trim()==text&&WorkUtf8.GetByteCount(text)<=512&&
                Regex.IsMatch(text,@"\A[\p{L}\p{M}\p{Nd} ,.\-]+\z")&&!Sensitive.IsMatch(text)&&
                !Regex.IsMatch(text,@"\p{Nd}{6}|[\p{L}\p{Nd}]\.[\p{L}]|\A[-.]",RegexOptions.CultureInvariant);
        }
        static string Q(string s){return "\""+s.Replace("\\","\\\\").Replace("\"","\\\"")+"\"";}
        static string Pin(params object[] items){
            return Hash(String.Concat(items.Select(item=>{
                string s=Convert.ToString(item,Inv);
                return s.Length.ToString(Inv)+":"+s;
            })));
        }
        static string Title(string text){
            if(text.Length>96||Sensitive.IsMatch(text)||!Regex.IsMatch(text,@"\A[\p{L}\p{M}\p{Nd}., ()_–—\-]+\z"))return "";
            return text.Trim();
        }
        [StructLayout(LayoutKind.Sequential)] struct Bounds{
            public int left,top,right,bottom;
            public Rectangle Rect(){return Rectangle.FromLTRB(left,top,right,bottom);}
        }
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Bounds rect);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern int GetWindowThreadProcessId(IntPtr hwnd,out int pid);
        [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd,int which);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd,StringBuilder buf,int size);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd,StringBuilder buf,int size);
        [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd,int key,out int value,int size);
        [DllImport("advapi32.dll",SetLastError=true)] static extern bool OpenProcessToken(IntPtr process,int access,out IntPtr token);
        [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token,int field,out int value,int size,out int needed);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr value);
        [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(int access,bool inherit,int pid);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool QueryFullProcessImageName(IntPtr process,int flags,StringBuilder name,ref int size);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern uint GetDriveType(string root);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetPackageFamilyName(IntPtr process,ref uint size,StringBuilder name);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetPackageFullName(IntPtr process,ref uint size,StringBuilder name);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,ExactSpelling=true)]
        static extern int GetPackagePathByFullName(string package,ref uint size,StringBuilder path);
        delegate bool Visitor(IntPtr hwnd,IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumWindows(Visitor visit,IntPtr data);

        // Do not prompt, download trust data, install certificates or alter
        // machine policy. A valid signer is necessary but never sufficient.
        [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
        struct TrustFile {public int Size; public string Path; public IntPtr Handle,Subject;}
        [StructLayout(LayoutKind.Sequential)]
        struct TrustData {
            public int Size;public IntPtr Policy,Sip;public int UI,Revoke,Choice;
            public IntPtr File;public int StateAction;public IntPtr State,URL;
            public int Flags,Context;public IntPtr Settings;
        }
        [DllImport("wintrust.dll",ExactSpelling=true)]
        static extern int WinVerifyTrust(IntPtr hwnd,ref Guid action,ref TrustData data);
        static bool Trusted(string file){
            Guid policy=new Guid("00AAC56B-CD44-11d0-8CC2-00C04FC295EE");
            var info=new TrustFile{Size=Marshal.SizeOf(typeof(TrustFile)),Path=file};
            IntPtr ptr=Marshal.AllocHGlobal(info.Size);
            try{
                Marshal.StructureToPtr(info,ptr,false);
                try{
                    var data=new TrustData{Size=Marshal.SizeOf(typeof(TrustData)),UI=2,Choice=1,File=ptr,Flags=0x1000};
                    return WinVerifyTrust(new IntPtr(-1),ref policy,ref data)==0;
                }finally{Marshal.DestroyStructure(ptr,typeof(TrustFile));}
            }finally{Marshal.FreeHGlobal(ptr);}
        }
        static bool ValidImage(string image){
            // No general allowance for punctuation in process names.
            return (Same(image,"notepad++.exe")||
                Regex.IsMatch(image,@"\A[A-Za-z0-9_.() -]{1,68}\.[Ee][Xx][Ee]\z"))&&!InvalidImage.IsMatch(image);
        }
        // Additional identity check after WinVerifyTrust. A renamed signed
        // interpreter or a similarly named program cannot claim this spelling.
        static bool EditorIdentity(string file){
            if(!Same(Path.GetFileName(file),"notepad++.exe"))return false;
            var version=FileVersionInfo.GetVersionInfo(file);
            if(!Same(version.InternalName,"notepad++.exe")||!Same(version.OriginalFilename,"notepad++.exe")||
                !Same(version.ProductName,"Notepad++"))return false;
            try{
                using(var signed=X509Certificate.CreateFromSignedFile(file))
                using(var cert=new X509Certificate2(signed))
                    return Same(cert.GetNameInfo(X509NameType.SimpleName,false),"NOTEPAD++");
            }catch(Exception){return false;}
        }
        // Executable provenance does not establish the identity of scripts,
        // assemblies or other content hosted by a signed interpreter.
        static bool HostedName(string name){
            return !String.IsNullOrEmpty(name)&&Regex.IsMatch(name.Trim(),
                @"\A(?:dotnet|pythonw?|pyw?|pypyw?|node(?:js)?|java(?:w|ws)?|rubyw?|perl|php(?:-cgi)?|lua(?:jit)?|wscript|cscript|powershell(?:_ise)?|pwsh|deno|bun|mshta|rundll32|autohotkey(?:u|a)?|autoit|msbuild|mono(?:-sgen)?|julia|cmd|conhost|electron|csi|fsi|tclsh|wish|rscript)[0-9._-]*(?:\.exe)?\z",
                RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
        }
        static void CheckNotHosted(Window target){
            Check(!HostedName(target.Image));
            var version=FileVersionInfo.GetVersionInfo(target.PathName);
            Check(!HostedName(version.OriginalFilename)&&!HostedName(version.InternalName));
        }
        static bool SameUser(Process p,IntPtr handle){
            using(var self=Process.GetCurrentProcess())
                if(p.Id==self.Id||p.SessionId!=self.SessionId)return false;
            IntPtr token;
            if(!OpenProcessToken(handle,8,out token))return false;
            try{
                int elevated,n,ui;
                if(!GetTokenInformation(token,20,out elevated,4,out n)||elevated!=0||
                   !GetTokenInformation(token,26,out ui,4,out n)||ui!=0)return false;
                using(var owner=new WindowsIdentity(token))
                using(var current=WindowsIdentity.GetCurrent())return current.User.Equals(owner.User);
            }finally{CloseHandle(token);}
        }
        static string LocalImage(Process p){
            IntPtr handle=OpenProcess(0x1000,false,p.Id); // PROCESS_QUERY_LIMITED_INFORMATION
            Check(handle!=IntPtr.Zero,12);
            try{
                Check(SameUser(p,handle));
                var name=new StringBuilder(1024);int n=name.Capacity;
                Check(QueryFullProcessImageName(handle,0,name,ref n)&&n>=4&&n<name.Capacity,12);
                var path=name.ToString();
                Check(path[1]==':'&&path[2]=='\\'&&GetDriveType(path.Substring(0,3))==3,12);
                return path;
            }finally{CloseHandle(handle);}
        }
        static int Pid(IntPtr w){int id;return GetWindowThreadProcessId(w,out id)==0?0:id;}
        static string Caption(IntPtr w){
            var b=new StringBuilder(257);
            int n=GetWindowText(w,b,b.Capacity);
            Check(n>0&&n<256&&!Sensitive.IsMatch(b.ToString()),12);
            return b.ToString();
        }
        static string Class(IntPtr w){
            var b=new StringBuilder(128);Check(GetClassName(w,b,b.Capacity)>0,12);
            return b.ToString();
        }
        static Rectangle Visible(IntPtr w){
            Bounds r;int cloaked;
            Check(IsWindowVisible(w)&&IsWindowEnabled(w)&&!IsIconic(w)&&GetWindow(w,4)==IntPtr.Zero&&
                DwmGetWindowAttribute(w,14,out cloaked,4)==0&&cloaked==0,10);
            Check(GetWindowRect(w,out r),10);
            Rectangle hit=Rectangle.Intersect(DisplayTarget.Active.Work,r.Rect());
            Check(hit.Width>=100&&hit.Height>=60&&hit.Contains(new Point(r.left+r.Rect().Width/2,r.top+r.Rect().Height/2)),10);
            return r.Rect();
        }
        sealed class Window {
            public IntPtr H;
            public int PidValue;
            public long Ticks;
            public string Id,Image,PathName,FullTitle,ClassName;
            public Rectangle Area;
            public static Window Describe(IntPtr h){
                var area=Visible(h);
                var klass=Class(h);
                Check(!Regex.IsMatch(klass,@"\A(#32770|Progman|WorkerW|Shell_TrayWnd|Windows.UI.Core.CoreWindow|ApplicationFrameWindow|ConsoleWindowClass)\z"));
                using(var p=Process.GetProcessById(Pid(h))){
                    string path=LocalImage(p);
                    string image=Path.GetFileName(path);
                    Check(ValidImage(image));
                    string app=Path.GetFileNameWithoutExtension(image);
                    Check(!String.IsNullOrWhiteSpace(app)&&app.Trim()==app);
                    string title=Caption(h);
                    Check(!InvalidImage.IsMatch(title));
                    long ticks=p.StartTime.ToUniversalTime().Ticks;
                    string id=Pin("window.v1",p.Id,ticks,h.ToInt64(),klass,path,title,area.Left,area.Top,area.Width,area.Height,DisplayTarget.Active.Json());
                    return new Window{Id=id,H=h,PidValue=p.Id,Ticks=ticks,Image=image,PathName=path,FullTitle=title,ClassName=klass,Area=area};
                }
            }
            public string Json(){
                return "{\"id\":"+Q(Id)+",\"app\":"+Q(Path.GetFileNameWithoutExtension(Image))+
                    ",\"image\":"+Q(Image)+",\"title\":"+Q(Title(FullTitle))+",\"pid\":"+PidValue+
                    ",\"hwnd\":"+Q(H.ToInt64().ToString(Inv))+",\"started\":"+Q(Ticks.ToString(Inv))+"}";
            }
            public void Confirm(bool strict){
                DisplayTarget.Active.Check();
                if(strict){Check(Describe(H).Id==Id,12);return;}
                Check(Pid(H)==PidValue&&Class(H)==ClassName&&Visible(H)==Area,12);
                using(var p=Process.GetProcessById(PidValue))Check(p.StartTime.ToUniversalTime().Ticks==Ticks,12);
            }
        }
        static List<Window> Windows(){
            var targets=new List<Window>();
            int count=0;
            EnumWindows(delegate(IntPtr w,IntPtr unused){
                if(++count>2048||targets.Count==48)return false;
                try{targets.Add(Window.Describe(w));}catch(Exception){}
                return true;
            },IntPtr.Zero);
            DisplayTarget.Active.Check();return targets;
        }
        static long handoff;
        static void Handoff(Window w){
            // Even a conforming client with UIA autofocus disabled cannot
            // prevent a third-party provider from activating its own HWND.
            // Never request activation. Wait for the operator's own switch.
            var timer=Stopwatch.StartNew();
            while(GetForegroundWindow()!=w.H){
                Check(timer.ElapsedMilliseconds<10000,10);
                Check(Pid(w.H)==w.PidValue,12);
                Check(GetAsyncKeyState(27)>=0,5);
                DisplayTarget.Active.Check();Thread.Sleep(35);
            }
            Interlocked.Exchange(ref handoff,w.H.ToInt64());
            w.Confirm(true);
            Check(GetForegroundWindow()==w.H,10);
        }
        static bool OneOf(string name,string choices){
            return choices.Split('|').Contains(name,StringComparer.OrdinalIgnoreCase);
        }
        static string Allowed(string role,string name){
            // Affirmative view commands only. Unknown labels, free-form list
            // entries, menu items, web content and executable prompts fail closed.
            switch(role){
                case "Button":
                    if(OneOf(name,"Zoom in|Zoom out|Actual size|Fit to window|Fit to page|Show details|Hide details|Show preview|Hide preview"))return "invoke";break;
                case "RadioButton":case "TabItem":
                    if(OneOf(name,"Home|View|Overview|Details|Preview|Layout|Summary|General|Design|Review|Properties|Grid|List|Outline|Statistics|Table|Chart|Page layout|Normal|Reading view|Data|Format|Insert|Draw|Help"))return "select";break;
                case "Group":case "TreeItem":
                    if(OneOf(name,"Details|Preview|Properties|Outline|View|Layout|Summary|Layers|Navigation|Statistics|Tools|Formatting"))return "branch";break;
                case "CheckBox":
                    if(OneOf(name,"Show details|Show preview|Show grid|Grid|Gridlines|Show gridlines|Show ruler|Ruler|Show status bar|Status bar|Word wrap|Wrap text|Show line numbers|Line numbers|Show whitespace|Show guides|Show outline|Show legend"))return "toggle";break;
                case "Edit":
                    if(OneOf(name,"Note|Notes|Draft|Description|Caption|Plain text|Scratchpad|Annotation|Summary"))return "write";break;
            }
            return null;
        }
        static string Role(ControlType t){
            if(t==ControlType.Button)return "Button";
            if(t==ControlType.TabItem)return "TabItem";
            if(t==ControlType.RadioButton)return "RadioButton";
            if(t==ControlType.Group)return "Group";
            if(t==ControlType.TreeItem)return "TreeItem";
            if(t==ControlType.CheckBox)return "CheckBox";
            if(t==ControlType.Edit)return "Edit";
            return null;
        }
        static string NativeId(AutomationElement e){
            var id=e.GetRuntimeId();
            Check(id!=null&&id.Length>0&&id.Length<=64);
            return String.Join(".",id.Select(x=>x.ToString(Inv)));
        }
        static bool Hit(Window w,AutomationElement e,Point point){
            var hit=WindowFromPoint(point);
            if(Pid(hit)!=w.PidValue||GetAncestor(hit,2)!=w.H)return false;
            var element=AutomationElement.FromPoint(new System.Windows.Point(point.X,point.Y));
            for(int i=0;i<4&&element!=null;i++){
                if(element.Current.ProcessId!=w.PidValue)return false;
                if(Automation.Compare(element,e))return true;
                element=TreeWalker.ControlViewWalker.GetParent(element);
            }
            return false;
        }
        // The managed Framework UIA client automatically focuses targets on
        // mutating pattern calls. Use the Windows 8+ client directly for those
        // calls. ABI slots below follow UIAutomationClient.h including IUnknown.
        // Marshal.GetComSlotForMethodInfo is checked by the headless tests.
        [ComImport,Guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface Client {
            void _VtblGap1_4();
            void ElementFromPoint(Point p,out NativeElement target); // 7
            void _VtblGap2_50();
            void GetAutoSetFocus(out int enabled); // 58
            void PutAutoSetFocus(int enabled);
        }
        [ComImport,Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface NativeElement {
            void _VtblGap1_1();
            void GetRuntimeId([MarshalAs(UnmanagedType.SafeArray,SafeArraySubType=VarEnum.VT_I4)]out int[] id);
            void _VtblGap2_11();
            void GetCurrentPattern(int id,[MarshalAs(UnmanagedType.IUnknown)]out object pattern); // 16
            void _VtblGap3_3();
            void GetProcessId(out int id); // 20
        }
        [ComImport,Guid("a94cd8b1-0844-4cd6-9d2d-640537ab39e9"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface ValueAction {void SetValue([MarshalAs(UnmanagedType.BStr)]string value);}
        [ComImport,Guid("94cf8058-9b8d-4ab9-8bfd-4cd0a33c8c70"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface ToggleAction {void Toggle();}
        [ComImport,Guid("a8efa66a-0fda-421a-9194-38021f3578ea"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface SelectAction {void Select();}
        [ComImport,Guid("fb377fbe-8ea6-46d5-9c73-6499642d3059"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface InvokeAction {void Invoke();}
        [ComImport,Guid("619be086-1f4e-4ee4-bafa-210128738730"),InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface BranchAction {void Expand();void Collapse();}
        static Client BackgroundClient(){
            var clsid=new Guid("e22ad333-b25f-460c-83d0-0581107395c9");
            var client=(Client)Activator.CreateInstance(Type.GetTypeFromCLSID(clsid,true));
            client.PutAutoSetFocus(0);
            int enabled;client.GetAutoSetFocus(out enabled);Check(enabled==0);
            return client;
        }
        static object Pattern(Client client,Point point,AutomationElement e,AutomationPattern pattern){
            NativeElement target;client.ElementFromPoint(point,out target);
            int pid;target.GetProcessId(out pid);
            int[] id;target.GetRuntimeId(out id);
            Check(pid==e.Current.ProcessId&&id!=null&&id.SequenceEqual(e.GetRuntimeId()),12);
            object result;target.GetCurrentPattern(pattern.Id,out result);
            Check(result!=null);return result;
        }
        // Read-only native cross-check for the signed editor. No WM_COMMAND,
        // synthesized input, remote memory or control mutation via messages.
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")]
        static extern IntPtr QueryTab(IntPtr h,uint msg,IntPtr a,IntPtr b,uint flags,uint ms,out IntPtr value);
        static bool TabIndex(int count,int active,int wanted,bool selected){
            return count>=1&&count<=32&&active>=0&&active<count&&wanted>=0&&wanted<count&&selected==(active==wanted);
        }
        sealed class TabState {
            public int Index,Active;
            public string Layout;
            static int Read(Window w, IntPtr tab, uint op){
                Check((op==0x1304||op==0x130B)&&Pid(tab)==w.PidValue&&GetAncestor(tab,2)==w.H&&
                    IsWindowVisible(tab)&&IsWindowEnabled(tab)&&Class(tab)=="SysTabControl32",12);
                IntPtr value;
                // TCM_GETITEMCOUNT or TCM_GETCURSEL. Abort on hang or exit.
                Check(QueryTab(tab,op,IntPtr.Zero,IntPtr.Zero,0x22,100,out value)!=IntPtr.Zero,12);
                long n=value.ToInt64();Check(n>=0&&n<=32,12);return (int)n;
            }
            public static TabState Capture(Window w,AutomationElement e,Point point,string label,bool selected){
                var tab=WindowFromPoint(point);
                int count=Read(w,tab,0x1304),active=Read(w,tab,0x130B);
                var root=AutomationElement.FromHandle(tab);
                Check(root.Current.ProcessId==w.PidValue&&root.Current.ControlType==ControlType.Tab,12);
                var walker=TreeWalker.ControlViewWalker;
                var child=walker.GetFirstChild(root);
                var layout=new List<string>();
                int index=-1,matches=0,marked=-1;
                while(child!=null&&layout.Count<count){
                    var info=child.Current;
                    Check(info.ProcessId==w.PidValue&&info.ControlType==ControlType.TabItem&&!info.IsPassword,12);
                    string name=info.Name;
                    Check(name!=null&&name.Length<=260,12);
                    if(Same(Shadow(name),Shadow(label)))matches++;
                    if(Automation.Compare(e,child)){
                        Check(index==-1&&name==label&&info.IsEnabled&&!info.IsOffscreen,12);
                        index=layout.Count;
                    }
                    object pattern;
                    Check(child.TryGetCurrentPattern(SelectionItemPattern.Pattern,out pattern),12);
                    if(((SelectionItemPattern)pattern).Current.IsSelected){
                        Check(marked==-1,12);marked=layout.Count;
                    }
                    // Sibling labels never leave this process as plain text.
                    layout.Add(Pin(NativeId(child),name));
                    child=walker.GetNextSibling(child);
                }
                Check(child==null&&layout.Count==count&&matches==1&&marked==active&&TabIndex(count,active,index,selected),12);
                Check(Read(w,tab,0x1304)==count&&Read(w,tab,0x130B)==active&&WindowFromPoint(point)==tab,12);
                return new TabState{Index=index,Active=active,Layout=Pin(tab.ToInt64(),NativeId(root),String.Join(".",layout))};
            }
        }
        sealed class Control {
            public AutomationElement Element,Zoom;
            public TabState Tab;
            public string Id,Label,RoleName,Action,State,Runtime;
            public Point Point;
            public double Before;
            public string Json(){
                return "{\"id\":"+Q(Id)+",\"label\":"+Q(Label)+",\"role\":"+Q(RoleName)+",\"action\":"+Q(Action)+
                    ",\"state\":"+Q(State)+",\"x\":"+Point.X+",\"y\":"+Point.Y+"}";
            }
            public static Control Describe(Window w,AutomationElement e,AutomationElement zoom){
                var info=e.Current;
                Check(info.ProcessId==w.PidValue&&info.IsEnabled&&!info.IsOffscreen&&!info.IsPassword);
                string role=Role(info.ControlType);
                Check(role!=null);
                string label=info.Name;
                Check(label!=null&&label.Length<=48);
                string action=Allowed(role,label);Check(action!=null);
                var rect=info.BoundingRectangle;
                Check(!rect.IsEmpty&&rect.Width>=4&&rect.Height>=4&&rect.Width<=65535&&rect.Height<=65535);
                var point=new Point(checked((int)(rect.X+rect.Width/2)),checked((int)(rect.Y+rect.Height/2)));
                Check(w.Area.Contains(point)&&DisplayTarget.Active.Work.Contains(point)&&Hit(w,e,point),10);
                object pattern;string state;double before=0;TabState tab=null;
                switch(action){
                    case "toggle":
                        Check(e.TryGetCurrentPattern(TogglePattern.Pattern,out pattern));
                        var toggled=((TogglePattern)pattern).Current.ToggleState;
                        Check(toggled==ToggleState.On||toggled==ToggleState.Off);
                        state=toggled==ToggleState.On?"on":"off";break;
                    case "select":
                        Check(e.TryGetCurrentPattern(SelectionItemPattern.Pattern,out pattern));
                        bool selected=((SelectionItemPattern)pattern).Current.IsSelected;
                        if(role=="TabItem"&&Same(w.Image,"notepad++.exe"))
                            tab=TabState.Capture(w,e,point,label,selected);
                        state=selected?"selected":"unselected";
                        if(selected)action="observe";
                        break;
                    case "branch":
                        Check(e.TryGetCurrentPattern(ExpandCollapsePattern.Pattern,out pattern));
                        var expanded=((ExpandCollapsePattern)pattern).Current.ExpandCollapseState;
                        Check(expanded==ExpandCollapseState.Collapsed||expanded==ExpandCollapseState.Expanded);
                        state=expanded==ExpandCollapseState.Collapsed?"collapsed":"expanded";
                        action=state=="collapsed"?"expand":"collapse";break;
                    case "write":
                        Check(e.TryGetCurrentPattern(ValuePattern.Pattern,out pattern));
                        var v=((ValuePattern)pattern).Current;
                        Check(!v.IsReadOnly&&v.Value=="");state="empty";break;
                    default:
                        Check(e.TryGetCurrentPattern(InvokePattern.Pattern,out pattern));
                        if(!label.StartsWith("Show ",StringComparison.OrdinalIgnoreCase)&&!label.StartsWith("Hide ",StringComparison.OrdinalIgnoreCase)){
                            Check(zoom!=null&&zoom.Current.ProcessId==w.PidValue);
                            before=((RangeValuePattern)zoom.GetCurrentPattern(RangeValuePattern.Pattern)).Current.Value;
                            Check(!Double.IsNaN(before)&&!Double.IsInfinity(before));
                        }else zoom=null;
                        state="ready";break;
                }
                var runtime=NativeId(e);
                string pin=Pin("control.v1",w.Id,runtime,role,label,action,state,info.AutomationId,info.ClassName,
                    rect.X,rect.Y,rect.Width,rect.Height,zoom==null?"":NativeId(zoom),before);
                if(tab!=null)pin=Pin("editor.tabs.v1",pin,tab.Layout,tab.Active,tab.Index);
                return new Control{Element=e,Id=pin,Runtime=runtime,RoleName=role,Label=label,Action=action,State=state,Point=point,Zoom=zoom,Before=before,Tab=tab};
            }
            void Apply(string data,Window w,IntPtr foreground){
                var client=BackgroundClient();
                AutomationPattern type=Action=="toggle"?TogglePattern.Pattern:Action=="select"?SelectionItemPattern.Pattern:
                    Action=="write"?ValuePattern.Pattern:Action=="invoke"?InvokePattern.Pattern:ExpandCollapsePattern.Pattern;
                object native=Pattern(client,Point,Element,type);
                w.Confirm(true);
                Check(Describe(w,Element,Zoom).Id==Id,12);
                Check(GetForegroundWindow()==w.H&&foreground==w.H,10);
                Check(GetAsyncKeyState(27)>=0,5);
                switch(Action){
                    case "toggle":((ToggleAction)native).Toggle();break;
                    case "select":((SelectAction)native).Select();break;
                    case "expand":((BranchAction)native).Expand();break;
                    case "collapse":((BranchAction)native).Collapse();break;
                    case "write":
                        var v=(ValuePattern)Element.GetCurrentPattern(ValuePattern.Pattern);
                        Check(Plain(data)&&!v.Current.IsReadOnly&&v.Current.Value==""&&!Element.Current.IsPassword,12);
                        Check(GetForegroundWindow()==w.H,10);
                        ((ValueAction)native).SetValue(data);break;
                    case "invoke":((InvokeAction)native).Invoke();break;
                    default:throw new Refusal(13);
                }
            }
            string Observed(Window w,string data){
                var info=Element.Current;
                Check(info.ProcessId==w.PidValue&&NativeId(Element)==Runtime&&Role(info.ControlType)==RoleName&&!info.IsPassword,14);
                switch(Action){
                    case "toggle":
                        var value=((TogglePattern)Element.GetCurrentPattern(TogglePattern.Pattern)).Current.ToggleState;
                        if(State=="on"&&value==ToggleState.Off)return "off";
                        if(State=="off"&&value==ToggleState.On)return "on";break;
                    case "select":
                        if(!((SelectionItemPattern)Element.GetCurrentPattern(SelectionItemPattern.Pattern)).Current.IsSelected)break;
                        Check(info.Name==Label&&info.IsEnabled&&!info.IsOffscreen&&Hit(w,Element,Point),14);
                        if(Tab!=null){
                            var fresh=TabState.Capture(w,Element,Point,Label,true);
                            Check(fresh.Layout==Tab.Layout&&fresh.Index==Tab.Index&&fresh.Active!=Tab.Active,14);
                            return "native-selected";
                        }
                        return "selected";
                    case "expand":case "collapse":
                        var current=((ExpandCollapsePattern)Element.GetCurrentPattern(ExpandCollapsePattern.Pattern)).Current.ExpandCollapseState;
                        if(Action=="expand"&&current==ExpandCollapseState.Expanded)return "expanded";
                        if(Action=="collapse"&&current==ExpandCollapseState.Collapsed)return "collapsed";break;
                    case "write":
                        var text=((ValuePattern)Element.GetCurrentPattern(ValuePattern.Pattern)).Current.Value;
                        if(data==text)return Hash(text);break;
                    case "invoke":
                        if(Zoom==null){
                            string expected=(Label.StartsWith("Show",StringComparison.OrdinalIgnoreCase)?"Hide":"Show")+Label.Substring(4);
                            if(String.Equals(info.Name,expected,StringComparison.OrdinalIgnoreCase))return "changed";
                        }else{
                            Check(Zoom.Current.ProcessId==w.PidValue,14);
                            var after=((RangeValuePattern)Zoom.GetCurrentPattern(RangeValuePattern.Pattern)).Current.Value;
                            if(Double.IsNaN(after)||Double.IsInfinity(after))break;
                            if(String.Equals(Label,"Zoom in",StringComparison.OrdinalIgnoreCase)?after>Before:
                                String.Equals(Label,"Zoom out",StringComparison.OrdinalIgnoreCase)?after<Before:after!=Before)return "changed";
                        }
                        break;
                }
                return null;
            }
            public string Act(Window w,string data){return Execute(w,data,false);}
            public string Execute(Window w,string data,bool mark){
                Check(Action!="observe",16);
                w.Confirm(true);
                Check(Describe(w,Element,Zoom).Id==Id,12);
                IntPtr foreground=GetForegroundWindow();
                Check(foreground==w.H&&Hit(w,Element,Point),10);
                Check(GetAsyncKeyState(27)>=0,5);
                // Only one pattern call, never re-issue on timeout or failure.
                try{
                    Apply(data,w,foreground);
                    var wait=Stopwatch.StartNew();
                    while(wait.ElapsedMilliseconds<1700){
                        w.Confirm(false);
                        Check(GetForegroundWindow()==foreground,10);
                        string seen=Observed(w,data);
                        if(seen!=null){
                            Check(GetForegroundWindow()==foreground,10);
                            var presentation=mark?",\"marker\":"+ResultMarker.Show(w,this):"";
                            return "{\"id\":"+Q(Id)+",\"action\":"+Q(Action)+",\"observed\":"+Q(seen)+",\"x\":"+Point.X+",\"y\":"+Point.Y+presentation+"}";
                        }
                        Thread.Sleep(35);
                    }
                }catch(Refusal){throw;}catch{throw new Refusal(14);}
                throw new Refusal(14);
            }
        }
        // Optional feedback for a completed, verified UIA action. Never
        // interpolate from an invented origin or send another pattern call.
        sealed class ResultMarker {
            readonly Window target;
            readonly Control item;
            readonly IntPtr child;
            readonly Rectangle clip;
            volatile bool cancel;
            string answer=Absent("unavailable");
            ResultMarker(Window w,Control c){
                target=w;item=c;child=WindowFromPoint(c.Point);
                clip=Rectangle.Intersect(target.Area,DisplayTarget.Active.Work);
            }
            static string Absent(string state){
                return "{\"state\":"+Q(state)+",\"elapsed_ms\":0}";
            }
            // Running on the UIA worker MTA. Never pass a UIA interface to
            // the rendering thread, which only uses the previously pinned point.
            bool SameControl(){
                target.Confirm(false);
                var info=item.Element.Current;
                var rect=info.BoundingRectangle;
                return info.ProcessId==target.PidValue&&!info.IsPassword&&!info.IsOffscreen&&info.IsEnabled&&
                    Role(info.ControlType)==item.RoleName&&NativeId(item.Element)==item.Runtime&&
                    !rect.IsEmpty&&rect.Width>=4&&rect.Height>=4&&
                    checked((int)(rect.X+rect.Width/2))==item.Point.X&&
                    checked((int)(rect.Y+rect.Height/2))==item.Point.Y&&Hit(target,item.Element,item.Point);
            }
            static Rectangle Footprint(Rectangle bounds,Point point,Size size){
                // A conservative bound before the edge-aware badge is laid out.
                return Rectangle.Intersect(bounds,new Rectangle(point.X-size.Width,point.Y-size.Height,
                    size.Width*2+1,size.Height*2+1));
            }
            bool Clear(IntPtr own,Rectangle region,bool shown){
                if(cancel||GetAsyncKeyState(27)<0||GetForegroundWindow()!=target.H||
                    child==IntPtr.Zero||WindowFromPoint(item.Point)!=child||Pid(child)!=target.PidValue||
                    GetAncestor(child,2)!=target.H||Visible(target.H)!=target.Area||!clip.Contains(item.Point))return false;
                DisplayTarget.Active.Check();
                // A hit at just the arrow tip cannot establish that its badge
                // is unobstructed. Only query z-order and window geometry.
                bool above=false;
                var cursor=target.H;
                for(int i=0;i<256;i++){
                    cursor=GetWindow(cursor,3); // GW_HWNDPREV
                    if(cursor==IntPtr.Zero)return (!shown||above)&&GetForegroundWindow()==target.H;
                    if(cursor==own){above=true;continue;}
                    if(!IsWindowVisible(cursor)||IsIconic(cursor))continue;
                    Bounds r;
                    if(!GetWindowRect(cursor,out r))return false;
                    if(!r.Rect().IntersectsWith(region))continue;
                    int cloaked;
                    if(DwmGetWindowAttribute(cursor,14,out cloaked,4)!=0||cloaked==0)return false;
                }
                return false;
            }
            void Paint(){
                try{
                    using(var marker=new Beacon("Verified",1){Enabled=false,TopMost=false}){
                        marker.RestrictObserver(clip);
                        var region=Footprint(clip,item.Point,marker.Size);
                        var own=marker.Handle;
                        if(!Clear(own,region,false)){answer=Absent("covered");return;}
                        marker.Aim(item.Point,0,PointerMotion.Quick);
                        marker.Refresh();Host.Frame();
                        if(marker.ObserverPaints==0||marker.ObserverTip!=item.Point||!IsWindowVisible(own)||
                            !Clear(own,region,true)){answer=Absent("unconfirmed");return;}
                        var time=Stopwatch.StartNew();
                        bool interrupted=false;
                        while(time.ElapsedMilliseconds<380){
                            if(!Clear(own,region,true)){interrupted=true;break;}
                            Host.Frame();
                        }
                        marker.ClearTarget();time.Stop();
                        answer="{\"state\":"+Q(interrupted?"interrupted":"painted")+
                            ",\"elapsed_ms\":"+time.ElapsedMilliseconds.ToString(Inv)+
                            ",\"x\":"+item.Point.X.ToString(Inv)+",\"y\":"+item.Point.Y.ToString(Inv)+"}";
                    }
                }catch(Exception){answer=Absent("unconfirmed");}
            }
            public static string Show(Window w,Control c){
                ResultMarker result=null;
                try{
                    result=new ResultMarker(w,c);
                    if(!result.SameControl())return Absent("moved");
                    var worker=new Thread(result.Paint){IsBackground=true};
                    worker.SetApartmentState(ApartmentState.STA);
                    var watch=Stopwatch.StartNew();
                    worker.Start();
                    while(!worker.Join(75)){
                        if(watch.ElapsedMilliseconds>850||!result.SameControl()){
                            result.cancel=true;
                            if(!worker.Join(120))return Absent("unconfirmed");
                            break;
                        }
                    }
                    return result.answer;
                }catch(Exception){return Absent("unconfirmed");}
                finally{if(result!=null)result.cancel=true;}
            }
        }
        // A proposal is an observation, never an action. Only plain captions
        // already exposed by inspection can be bound. More permissive folding
        // is used solely to veto confusing duplicates, never to grant a match.
        static bool ExactCaption(string name){
            return name!=null&&name.Length<=48&&Regex.IsMatch(name,@"\A[A-Za-z]+(?: [A-Za-z]+)*\z");
        }
        static string Shadow(string name){
            var folded=name.Normalize(NormalizationForm.FormKD);
            return Regex.Replace(folded,@"[\s\p{Cf}\p{Cc}\p{Mn}\p{Me}]","");
        }
        sealed class Scan {
            readonly Window window;
            readonly Stopwatch time=Stopwatch.StartNew();
            readonly List<AutomationElement> items=new List<AutomationElement>();
            int count,zooms;
            int similar;
            bool partial;
            string query;
            AutomationElement zoom;
            public Scan(Window w){window=w;}
            void Browse(AutomationElement root,int depth){
                if(depth>=14||count>=480||time.ElapsedMilliseconds>5000){partial=true;return;}
                var walker=TreeWalker.ControlViewWalker;
                var e=walker.GetFirstChild(root);
                while(e!=null&&count<480&&time.ElapsedMilliseconds<=5000){
                    count++;
                    var info=e.Current;
                    // Count visible peers before enabled-state, pattern and
                    // hit-test filtering. A disabled twin remains ambiguous.
                    if(query!=null&&info.ProcessId==window.PidValue&&!info.IsOffscreen&&!info.IsPassword&&Role(info.ControlType)!=null){
                        var name=info.Name;
                        if(name==null||name.Length>128)partial=true;
                        else if(Same(Shadow(name),Shadow(query)))similar++;
                    }
                    if(info.ProcessId==window.PidValue&&info.IsEnabled&&!info.IsOffscreen&&!info.IsPassword&&
                        info.ControlType!=ControlType.Document&&info.ControlType!=ControlType.Window&&
                        info.ControlType!=ControlType.Menu&&info.ControlType!=ControlType.MenuItem){
                        string role=Role(info.ControlType);
                        if(role!=null&&Allowed(role,info.Name)!=null)items.Add(e);
                        if(info.ControlType==ControlType.Slider&&OneOf(info.Name,"Zoom|Zoom level")){zoom=e;zooms++;}
                        if(role!="Edit"&&role!="Button"&&role!="CheckBox"&&role!="RadioButton")Browse(e,depth+1);
                    }
                    e=walker.GetNextSibling(e);
                }
                if(e!=null)partial=true;
            }
            public string Propose(string label){
                Check(ExactCaption(label),6);
                var foreground=GetForegroundWindow();
                Check(foreground!=IntPtr.Zero,10);
                query=label;
                var controls=ReadIncludingSelection();
                Check(GetForegroundWindow()==foreground,10);
                Check(!partial&&time.ElapsedMilliseconds<=6400,12);
                var hit=similar==1?controls.SingleOrDefault(c=>ExactCaption(c.Label)&&Same(c.Label,label)):null;
                if(hit!=null){
                    Check(Control.Describe(window,hit.Element,hit.Zoom).Id==hit.Id,12);
                    window.Confirm(true);
                    Check(GetForegroundWindow()==foreground,10);
                }
                return "{\"controls\":["+String.Join(",",controls.Select(c=>c.Json()))+"],\"matched\":"+(hit==null?"null":Q(hit.Id))+"}";
            }
            public List<Control> Read(){
                return ReadIncludingSelection().Where(c=>c.Action!="observe").ToList();
            }
            public List<Control> ReadIncludingSelection(){
                window.Confirm(true);
                var root=AutomationElement.FromHandle(window.H);
                Check(root.Current.ProcessId==window.PidValue);
                Browse(root,0);
                var list=new List<Control>();
                foreach(var item in items){
                    if(time.ElapsedMilliseconds>6400||list.Count>=64){partial=true;break;}
                    try{list.Add(Control.Describe(window,item,zooms==1?zoom:null));}
                    catch(Refusal){}catch(ElementNotAvailableException){}catch(InvalidOperationException){}catch(COMException){}
                }
                window.Confirm(true);
                return list.Where(a=>list.Count(b=>a.Id==b.Id)==1).ToList();
            }
        }
        // UIA runs on the worker MTA. The passive layered form belongs to
        // a different STA and receives only measured points from that MTA.
        // Any changed HWND, display, foreground, or hit ends the overlay.
        sealed class Observer:IDisposable {
            readonly Window target;
            readonly int slot;
            readonly IntPtr foreground;
            readonly AutoResetEvent move=new AutoResetEvent(false),arrived=new AutoResetEvent(false);
            readonly Thread thread;
            volatile bool quit;
            Point goal;
            int purpose;
            long painted;
            public Observer(Window w,int lane,IntPtr original){
                target=w;slot=lane;foreground=original;
                thread=new Thread(Render);
                thread.SetApartmentState(ApartmentState.STA);
                thread.IsBackground=true;thread.Start();
            }
            bool VisiblePoint(Point point){
                if(quit||GetAsyncKeyState(27)<0||GetForegroundWindow()!=foreground||
                   !target.Area.Contains(point)||!DisplayTarget.Active.Work.Contains(point)||
                   Pid(target.H)!=target.PidValue||Visible(target.H)!=target.Area)return false;
                var hit=WindowFromPoint(point);
                return GetAncestor(hit,2)==target.H&&Pid(hit)==target.PidValue;
            }
            void Render(){
                try{
                    using(var marker=new Beacon("Reader "+(slot+1).ToString(Inv),slot)){
                        marker.RestrictObserver(Rectangle.Intersect(target.Area,DisplayTarget.Active.Work),VisiblePoint);
                        // WinForms can raise Activated for a window shown
                        // within its own GUI thread without making it the
                        // foreground window. Check the OS foreground handle.
                        marker.Activated+=delegate{if(GetForegroundWindow()!=foreground)quit=true;};
                        var life=Stopwatch.StartNew();
                        while(!quit&&life.ElapsedMilliseconds<2700){
                            if(!move.WaitOne(marker.Visible?0:10)){
                                if(marker.Visible){
                                    if(!VisiblePoint(marker.ObserverTip))break;
                                    Host.Frame();
                                }
                                continue;
                            }
                            Point destination=goal;
                            if(!VisiblePoint(destination))break;
                            int previous=marker.ObserverPaints;
                            long start=life.ElapsedMilliseconds;
                            int duration=marker.Aim(destination,start,purpose);
                            while(life.ElapsedMilliseconds-start<duration){
                                if(!VisiblePoint(marker.ObserverTip)||!VisiblePoint(destination))return;
                                Host.Frame();
                                if(quit||life.ElapsedMilliseconds>=2700)return;
                                marker.Tick(life.ElapsedMilliseconds);
                            }
                            marker.Tick(start+duration);
                            marker.Refresh();Host.Frame();
                            if(!marker.Visible||marker.ObserverTip!=destination||marker.ObserverPaints<=previous||
                               !IsWindowVisible(marker.Handle)||!VisiblePoint(destination))break;
                            // A painted destination is an observation, never
                            // a click. No Checked ripple or physical input.
                            Interlocked.Exchange(ref painted,Stopwatch.GetTimestamp());
                            arrived.Set();
                        }
                        marker.ClearTarget();
                    }
                }catch(Exception){
                    // A visual failure never upgrades a read into an action.
                }finally{quit=true;arrived.Set();}
            }
            public long Present(Control c){
                if(quit)return 0;
                Interlocked.Exchange(ref painted,0);
                goal=c.Point;
                purpose=c.Action=="write"?PointerMotion.Inspect:c.Action=="invoke"?PointerMotion.Quick:PointerMotion.Review;
                move.Set();
                return arrived.WaitOne(1300)?Interlocked.Read(ref painted):0;
            }
            public void FinishFrame(){
                // Keep the last observed point legible for at most 120 ms.
                // This is presentation only, outside the measured scan.
                long stamp=Interlocked.Read(ref painted);
                while(stamp>0&&!quit&&GetAsyncKeyState(27)>=0&&GetForegroundWindow()==foreground&&
                      Stopwatch.GetTimestamp()-stamp<Stopwatch.Frequency*120/1000)Thread.Sleep(6);
            }
            public void Dispose(){
                quit=true;move.Set();
                Check(thread.Join(1000),15);
                arrived.Dispose();move.Dispose();
            }
        }
        // Choose a small, representative subset of the controls already read.
        // The complete inventory remains in provider order. The reader number,
        // captions and clock do not influence the choice of control or timing.
        static int[] ReaderCoverage(Rectangle area,Point[] points,string[] roles){
            Check(area.Width>0&&area.Height>0&&points.Length==roles.Length&&points.Length<=64,6);
            var chosen=new List<int>();
            var kinds=new HashSet<string>(StringComparer.Ordinal);
            var center=new Point(area.Left+area.Width/2,area.Top+area.Height/2);
            Func<Point,Point,double> distance=(a,b)=>{
                double x=((double)a.X-b.X)/area.Width,y=((double)a.Y-b.Y)/area.Height;
                return x*x+y*y;
            };
            while(chosen.Count<6){
                int best=-1;
                double score=Double.NegativeInfinity;
                for(int i=0;i<points.Length;i++){
                    var point=points[i];
                    if(!area.Contains(point))continue;
                    double candidate;
                    if(chosen.Count==0)candidate=-distance(point,center);
                    else{
                        double separation=chosen.Min(j=>distance(point,points[j]));
                        if(separation==0)continue;
                        // Prefer a new control type over another cluster of
                        // near neighbors, without ignoring a distant region.
                        candidate=separation+(kinds.Contains(roles[i])?0:0.25*0.25);
                    }
                    if(candidate>score){best=i;score=candidate;}
                }
                if(best<0)break;
                chosen.Add(best);kinds.Add(roles[best]);
            }
            return chosen.ToArray();
        }
        static string Observe(Window target,int slot,bool show){
            Check(slot>=0&&slot<4,6);
            var foreground=GetForegroundWindow();
            long start=Stopwatch.GetTimestamp();
            var controls=new Scan(target).Read();
            long end=Stopwatch.GetTimestamp();
            var marks=new List<string>();
            if(show&&controls.Count>0&&foreground!=IntPtr.Zero&&foreground==GetForegroundWindow()){
                using(var marker=new Observer(target,slot,foreground)){
                    var area=Rectangle.Intersect(target.Area,DisplayTarget.Active.Work);
                    var order=ReaderCoverage(area,controls.Select(c=>c.Point).ToArray(),controls.Select(c=>c.RoleName).ToArray());
                    foreach(int index in order){
                        var c=controls[index];
                        if(GetForegroundWindow()!=foreground||GetAsyncKeyState(27)<0)break;
                        target.Confirm(true);
                        Check(Control.Describe(target,c.Element,c.Zoom).Id==c.Id,12);
                        long stamp=marker.Present(c);
                        if(stamp<=0)break;
                        Check(Control.Describe(target,c.Element,c.Zoom).Id==c.Id,12);
                        long elapsed=(stamp-start)*1000/Stopwatch.Frequency;
                        Check(elapsed>=0&&elapsed<=14500,15);
                        marks.Add("{\"id\":"+Q(c.Id)+",\"elapsed_ms\":"+elapsed+"}");
                    }
                    marker.FinishFrame();
                }
            }
            target.Confirm(true);
            return "{\"target\":"+Q(target.Id)+",\"slot\":"+slot+",\"overlay\":"+(show?"true":"false")+
                ",\"controls\":["+String.Join(",",controls.Select(c=>c.Json()))+
                "],\"marked\":["+String.Join(",",marks)+"],\"start_tick\":"+start+
                ",\"end_tick\":"+end+",\"hz\":"+Stopwatch.Frequency+"}";
        }
        static string Line(){
            var s=Console.ReadLine();Check(s!=null&&s.Length<=1024,6);return s;
        }
        static string Key(){
            var s=Line();Check(Digest.IsMatch(s),6);return s;
        }
        static string Body(string action,string data){
            Check(OneOf(action,"select|invoke|write|toggle|expand|collapse"),6);
            if(action!="write"){Check(data=="-",6);return "";}
            return Literal(data);
        }
        static string Literal(string data){
            var bytes=Convert.FromBase64String(data);
            var value=WorkUtf8.GetString(bytes);
            Check(Convert.ToBase64String(bytes)==data&&Plain(value),6);return value;
        }
        // Read-only veto. This does not return control text, grant input, or
        // obtain pixels. Incomplete traversal is not an all-clear signal.
        sealed class Exposure {
            readonly Window owner;
            readonly Stopwatch budget=Stopwatch.StartNew();
            int count;
            public Exposure(Window w){owner=w;}
            void Walk(AutomationElement node,int depth){
                Check(++count<=768&&depth<=28&&budget.ElapsedMilliseconds<4500);
                var info=node.Current;
                Check(info.ProcessId==owner.PidValue&&!info.IsPassword);
                var kind=info.ControlType;
                Check(kind!=ControlType.Edit&&kind!=ControlType.Document&&kind!=ControlType.ComboBox&&
                    (depth==0||kind!=ControlType.Window));
                object value;
                if(node.TryGetCurrentPattern(ValuePattern.Pattern,out value))
                    Check(((ValuePattern)value).Current.IsReadOnly);
                var name=info.Name??"";
                Check(name.Length<=192&&!Sensitive.IsMatch(name)&&
                    !Regex.IsMatch(name,@"\b(OTP|MFA|PIN|login|passphrase|authorize|code word|recovery key)\b",
                        RegexOptions.IgnoreCase|RegexOptions.CultureInvariant));
                var walker=TreeWalker.RawViewWalker;
                for(var next=walker.GetFirstChild(node);next!=null;next=walker.GetNextSibling(next))
                    Walk(next,depth+1);
            }
            public void Validate(){
                Check(GetForegroundWindow()==owner.H,10);
                owner.Confirm(true);
                Walk(AutomationElement.FromHandle(owner.H),0);
                Check(count>1&&budget.ElapsedMilliseconds<4500);
                owner.Confirm(true);Check(GetForegroundWindow()==owner.H,10);
            }
        }
        // Package-signed Store applications often lack a separately embedded
        // signature on the executable. Bind the actual OS package token, exact
        // installed version and protected executable path instead. Never use
        // a process name or a similar-looking package as evidence of trust.
        static string Family(string image){
            if(OneOf(image,"CalculatorApp.exe|Calculator.exe"))return "Microsoft.WindowsCalculator_8wekyb3d8bbwe";
            if(OneOf(image,"Time.exe|Clock.exe"))return "Microsoft.WindowsAlarms_8wekyb3d8bbwe";
            if(OneOf(image,"mspaint.exe|Paint.exe"))return "Microsoft.Paint_8wekyb3d8bbwe";
            return null;
        }
        static bool Same(string left,string right){return String.Equals(left,right,StringComparison.OrdinalIgnoreCase);}
        static bool SignedPackage(string signature,bool dev,bool framework,bool resources){
            return (signature=="Store"||signature=="System")&&!dev&&!framework&&!resources;
        }
        sealed class Package {
            public string FamilyName,FullName,Image,Location;
            public bool Match(string family,string full,string file){
                return FamilyName==family&&FullName==full&&Same(Location,file)&&
                    Same(Path.GetFileName(file),Image)&&Family(Image)==family;
            }
        }
        static Package Registration(string image){
            string family=Family(image);
            if(family==null)return null;
            return RegistrationFor(image,family,Same(image,"mspaint.exe")?@"PaintApp\mspaint.exe":image);
        }
        static Package RegistrationFor(string image,string family,string relative){
            // .NET Framework's built-in WinRT projection. Fixed runtime types,
            // no external assembly paths or user-provided reflection names.
            const string metadata=", Windows.ApplicationModel, ContentType=WindowsRuntime";
            var ai=Type.GetType("Windows.ApplicationModel.AppInfo"+metadata,true);
            var pk=Type.GetType("Windows.ApplicationModel.Package"+metadata,true);
            var pi=Type.GetType("Windows.ApplicationModel.PackageId"+metadata,true);
            var aumid=family+"!App";
            var info=ai.GetMethod("GetFromAppUserModelId").Invoke(null,new object[]{aumid});
            if(info==null||(string)ai.GetProperty("AppUserModelId").GetValue(info,null)!=aumid||
                (string)ai.GetProperty("PackageFamilyName").GetValue(info,null)!=family)return null;
            var package=ai.GetProperty("Package").GetValue(info,null);
            if(package==null||!SignedPackage(pk.GetProperty("SignatureKind").GetValue(package,null).ToString(),
                (bool)pk.GetProperty("IsDevelopmentMode").GetValue(package,null),
                (bool)pk.GetProperty("IsFramework").GetValue(package,null),
                (bool)pk.GetProperty("IsResourcePackage").GetValue(package,null)))return null;
            var identity=pk.GetProperty("Id").GetValue(package,null);
            if((string)pi.GetProperty("FamilyName").GetValue(identity,null)!=family)return null;
            var full=(string)pi.GetProperty("FullName").GetValue(identity,null);
            var root=(string)pk.GetProperty("EffectivePath").GetValue(package,null);
            var resolved=new StringBuilder(1024);uint size=(uint)resolved.Capacity;
            if(String.IsNullOrEmpty(full)||String.IsNullOrEmpty(root)||root.Length<4||root[1]!=':'||root[2]!='\\'||
                GetDriveType(root.Substring(0,3))!=3||!Same(Path.GetFileName(root),full)||
                GetPackagePathByFullName(full,ref size,resolved)!=0||!Same(resolved.ToString(),root))return null;
            var executable=Path.Combine(root,relative);
            if(!File.Exists(executable)||!Same(Path.GetFullPath(executable),executable))return null;
            for(var p=executable;p!=null;p=Path.GetDirectoryName(p))
                if(((int)File.GetAttributes(p)&0x541400)!=0)return null;
            return new Package{FamilyName=family,FullName=full,Image=image,Location=executable};
        }
        static bool CaptureIdentity(Window w){
            var registration=Registration(w.Image);
            return ProcessPackage(w,registration,false);
        }
        static bool ProcessPackage(Window w,Package registration,bool editor){
            if(registration==null)return false;
            IntPtr handle=OpenProcess(0x1000,false,w.PidValue);
            if(handle==IntPtr.Zero)return false;
            try{
                var actual=new StringBuilder(256);uint size=(uint)actual.Capacity;
                var full=new StringBuilder(256);uint length=(uint)full.Capacity;
                return GetPackageFamilyName(handle,ref size,actual)==0&&
                    GetPackageFullName(handle,ref length,full)==0&&
                    (editor?actual.ToString()=="Microsoft.WindowsNotepad_8wekyb3d8bbwe"&&
                        registration.FamilyName==actual.ToString()&&registration.FullName==full.ToString()&&
                        Same(registration.Location,w.PathName)&&Same(w.Image,"notepad.exe"):
                        registration.Match(actual.ToString(),full.ToString(),w.PathName));
            }finally{CloseHandle(handle);}
        }
        static string CaptureCheck(string id){
            var h=GetForegroundWindow();
            Check(h!=IntPtr.Zero,10);
            Interlocked.Exchange(ref handoff,h.ToInt64());
            var w=Window.Describe(h);
            Check(w.Id==id,12);
            Check(CaptureIdentity(w));
            DisplayTarget.Active.ValidateWindow(h);
            new Exposure(w).Validate();
            return "{\"id\":"+Q(id)+"}";
        }
        // Dedicated local comparison. No clipboard, selection-changing
        // operations, screen capture, model prompts or arbitrary document reads.
        [StructLayout(LayoutKind.Sequential)]
        struct GuiThread {
            public int size,flags;
            public IntPtr active,focus,capture,menu,move,caret;
            public Bounds rect;
        }
        [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(int thread,ref GuiThread info);
        [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr child,out Bounds rect);
        [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr child,ref Point at);
        [DllImport("user32.dll",EntryPoint="GetWindowLongW",ExactSpelling=true)]
        static extern int WindowStyle(IntPtr window,int index);
        static bool Editor(Window w){
            if(Same(w.Image,"notepad++.exe"))
                return w.ClassName=="Notepad++"&&Trusted(w.PathName)&&EditorIdentity(w.PathName);
            if(!Same(w.Image,"notepad.exe")||!Same(w.ClassName,"Notepad"))return false;
            if(Same(w.PathName,Path.Combine(Environment.SystemDirectory,"notepad.exe")))
                return Trusted(w.PathName);
            var registration=RegistrationFor(w.Image,"Microsoft.WindowsNotepad_8wekyb3d8bbwe",@"Notepad\Notepad.exe");
            return ProcessPackage(w,registration,true);
        }
        static bool EditorClass(string image,string name){
            if(Same(image,"notepad++.exe"))return name=="Scintilla";
            return Same(image,"notepad.exe")&&OneOf(name,"Edit|RichEditD2DPT|RichEdit20W|RICHEDIT50W");
        }
        static IntPtr FocusedEditor(Window w){
            w.Confirm(true);
            Check(GetForegroundWindow()==w.H,10);
            int pid;
            int thread=GetWindowThreadProcessId(w.H,out pid);
            var gui=new GuiThread{size=Marshal.SizeOf(typeof(GuiThread))};
            Check(thread!=0&&pid==w.PidValue&&GetGUIThreadInfo(thread,ref gui)&&gui.active==w.H&&
                gui.capture==IntPtr.Zero&&gui.menu==IntPtr.Zero&&gui.move==IntPtr.Zero,10);
            var child=gui.focus;
            Check(child!=IntPtr.Zero&&Pid(child)==pid&&GetAncestor(child,2)==w.H&&
                IsWindowVisible(child)&&IsWindowEnabled(child)&&EditorClass(w.Image,Class(child)));
            if(Same(w.Image,"notepad.exe")){
                int style=WindowStyle(child,-16);
                IntPtr password;
                Check(style!=0&&(style&0x20)==0&&
                    QueryTab(child,0x00D2,IntPtr.Zero,IntPtr.Zero,0x22,100,out password)!=IntPtr.Zero&&
                    password==IntPtr.Zero); // ES_PASSWORD and EM_GETPASSWORDCHAR
            }
            return child;
        }
        static int SelectionLines(string value){
            return 1+Regex.Matches(value,@"\r\n|\n|\r").Count;
        }
        static bool AcceptSelection(string value){
            if(String.IsNullOrWhiteSpace(value)||value.Length>4096||WorkUtf8.GetByteCount(value)>4096||
                SelectionLines(value)>32||Sensitive.IsMatch(value))return false;
            // Defense in depth. The primary boundary is that raw characters
            // cannot be returned, even when a secret has no recognizable form.
            return !Regex.IsMatch(value,@"[^\p{L}\p{M}\p{Nd} ,.'’“”!?()\-–—\r\n\t]|[\p{L}\p{Nd}]\.[\p{L}]|\p{Nd}{6}|[\p{L}\p{Nd}]{28}|"+
                @"\b(otp|mfa|pin|passphrase|recovery|authorization|bearer|oauth|access key|api key|private key|ssh|seed phrase|passwords?|credentials?|iban|ssn|social security|account number|passwd|cvv|routing number|contraseña|passwort|mot de passe)\b",
                RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
        }
        static string SelectionMac(string key,string value){
            var secret=Encoding.ASCII.GetBytes(key);
            var bytes=WorkUtf8.GetBytes(value);
            try{
                using(var mac=new System.Security.Cryptography.HMACSHA256(secret)){
                    return BitConverter.ToString(mac.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();
                }
            }finally{Array.Clear(bytes,0,bytes.Length);Array.Clear(secret,0,secret.Length);}
        }
        static bool Includes(TextPatternRange outer,TextPatternRange inner){
            return outer.CompareEndpoints(TextPatternRangeEndpoint.Start,inner,TextPatternRangeEndpoint.Start)<=0&&
                   outer.CompareEndpoints(TextPatternRangeEndpoint.End,inner,TextPatternRangeEndpoint.End)>=0;
        }
        // UIA visible ranges may include the first and last *partially*
        // visible lines. Reject every returned fragment touching a client
        // boundary, including cropped text at horizontal scroll edges.
        static bool Interior(Rectangle editor,Rectangle pixels){
            return pixels.Width>0&&pixels.Height>0&&pixels.Left>editor.Left&&pixels.Top>editor.Top&&
                pixels.Right<editor.Right&&pixels.Bottom<editor.Bottom;
        }
        static bool SelectionVisible(Window w,Rectangle area){
            if(GetForegroundWindow()!=w.H||!w.Area.Contains(area)||!DisplayTarget.Active.Work.Contains(area))return false;
            IntPtr above=w.H;
            for(int i=0;i<256;i++){
                above=GetWindow(above,3);
                if(above==IntPtr.Zero)return true;
                if(!IsWindowVisible(above)||IsIconic(above))continue;
                Bounds r;
                if(!GetWindowRect(above,out r))return false;
                if(!area.IntersectsWith(r.Rect()))continue;
                int cloaked;
                if(DwmGetWindowAttribute(above,14,out cloaked,4)!=0||cloaked==0)return false;
            }
            return false;
        }
        sealed class Selection {
            readonly Window owner;
            readonly IntPtr child;
            readonly AutomationElement element;
            readonly string runtime;
            readonly TextPattern pattern;
            TextPatternRange range;
            string layout;
            Selection(Window w){
                owner=w;
                child=FocusedEditor(w);
                element=AutomationElement.FromHandle(child);
                runtime=NativeId(element);
                CheckEditor();
                pattern=(TextPattern)element.GetCurrentPattern(TextPattern.Pattern);
            }
            void CheckEditor(){
                Check(FocusedEditor(owner)==child,12);
                var info=element.Current;
                Check(info.ProcessId==owner.PidValue&&info.NativeWindowHandle==child.ToInt32()&&
                    info.HasKeyboardFocus&&info.IsEnabled&&!info.IsPassword&&!info.IsOffscreen&&
                    (info.ControlType==ControlType.Document||info.ControlType==ControlType.Edit)&&
                    NativeId(element)==runtime);
            }
            void CheckRange(){
                CheckEditor();
                var selections=pattern.GetSelection();
                Check(selections!=null&&selections.Length==1);
                var current=selections[0];
                Check(current.CompareEndpoints(TextPatternRangeEndpoint.Start,current,TextPatternRangeEndpoint.End)<0);
                if(range==null)range=current.Clone();
                else Check(range.Compare(current),12);
                // Missing/mixed attributes cannot establish absence of hidden text.
                Check(Object.Equals(current.GetAttributeValue(TextPattern.IsHiddenAttribute),false));
                var visible=pattern.GetVisibleRanges();
                Check(visible!=null&&visible.Length>0&&visible.Length<=128&&visible.Any(v=>Includes(v,current)));
                var rectangles=current.GetBoundingRectangles();
                Check(rectangles!=null&&rectangles.Length>=1&&rectangles.Length<=64);
                var bounds=element.Current.BoundingRectangle;
                Bounds client;Point origin=Point.Empty;
                Check(GetClientRect(child,out client)&&ClientToScreen(child,ref origin),10);
                var view=client.Rect();view.Offset(origin);
                Rectangle all=Rectangle.Empty;
                var parts=new List<string>();
                foreach(var r in rectangles){
                    Check(!r.IsEmpty&&r.Width>0&&r.Height>0&&r.Width<=65535&&r.Height<=65535&&bounds.Contains(r));
                    var pixels=Rectangle.FromLTRB(checked((int)Math.Floor(r.Left)),checked((int)Math.Floor(r.Top)),
                        checked((int)Math.Ceiling(r.Right)),checked((int)Math.Ceiling(r.Bottom)));
                    Check(Interior(view,pixels),10);
                    foreach(int x in new[]{pixels.Left,pixels.Right-1})
                        foreach(int y in new[]{pixels.Top,pixels.Bottom-1})
                            Check(WindowFromPoint(new Point(x,y))==child,10);
                    var mid=new Point(pixels.Left+pixels.Width/2,pixels.Top+pixels.Height/2);
                    Check(WindowFromPoint(mid)==child&&Hit(owner,element,mid),10);
                    Check(Includes(current,pattern.RangeFromPoint(new System.Windows.Point(mid.X,mid.Y))));
                    all=all.IsEmpty?pixels:Rectangle.Union(all,pixels);
                    parts.Add(Pin(r.X,r.Y,r.Width,r.Height));
                }
                Check(SelectionVisible(owner,all),10);
                var geometry=String.Join(".",parts);
                if(layout==null)layout=geometry;
                else Check(layout==geometry,12);
                CheckEditor();
            }
            string Read(string key){
                CheckRange();
                string value=range.GetText(4097);
                Check(AcceptSelection(value));
                CheckRange();
                Check(String.Equals(value,range.GetText(4097),StringComparison.Ordinal),12);
                CheckRange();
                return "{\"id\":"+Q(owner.Id)+",\"mac\":"+Q(SelectionMac(key,value))+
                    ",\"bytes\":"+WorkUtf8.GetByteCount(value).ToString(Inv)+",\"lines\":"+SelectionLines(value).ToString(Inv)+"}";
            }
            public static string Compare(Window w,string key){
                Check(Editor(w));
                Handoff(w);
                return new Selection(w).Read(key);
            }
        }
        static string Request(string mode){
            if(mode=="access-grid-probe"||mode=="access-grid-read")return GridRequest(mode=="access-grid-read");
            if(mode=="access-layout-probe"||mode=="access-layout-apply")
                return LayoutRequest(mode=="access-layout-apply");
            bool mark=mode=="access-run-mark";
            bool list=mode=="access-list",run=mode=="access-run"||mark,propose=mode=="access-propose";
            bool observe=mode=="access-observe",selection=mode=="access-selection";
            Check(list||run||propose||observe||selection||mode=="access-inspect"||mode=="access-capture-check",6);
            string id=list?null:Key(),control=run?Key():null,action=run?Line():null,data=run?Body(action,Line()):null;
            string secret=selection?Key():null;
            string lane=observe?Line():null,show=observe?Line():null;
            Check(!observe||(lane.Length==1&&lane[0]>='0'&&lane[0]<='3'&&(show=="0"||show=="1")),6);
            string label=propose?Literal(Line()):null;
            Check(!propose||ExactCaption(label),6);
            Check(!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")),11);
            DisplayTarget.Select(true);
            var cancel=new Thread(delegate(){
                try{if(Console.ReadLine()!=null||run)Environment.Exit(5);}catch{Environment.Exit(5);}
            });
            cancel.IsBackground=true;cancel.Start();
            if(mode=="access-capture-check")return CaptureCheck(id);
            var windows=Windows();
            if(list)return "["+String.Join(",",windows.Select(w=>w.Json()))+"]";
            var target=windows.SingleOrDefault(w=>w.Id==id);
            Check(target!=null,12);
            if(selection)return Selection.Compare(target,secret);
            Check(Family(target.Image)!=null?CaptureIdentity(target):Trusted(target.PathName));
            if(Same(target.Image,"notepad++.exe"))Check(EditorIdentity(target.PathName));
            if(observe)return Observe(target,lane[0]-'0',show=="1");
            if(propose)return new Scan(target).Propose(label);
            if(run){
                CheckNotHosted(target);
                try{Handoff(target);}catch(Refusal ex){
                    if(ex.Code==10||ex.Code==12)throw new Refusal(16);
                    throw;
                }
            }
            var controls=new Scan(target).ReadIncludingSelection();
            if(!run)return "["+String.Join(",",controls.Select(c=>c.Json()))+"]";
            var selected=controls.SingleOrDefault(c=>c.Action!="observe"&&c.Id==control&&c.Action==action);
            // This refusal is possible only before the first pattern call.
            Check(selected!=null,16);
            return selected.Execute(target,data,mark);
        }
        public static int Run(string mode){
            var watchdog=new Thread(delegate(){
                var wait=Stopwatch.StartNew();
                for(;;){
                    if(GetAsyncKeyState(27)<0)Environment.Exit(5);
                    var owner=Interlocked.Read(ref handoff);
                    if(owner!=0&&GetForegroundWindow().ToInt64()!=owner)Environment.Exit(10);
                    if(wait.ElapsedMilliseconds>(mode=="access-run"||mode=="access-run-mark"||mode=="access-selection"?24500:14500))Environment.Exit(15);
                    Thread.Sleep(12);
                }
            });
            watchdog.IsBackground=true;watchdog.Start();
            int result=6;
            var worker=new Thread(delegate(){
                try{
                    Thread.CurrentThread.CurrentCulture=Inv;
                    Console.OutputEncoding=WorkUtf8;
                    Console.WriteLine(Request(mode));Console.Out.Flush();result=0;
                }
                catch(DisplayUnavailable){result=11;}
                catch(Refusal ex){result=ex.Code;}
                catch(ElementNotAvailableException){result=12;}
                catch(Exception){result=6;}
            });
            worker.SetApartmentState(ApartmentState.MTA);
            worker.Start();worker.Join();return result;
        }
    }
}
