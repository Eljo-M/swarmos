// SPDX-License-Identifier: MIT
// Two fixed Office operations against new, dedicated COM instances. A show
// observation describes a measured native range, never an injected click.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Xml;
using Microsoft.Win32;

static partial class Host {
    static partial class Office {
        sealed class Failure : Exception {
            public readonly int Code;
            public Failure(int code){Code=code;}
        }
        static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
        static readonly string[] Names={"EXCEL","WINWORD","POWERPNT"};
        static readonly string[] Classes={"{00024500-0000-0000-C000-000000000046}","{000209FF-0000-0000-C000-000000000046}","{91493441-5A91-11CF-8700-00AA0060263B}"};
        static readonly string[] Files={"Table.xlsx","Brief.docx"};
        static readonly object Gate=new object();
        static volatile int stopped;
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd,out int pid);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Bounds rect);
        delegate bool Visit(IntPtr hwnd,IntPtr data);
        [DllImport("user32.dll")] static extern bool EnumWindows(Visit callback,IntPtr data);
        [StructLayout(LayoutKind.Sequential)] struct Bounds { public int left,top,right,bottom; }

        static void Stop(int reason){lock(Gate){if(stopped==0)stopped=reason;}}
        static void Check(){
            if(stopped!=0)throw new Failure(stopped);
            DisplayTarget.Active.Check();
        }
        static void Emit(int i,string body){
            lock(Gate){
                Check();
                Console.WriteLine("office|"+i+"|"+body);
                Console.Out.Flush();
            }
        }
        static bool Local(string path){
            if(!Path.IsPathRooted(path)||path.StartsWith(@"\\",StringComparison.Ordinal)||
                new DriveInfo(Path.GetPathRoot(path)).DriveType!=DriveType.Fixed)return false;
            for(string p=path;p!=null;p=Path.GetDirectoryName(p))
                if(((int)File.GetAttributes(p)&0x541400)!=0)return false;
            return true;
        }
        // Inspect the certificate actually accepted for this file, not a
        // detached subject string or another embedded countersignature.
        [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
        struct TrustFile {public int Size;public string Path;public IntPtr Handle,Subject;}
        [StructLayout(LayoutKind.Sequential)]
        struct TrustData {
            public int Size;public IntPtr Policy,Sip;public int UI,Revoke,Choice;
            public IntPtr File;public int StateAction;public IntPtr State,URL;
            public int Flags,Context;public IntPtr Settings;
        }
        [StructLayout(LayoutKind.Sequential)]
        struct CertHeader {public uint Size;public IntPtr Context;}
        [DllImport("wintrust.dll",ExactSpelling=true)]
        static extern int WinVerifyTrust(IntPtr hwnd,ref Guid policy,ref TrustData data);
        [DllImport("wintrust.dll",ExactSpelling=true)]
        static extern IntPtr WTHelperProvDataFromStateData(IntPtr state);
        [DllImport("wintrust.dll",ExactSpelling=true)]
        static extern IntPtr WTHelperGetProvSignerFromChain(IntPtr data,uint index,bool counter,uint counterIndex);
        [DllImport("wintrust.dll",ExactSpelling=true)]
        static extern IntPtr WTHelperGetProvCertFromChain(IntPtr signer,uint index);
        static bool OfficeVersion(int slot,FileVersionInfo info){
            return info.FileMajorPart==16&&info.CompanyName=="Microsoft Corporation"&&
                info.ProductName=="Microsoft Office"&&
                String.Equals(info.OriginalFilename,Names[slot]+".exe",StringComparison.OrdinalIgnoreCase)&&
                String.Equals(info.InternalName,Names[slot],StringComparison.OrdinalIgnoreCase);
        }
        static bool Publisher(FileStream file,int slot){
            var policy=new Guid("00AAC56B-CD44-11d0-8CC2-00C04FC295EE");
            var input=new TrustFile{Size=Marshal.SizeOf(typeof(TrustFile)),Path=file.Name,
                Handle=file.SafeFileHandle.DangerousGetHandle()};
            var ptr=Marshal.AllocHGlobal(input.Size);
            try{
                Marshal.StructureToPtr(input,ptr,false);
                // WTD_UI_NONE, WTD_CHOICE_FILE, WTD_STATEACTION_VERIFY and
                // WTD_CACHE_ONLY_URL_RETRIEVAL. Do not prompt or fetch trust data.
                var data=new TrustData{Size=Marshal.SizeOf(typeof(TrustData)),UI=2,Choice=1,
                    StateAction=1,File=ptr,Flags=0x1000};
                try{
                    if(WinVerifyTrust(new IntPtr(-1),ref policy,ref data)!=0||data.State==IntPtr.Zero)return false;
                    var provider=WTHelperProvDataFromStateData(data.State);
                    if(provider==IntPtr.Zero)return false;
                    var signer=WTHelperGetProvSignerFromChain(provider,0,false,0);
                    if(signer==IntPtr.Zero)return false;
                    var entry=WTHelperGetProvCertFromChain(signer,0);
                    if(entry==IntPtr.Zero||Marshal.ReadInt32(entry)<Marshal.SizeOf(typeof(CertHeader)))return false;
                    var header=(CertHeader)Marshal.PtrToStructure(entry,typeof(CertHeader));
                    if(header.Context==IntPtr.Zero)return false;
                    using(var cert=new X509Certificate2(header.Context)){
                        var lines=cert.SubjectName.Decode(X500DistinguishedNameFlags.UseNewLines)
                            .Split(new[]{'\r','\n'},StringSplitOptions.RemoveEmptyEntries);
                        return cert.GetNameInfo(X509NameType.SimpleName,false)=="Microsoft Corporation"&&
                            lines.Contains("O=Microsoft Corporation")&&OfficeVersion(slot,FileVersionInfo.GetVersionInfo(file.Name));
                    }
                }finally{
                    if(data.State!=IntPtr.Zero){data.StateAction=2;WinVerifyTrust(new IntPtr(-1),ref policy,ref data);}
                    Marshal.DestroyStructure(ptr,typeof(TrustFile));
                    GC.KeepAlive(file);
                }
            }finally{Marshal.FreeHGlobal(ptr);}
        }
        static bool MustYield(bool live,bool foreground,bool visible,bool modal){
            return foreground||modal||(!live&&visible);
        }
        static bool Exposed(int pid){
            // Never query another application's title or controls. Limit
            // visibility checks to top-level windows of the new COM process.
            int fg;
            if(GetWindowThreadProcessId(GetForegroundWindow(),out fg)!=0&&fg==pid)return true;
            return !EnumWindows(delegate(IntPtr hwnd,IntPtr _){
                int p;
                return GetWindowThreadProcessId(hwnd,out p)==0||p!=pid||!IsWindowVisible(hwnd);
            },IntPtr.Zero);
        }
        static string Installed(int slot){
            // Use the machine registration for Office16 only. Do not instantiate
            // a per-user COM class or trust a PATH search.
            string key=@"CLSID\"+Classes[slot];
            using(var user=Registry.CurrentUser.OpenSubKey(@"Software\Classes\"+key))
                if(user!=null)return null;
            using(var machine=Registry.LocalMachine.OpenSubKey(@"SOFTWARE\Classes\"+key+@"\LocalServer32"))
            using(var merged=Registry.ClassesRoot.OpenSubKey(key+@"\LocalServer32")){
                string line=machine==null?null:machine.GetValue(null) as string;
                if(String.IsNullOrEmpty(line)||merged==null||line!=(string)merged.GetValue(null))return null;
                foreach(var root in new[]{Environment.SpecialFolder.ProgramFiles,Environment.SpecialFolder.ProgramFilesX86}){
                    string home=Environment.GetFolderPath(root);
                    if(String.IsNullOrEmpty(home))continue;
                    foreach(string folder in new[]{@"Microsoft Office\Root\Office16",@"Microsoft Office\Office16"}){
                        string path=Path.Combine(home,folder,Names[slot]+".EXE");
                        if((String.Equals(line,path+" /automation",StringComparison.OrdinalIgnoreCase)||
                            String.Equals(line,"\""+path+"\" /automation",StringComparison.OrdinalIgnoreCase))&&
                            File.Exists(path)&&Local(path)){
                            using(var file=File.Open(path,FileMode.Open,FileAccess.Read,FileShare.Read))
                                if(Publisher(file,slot))return path;
                        }
                    }
                }
            }
            return null;
        }
        static string State(int i){
            try{
                if(Installed(i)==null)return "missing";
                var processes=Process.GetProcessesByName(Names[i]);
                try{return processes.Length==0?"ready":"running";}
                finally{foreach(var p in processes)p.Dispose();}
            }catch{return "missing";}
        }
        public static int Status(){
            Console.WriteLine("{\"excel\":\""+State(0)+"\",\"word\":\""+State(1)+"\"}");
            return 0;
        }
        static void Ready(int slot){
            switch(State(slot)){
                case "running":throw new Failure(12);
                case "ready":return;
                default:throw new Failure(13);
            }
        }
        static string Decode(string line){
            if(line=="-")return null;
            Ensure(!String.IsNullOrEmpty(line)&&line.Length<=64000);
            var bytes=Convert.FromBase64String(line);
            Ensure(line==Convert.ToBase64String(bytes));
            var value=Utf8.GetString(bytes);
            Ensure(PlainWorkText(value));
            return value;
        }
        const string Reconciled="reference\tstatement\tledger\tdelta\tstatus\n";
        static long? Cents(string raw){
            if(raw=="")return null;
            Ensure(raw!="-0.00"&&Regex.IsMatch(raw,@"\A-?(?:0|[1-9][0-9]{0,12})\.[0-9]{2}\z"));
            return Int64.Parse(raw.Replace(".",""),NumberStyles.AllowLeadingSign,CultureInfo.InvariantCulture);
        }
        static object[,] Reconciliation(string value){
            Ensure(value.Length<=16000&&value.EndsWith("\n",StringComparison.Ordinal));
            var rows=value.Substring(0,value.Length-1).Split('\n');
            Ensure(rows.Length>=2&&rows.Length<=101);
            var cells=new object[rows.Length,5];
            var header=rows[0].Split('\t');
            for(int i=0;i<5;i++)cells[0,i]=header[i];
            string previous=null;
            for(int i=1;i<rows.Length;i++){
                var f=rows[i].Split('\t');
                Ensure(f.Length==5&&Regex.IsMatch(f[0],@"\A[A-Za-z0-9][A-Za-z0-9._-]{0,47}\z")&&
                    !Regex.IsMatch(f[0],@"_[xX][0-9A-Fa-f]{4}_")&&
                    String.CompareOrdinal(previous,f[0])<0);
                cells[i,0]=previous=f[0];
                long? left=Cents(f[1]),right=Cents(f[2]),difference=Cents(f[3]);
                if(left.HasValue&&right.HasValue){
                    Ensure(difference==left-right&&f[4]==(difference==0?"matched":"variance"));
                }else{
                    Ensure(!difference.HasValue&&f[4]==(left.HasValue?"statement_only":right.HasValue?"ledger_only":"duplicate"));
                }
                var numbers=new[]{left,right,difference};
                for(int j=0;j<3;j++){
                    if(!numbers[j].HasValue)continue;
                    decimal amount=numbers[j].Value/100m;
                    double number=(double)amount;
                    Ensure((decimal)number==amount);
                    cells[i,j+1]=number;
                }
                cells[i,4]=f[4];
            }
            return cells;
        }
        static object[,] Table(string value){
            if(value.StartsWith(Reconciled,StringComparison.Ordinal))return Reconciliation(value);
            var rows=new WorkInput("Analyst","table",value).Rows;
            var cells=new object[rows.Count+1,4];
            for(int j=0;j<4;j++)cells[0,j]=Headers[j];
            for(int i=0;i<rows.Count;i++){
                for(int j=0;j<4;j++){
                    string raw=rows[i][j];
                    if(raw=="")continue;
                    // Only doubles are assigned to data cells. Refuse precision
                    // loss rather than coercing long decimal strings in Excel.
                    decimal expected=Decimal.Parse(raw,NumberStyles.AllowLeadingSign|NumberStyles.AllowDecimalPoint,CultureInfo.InvariantCulture);
                    double number=(double)expected;
                    Ensure((decimal)number==expected);
                    cells[i+1,j]=number;
                }
            }
            return cells;
        }
        static bool SameTable(object[,] actual,object[,] expected){
            if(actual==null||actual.GetLength(0)!=expected.GetLength(0)||actual.GetLength(1)!=expected.GetLength(1))return false;
            for(int i=0;i<expected.GetLength(0);i++)for(int j=0;j<expected.GetLength(1);j++){
                object a=actual[actual.GetLowerBound(0)+i,actual.GetLowerBound(1)+j],b=expected[i,j];
                if(!Object.Equals(a,b))return false;
            }
            return true;
        }
        static void CheckPackage(FileStream stream,int slot){
            Ensure(stream.Length>0&&stream.Length<=8*1024*1024);
            using(var zip=new ZipArchive(stream,ZipArchiveMode.Read,true)){
                Ensure(zip.Entries.Count<=256&&zip.GetEntry(slot==0?"xl/workbook.xml":"word/document.xml")!=null);
                long total=0;
                foreach(var e in zip.Entries){
                    string name=e.FullName.ToLowerInvariant();
                    Ensure(e.Length<=16*1024*1024&&(total+=e.Length)<=32*1024*1024&&
                        !name.Contains("vbaproject")&&!name.Contains("macrosheet")&&!name.Contains("externallinks")&&
                        !name.Contains("activex")&&!name.Contains("embeddings")&&!name.Contains("connections.xml"));
                    if(!name.EndsWith(".rels",StringComparison.Ordinal)&&!name.EndsWith(".xml",StringComparison.Ordinal))continue;
                    var settings=new XmlReaderSettings{DtdProcessing=DtdProcessing.Prohibit,XmlResolver=null,
                        MaxCharactersInDocument=16*1024*1024,CloseInput=true};
                    using(var reader=XmlReader.Create(e.Open(),settings)){
                        while(reader.Read()){
                            if(reader.NodeType!=XmlNodeType.Element)continue;
                            switch(reader.LocalName){
                                case "Relationship":
                                    string mode=reader.GetAttribute("TargetMode");
                                    string target=reader.GetAttribute("Target");
                                    Ensure((mode==null||mode=="Internal")&&!String.IsNullOrEmpty(target)&&
                                        !target.Contains(":")&&!target.Contains("\\")&&!target.StartsWith("//",StringComparison.Ordinal));
                                    break;
                                case "Override":case "Default":
                                    string kind=reader.GetAttribute("ContentType");
                                    Ensure(kind==null||kind.IndexOf("macroEnabled",StringComparison.OrdinalIgnoreCase)<0);
                                    break;
                                case "f":case "formula":case "definedName":case "instrText":
                                case "fldSimple":case "fldChar":case "hyperlink":case "altChunk":
                                    throw new InvalidDataException();
                            }
                        }
                    }
                }
            }
            stream.Position=0;
        }
        static string Digest(FileStream file){
            file.Position=0;
            using(var sha=System.Security.Cryptography.SHA256.Create())
                return BitConverter.ToString(sha.ComputeHash(file)).Replace("-","").ToLowerInvariant();
        }
        // A point is just a candidate until Office maps it back to the exact
        // owned range. Never estimate offsets from the ribbon or window frame.
        static bool Candidate(Rectangle tile,int x,int y,int width,int height,out Point point){
            point=Point.Empty;
            if(width<2||height<2||width>65535||height>65535)return false;
            long midX=(long)x+width/2,midY=(long)y+height/2;
            if(midX<tile.Left||midX>=tile.Right||midY<tile.Top||midY>=tile.Bottom)return false;
            point=new Point((int)midX,(int)midY);
            return true;
        }
        static bool InFragment(int start,int end,int first,int last){
            return start>=0&&start<end&&first>=start&&first<end&&last>=first&&last<=end;
        }
        // GetPoint refuses ranges extending offscreen. Probe a small, complete
        // visible text fragment without selecting, scrolling, or moving focus.
        static int FragmentEnd(string value,int start){
            int end=start;
            while(end<value.Length&&end-start<14&&value[end]!='\r'&&value[end]!='\n'){
                end+=Char.IsSurrogatePair(value,end)?2:1;
            }
            return end;
        }
        // One RCW owner per worker STA. Never acquire the running object table.
        sealed class Lane : IDisposable {
            readonly int slot;
            readonly string text;
            readonly bool live;
            readonly Rectangle tile;
            readonly string destination;
            readonly object[,] expected;
            readonly List<object> refs=new List<object>();
            dynamic app,collection,doc,window;
            Process owner;
            IntPtr handle;
            Beacon marker;
            public string Phase="preflight";
            bool adopted,waited;
            volatile bool retained;
            volatile int backgroundPid;
            readonly bool diagnostics=Environment.GetEnvironmentVariable("SWARM_OFFICE_DIAGNOSTICS")=="1";
            enum Probe { Ready,Pane,Window,Fragment,Covered,Outside,WrongOwner,NoRange,WrongRange,
                Waiting,Resumed,Obstructed,Disabled,
                ComUnavailable,Unsupported,NotVisible,Unstable,Confirmed,Skipped }
            void Diagnostic(Probe state){
                // Only enum categories are allowed. Never record user content,
                // workbook addresses, window handles, process IDs or exceptions.
                if(diagnostics)Console.Error.WriteLine("probe|"+slot+"|"+state);
            }
            readonly bool excel;
            public Lane(int index,string body,bool show,Rectangle target){
                slot=index;text=body;live=show;tile=target;excel=slot==0;
                if(excel)expected=Table(text);
                destination=Path.GetFullPath(Files[slot]);
                Ensure(destination.Length<=205&&!File.Exists(destination)&&!Directory.Exists(destination));
            }
            dynamic Own(object value){
                Ensure(value!=null&&Marshal.IsComObject(value));
                if(!refs.Any(r=>Object.ReferenceEquals(value,r)))refs.Add(value);
                return value;
            }
            public void Watch(){
                // The supervising thread only checks HWND metadata. It must
                // never marshal into a busy COM apartment or dismiss a dialog.
                int pid=backgroundPid;
                if(pid!=0&&Office.Exposed(pid)&&backgroundPid==pid){
                    retained=true;
                    Stop(10);
                }
            }
            bool TakenOver(){
                if(owner==null||owner.HasExited)return true;
                int pid;
                bool foreground=GetWindowThreadProcessId(GetForegroundWindow(),out pid)!=0&&pid==owner.Id;
                bool modal=handle!=IntPtr.Zero&&IsWindowVisible(handle)&&!IsWindowEnabled(handle);
                bool exposed=!live&&(Office.Exposed(owner.Id)||(bool)app.Visible);
                return retained||MustYield(live,foreground,exposed,modal);
            }
            void YieldIfFocused(){
                if(!TakenOver())return;
                // The operator clicked this instance. Never force-close an
                // interactive document, even on cancellation or failed save.
                retained=true;
                if(live&&excel&&handle!=IntPtr.Zero&&IsWindowEnabled(handle)){app.EnableEvents=true;app.UserControl=true;}
                throw new Failure(10);
            }
            void VerifyOwner(){
                Check();
                if(owner==null||owner.HasExited||!adopted)throw new Failure(14);
                if(handle!=IntPtr.Zero){
                    int pid;
                    if(GetWindowThreadProcessId(handle,out pid)==0||pid!=owner.Id)throw new Failure(14);
                }
                YieldIfFocused();
                if((int)collection.Count!=1||(int)app.ProtectedViewWindows.Count!=0||
                    Object.ReferenceEquals(doc,null)||!Object.ReferenceEquals((object)collection[1],(object)doc))
                    throw new Failure(14);
            }
            void Start(){
                Check();Ready(slot);
                string path=Installed(slot);
                if(path==null)throw new Failure(13);
                Phase="activation";
                var before=DateTime.UtcNow;
                using(var file=File.Open(path,FileMode.Open,FileAccess.Read,FileShare.Read)){
                    if(!Publisher(file,slot))throw new Failure(13);
                    Check();
                    app=Own(Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid(Classes[slot]),true)));
                }
                var launched=Process.GetProcessesByName(Names[slot]);
                if(launched.Length!=1){foreach(var p in launched)p.Dispose();throw new Failure(12);}
                owner=launched[0];
                Phase="isolation";
                if(owner.StartTime.ToUniversalTime()<before||
                    !String.Equals(owner.MainModule.FileName,path,StringComparison.OrdinalIgnoreCase)||(bool)app.Visible)
                    throw new Failure(14);
                if(!live)backgroundPid=owner.Id;
                if(TakenOver())throw new Failure(10);
                collection=Own(excel?app.Workbooks:app.Documents);
                if((int)collection.Count!=0||(int)app.ProtectedViewWindows.Count!=0)throw new Failure(12);
                adopted=true;
                Check();
                Phase="policy";
                app.AutomationSecurity=3; // msoAutomationSecurityForceDisable
                Ensure((int)app.AutomationSecurity==3);
                if(excel)app.EnableEvents=false;
                Phase="create";
                Check();YieldIfFocused();
                doc=Own(excel?collection.Add(-4167):collection.Add(Visible:live));
                Phase="window";
                NativeWindow();
                VerifyOwner();
                Phase="blank";
                if(excel){
                    dynamic sheet=Own(doc.Worksheets[1]);
                    dynamic area=Own(sheet.UsedRange);
                    Ensure((int)doc.Worksheets.Count==1&&(int)area.Count==1&&(object)area.Value2==null);
                }else{
                    Ensure((string)doc.Content.Text=="\r"&&(int)doc.Fields.Count==0);
                }
                Emit(slot,"open|"+Hash(""));
            }
            void NativeWindow(){
                // A Word document created with Visible=false can legitimately
                // have no Window object. Background work never needs a HWND.
                if(!excel&&!live){VerifyOwner();return;}
                window=Own(doc.Windows[1]);
                handle=new IntPtr((int)window.Hwnd);
                Ensure(handle!=IntPtr.Zero);
                VerifyOwner();
            }
            void Place(){
                VerifyOwner();
                if(!live)return;
                if(!IsWindowEnabled(handle)){
                    if(Phase=="place"&&IsWindowVisible(handle))WaitForExposure(null);
                    if(!IsWindowEnabled(handle))throw new Failure(10);
                }
                // Ask only the newly owned Office window to leave maximized
                // mode before positioning it. Never activate or restore focus.
                if(excel)window.WindowState=-4143; // xlNormal
                else window.WindowState=0; // wdWindowStateNormal
                if(!SetWindowPos(handle,IntPtr.Zero,tile.X,tile.Y,tile.Width,tile.Height,0x0050))
                    throw new Failure(10); // SWP_NOACTIVATE | SWP_SHOWWINDOW
                Frame();
                Visible();
                if(Phase=="place"){
                    var center=new Point(tile.Left+tile.Width/2,tile.Top+tile.Height/2);
                    WaitForExposure(center);
                }
                Diagnostic((bool)app.Visible?Probe.Ready:Probe.NotVisible);
            }
            void Visible(){
                VerifyOwner();
                Bounds r;
                if(!IsWindowVisible(handle)||!GetWindowRect(handle,out r)||
                    !DisplayTarget.Active.Work.Contains(Rectangle.FromLTRB(r.left,r.top,r.right,r.bottom))||
                    GetForegroundWindow()==handle)throw new Failure(10);
            }
            bool Exposed(Point p,bool report=true){
                if(!tile.Contains(p)||!DisplayTarget.Active.Work.Contains(p)){Diagnostic(Probe.Outside);return false;}
                var child=WindowFromPoint(p);
                var root=GetAncestor(handle,2);
                if(child==IntPtr.Zero||root==IntPtr.Zero||GetAncestor(child,2)!=root){
                    if(report)Diagnostic(Probe.Covered);return false;
                }
                int pid;
                if(GetWindowThreadProcessId(child,out pid)==0||pid!=owner.Id){
                    Diagnostic(Probe.WrongOwner);return false;
                }
                return true;
            }
            bool WaitForExposure(Point? point){
                // Only explicit live mode gets this bounded wait. No foreground
                // activation, topmost transition, dialog action or retry loop
                // that repeatedly raises a window above the operator's app.
                bool enabled=IsWindowEnabled(handle);
                if(enabled&&(!point.HasValue||Exposed(point.Value)))return true;
                if(!waited){
                    waited=true;
                    Emit(slot,"uncover|"+(enabled?"covered":"disabled"));
                    Diagnostic(Probe.Waiting);
                    var timer=Stopwatch.StartNew();
                    while(timer.ElapsedMilliseconds<5000){
                        Check();YieldIfFocused();Frame();
                        if(owner.HasExited||!IsWindowVisible(handle))throw new Failure(10);
                        if(IsWindowEnabled(handle)&&(!point.HasValue||Exposed(point.Value,false))){
                            Visible();Diagnostic(Probe.Resumed);return true;
                        }
                        Thread.Sleep(24);
                    }
                }
                if(!IsWindowEnabled(handle)){
                    Diagnostic(Probe.Disabled);throw new Failure(10);
                }
                Diagnostic(Probe.Obstructed);
                return false;
            }
            bool ProbeRange(object observed,Probe method){
                dynamic range=observed;
                Diagnostic(method);
                int x,y,w,h;
                if(excel){
                    // Both Window and Pane support PointsToScreenPixelsX/Y.
                    // Convert the measured cell rectangle, not a whole row.
                    dynamic view=method==Probe.Pane?Own(window.ActivePane):window;
                    double left=range.Left,top=range.Top;
                    x=view.PointsToScreenPixelsX((int)Math.Round(left));
                    y=view.PointsToScreenPixelsY((int)Math.Round(top));
                    w=(int)view.PointsToScreenPixelsX((int)Math.Round(left+(double)range.Width))-x;
                    h=(int)view.PointsToScreenPixelsY((int)Math.Round(top+(double)range.Height))-y;
                }else{
                    x=y=w=h=0;
                    window.GetPoint(out x,out y,out w,out h,range);
                }
                Point p;
                if(!Candidate(tile,x,y,w,h,out p)){Diagnostic(Probe.Outside);return false;}
                if(!WaitForExposure(p))return false;
                // RangeFromPoint can return Nothing or a Shape. An unrelated
                // object, even on the same worksheet, cannot authorize a marker.
                object item=window.RangeFromPoint(p.X,p.Y);
                if(item==null){Diagnostic(Probe.NoRange);return false;}
                dynamic hit=Own(item);
                bool match=excel?
                    Object.ReferenceEquals((object)hit.Worksheet,(object)range.Worksheet)
                    &&(int)hit.Row==(int)range.Row&&(int)hit.Column==(int)range.Column:
                    Object.ReferenceEquals((object)hit.Document,(object)range.Document)
                    &&(int)hit.StoryType==(int)range.StoryType
                    &&InFragment((int)range.Start,(int)range.End,(int)hit.Start,(int)hit.End);
                if(!match){Diagnostic(Probe.WrongRange);return false;}
                Visible();
                if(!Exposed(p)){Diagnostic(Probe.Unstable);return false;}
                // WindowFromPoint skips disabled windows. The telemetry marker
                // must never intercept a real input or validate its own HWND.
                if(marker==null)marker=new Beacon(excel?"Excel":"Word",slot){Enabled=false};
                var motion=Stopwatch.StartNew();
                int ms=marker.Aim(p,0,excel?PointerMotion.Inspect:PointerMotion.Write);
                while(motion.ElapsedMilliseconds<ms){
                    Check();YieldIfFocused();Frame();
                    marker.Tick(motion.ElapsedMilliseconds);
                }
                marker.Tick(ms);
                Visible();
                if(!Exposed(p)){marker.ClearTarget();Diagnostic(Probe.Unstable);return false;}
                Emit(slot,"show|"+p.X+"|"+p.Y);
                Diagnostic(Probe.Confirmed);
                return true;
            }
            bool Observe(object range){
                if(!live)return false;
                Visible();
                foreach(var mode in excel?new[]{Probe.Pane,Probe.Window}:new[]{Probe.Fragment}){
                    try{
                        Frame();
                        if(ProbeRange(range,mode))return true;
                    }catch(COMException){Diagnostic(Probe.ComUnavailable);}
                    catch(Microsoft.CSharp.RuntimeBinder.RuntimeBinderException){Diagnostic(Probe.Unsupported);}
                    catch(InvalidCastException){Diagnostic(Probe.Unsupported);}
                    catch(OverflowException){Diagnostic(Probe.Outside);}
                }
                if(marker!=null)marker.ClearTarget();
                return false;
            }
            void Excel(bool populate){
                VerifyOwner();
                dynamic sheet=Own(doc.Worksheets[1]);
                int height=expected.GetLength(0),columns=expected.GetLength(1);
                bool reconciliation=columns==5;
                string end=reconciliation?"E":"D";
                dynamic all=Own(sheet.Range["A1",end+height]);
                if(populate){
                    sheet.Name=reconciliation?"Reconciliation":"Column profile";
                    all.Font.Name="Calibri";all.Font.Size=12;
                    all.ColumnWidth=18;all.RowHeight=26;
                    all.VerticalAlignment=-4108;
                    all.Interior.Color=ColorTranslator.ToOle(Color.FromArgb(238,244,250));
                    dynamic header=Own(sheet.Range["A1",end+"1"]);
                    header.Interior.Color=ColorTranslator.ToOle(Color.FromArgb(24,47,62));
                    header.Font.Color=ColorTranslator.ToOle(Color.White);header.Font.Bold=true;
                    dynamic totals=Own(sheet.Range["D2","D"+height]);
                    totals.Interior.Color=ColorTranslator.ToOle(Color.FromArgb(206,242,233));
                    totals.Font.Bold=true;totals.ColumnWidth=26;
                    if(reconciliation){
                        // Literal, preformatted identifiers preserve zeros, dates and
                        // long digit strings. No source string is assigned as a formula.
                        dynamic ids=Own(sheet.Range["A2","A"+height]);
                        ids.NumberFormat="@";ids.ColumnWidth=28;
                        dynamic status=Own(sheet.Range["E2","E"+height]);
                        status.NumberFormat="@";status.ColumnWidth=21;
                        dynamic amounts=Own(sheet.Range["B2","D"+height]);
                        amounts.NumberFormat="0.00";amounts.ColumnWidth=21;
                        Ensure((string)ids.NumberFormat=="@"&&(string)status.NumberFormat=="@");
                    }
                    for(int i=0;i<height;i++){
                        VerifyOwner();
                        var values=new object[1,columns];
                        for(int j=0;j<columns;j++)values[0,j]=expected[i,j];
                        dynamic row=Own(sheet.Range["A"+(i+1),end+(i+1)]);
                        row.Value2=values;
                        Ensure((bool)row.HasFormula==false&&SameTable((object[,])row.Value2,values));
                        // Limit visible markers to the approved 16 stops. Do not
                        // scroll the document or invent positions for lower rows.
                        if(live&&i<16){
                            // Prefer the verified sum, then a measured cell in
                            // the same row if a narrow viewport clips the sum.
                            int column=i==0?1:values[0,3]!=null?4:3;
                            bool shown=Observe((object)Own(sheet.Cells[i+1,column]));
                            if(!shown&&column!=1)shown=Observe((object)Own(sheet.Cells[i+1,1]));
                            if(!shown)Diagnostic(Probe.Skipped);
                        }
                    }
                }
                Ensure((int)doc.Worksheets.Count==1&&(int)doc.Connections.Count==0&&(int)sheet.Hyperlinks.Count==0&&
                    (bool)all.HasFormula==false&&SameTable((object[,])all.Value2,expected));
                if(reconciliation)Ensure((string)sheet.Range["A2","A"+height].NumberFormat=="@"&&
                    (string)sheet.Range["E2","E"+height].NumberFormat=="@");
            }
            void Word(bool populate){
                VerifyOwner();
                var paragraphs=text.Replace('\n','\r');
                if(populate){
                    dynamic content=Own(doc.Content);
                    content.Text=paragraphs;
                    content=Own(doc.Content);
                    content.Font.Name="Calibri";content.Font.Size=12;
                    content.Font.Color=ColorTranslator.ToOle(Color.FromArgb(37,49,64));
                    content.ParagraphFormat.SpaceAfter=8;
                    int count=paragraphs.IndexOf('\r');
                    if(count>0&&count<=180){
                        dynamic title=Own(doc.Range(0,count));
                        title.Font.Bold=-1;title.Font.Size=20;
                        title.Font.Color=ColorTranslator.ToOle(Color.FromArgb(16,100,96));
                        Ensure((string)title.Text==paragraphs.Substring(0,count));
                        if(live&&!Observe((object)Own(doc.Range(0,FragmentEnd(paragraphs,0)))))
                            Diagnostic(Probe.Skipped);
                    }
                    Ensure((string)doc.Content.Text==paragraphs+"\r");
                    if(live){
                        int start=count>0&&count<=180?count+1:0;
                        while(start<paragraphs.Length&&Char.IsWhiteSpace(paragraphs[start]))start++;
                        if(start<paragraphs.Length&&
                            !Observe((object)Own(doc.Range(start,FragmentEnd(paragraphs,start)))))
                            Diagnostic(Probe.Skipped);
                    }
                }
                Ensure((string)doc.Content.Text==paragraphs+"\r"&&(int)doc.Fields.Count==0&&
                    (int)doc.Hyperlinks.Count==0&&(int)doc.InlineShapes.Count==0);
            }
            void Verify(bool populate){if(excel)Excel(populate);else Word(populate);}
            void CloseDocument(){
                if(Object.ReferenceEquals(doc,null))return;
                YieldIfFocused();
                if(excel)doc.Close(false);else doc.Close(0);
                doc=null;window=null;handle=IntPtr.Zero;
            }
            public void Execute(){
                Start();Phase="place";Place();Phase="populate";Verify(true);VerifyOwner();
                Emit(slot,"populate|"+Hash(text));
                if(marker!=null)marker.ClearTarget();
                string stage=Path.GetFullPath(Guid.NewGuid().ToString("N")+Path.GetExtension(destination));
                Ensure(stage.Length<=218&&!File.Exists(stage)&&Local(Path.GetDirectoryName(stage)));
                Phase="saveas";VerifyOwner();
                if(excel)doc.SaveAs(stage,51,AddToMru:false);
                else doc.SaveAs2(stage,12,AddToRecentFiles:false);
                Phase="saved-content";
                Verify(false);
                Ensure((bool)doc.Saved);
                VerifyOwner();
                CloseDocument();
                Check();
                Phase="publish";
                Ensure(Local(stage));
                using(var check=new FileStream(stage,FileMode.Open,FileAccess.Read,FileShare.Read))
                    CheckPackage(check,slot);
                File.Move(stage,destination); // no replacement
                Ensure(Local(destination));
                using(var stream=new FileStream(destination,FileMode.Open,FileAccess.Read,FileShare.Read)){
                    CheckPackage(stream,slot);
                    string digest=Digest(stream);
                    Ensure((int)collection.Count==0);
                    Check();
                    Phase="reopen";
                    YieldIfFocused();
                    app.AutomationSecurity=3;
                    Ensure((int)app.AutomationSecurity==3);
                    Check();
                    doc=Own(excel?collection.Open(destination,UpdateLinks:0,ReadOnly:true,AddToMru:false,IgnoreReadOnlyRecommended:true):
                        collection.Open(destination,ConfirmConversions:false,ReadOnly:true,AddToRecentFiles:false,Visible:live));
                    NativeWindow();
                    Ensure((bool)doc.ReadOnly);
                    Phase="readback";
                    Verify(false);
                    VerifyOwner();
                    Ensure(Digest(stream)==digest);
                    if(live){
                        Phase="handoff";
                        Place();
                        if(excel){app.EnableEvents=true;app.UserControl=true;}
                        retained=IsWindowVisible(handle)&&(bool)app.UserControl;
                        if(!retained)throw new Failure(10);
                    }
                    Emit(slot,"save|"+digest);
                }
            }
            public void Dispose(){
                if(marker!=null)marker.Dispose();
                // A new dialog or operator takeover must never be dismissed
                // programmatically merely because verification was interrupted.
                if(!retained&&adopted&&owner!=null&&!owner.HasExited){
                    try{
                        if(TakenOver()||(int)app.ProtectedViewWindows.Count!=0){retained=true;Stop(10);}
                        if(!retained&&(int)collection.Count==1&&!Object.ReferenceEquals(doc,null)&&
                            Object.ReferenceEquals((object)collection[1],(object)doc))CloseDocument();
                        if(!retained&&(int)collection.Count==0&&!TakenOver()){
                            if(excel)app.Quit();else app.Quit(0);
                        }else Stop(10);
                    }catch{Stop(14);}
                }
                backgroundPid=0;
                for(int i=refs.Count-1;i>=0;i--)try{Marshal.FinalReleaseComObject(refs[i]);}catch{}
                if(owner!=null)owner.Dispose();
            }
        }
        public static int Run(bool live){
            try{
                if(String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")))return 11;
                var input=new[]{Decode(Console.ReadLine()),Decode(Console.ReadLine())};
                var target=DisplayTarget.Select(true);
                // Graceful stop while our parent still owns stdin. Let each COM
                // worker finish its own cleanup before the outer job timeout.
                var cancel=new Thread(delegate(){
                    try{if(Console.ReadLine()=="STOP")Stop(5);}catch{Stop(5);}
                });
                cancel.IsBackground=true;
                cancel.Start();
                Ensure(input.Any(x=>x!=null));
                var area=target.Work;
                int count=input.Count(x=>x!=null);
                int width=area.Width/count;
                if(live&&(width<640||area.Height<480))return 10;
                var workers=new List<Thread>();
                var lanes=new List<Lane>();
                for(int i=0;i<2;i++)if(input[i]!=null){
                    int slot=i;
                    Ready(slot);
                    var tile=new Rectangle(area.X+workers.Count*width+8,area.Y+8,width-16,area.Height-16);
                    var lane=new Lane(slot,input[slot],live,tile);
                    lanes.Add(lane);
                    var thread=new Thread(delegate(){
                        try{using(lane)lane.Execute();}
                        catch(Failure f){Console.Error.WriteLine("office|"+slot+"|"+lane.Phase);Stop(f.Code);}
                        catch(DisplayUnavailable){Stop(11);}
                        catch(Exception ex){
                            Console.Error.WriteLine("office|"+slot+"|"+lane.Phase+"|"+ex.GetType().Name+"|"+ex.HResult.ToString("X8"));
                            Stop(14);
                        }
                    });
                    thread.IsBackground=true;thread.SetApartmentState(ApartmentState.STA);
                    workers.Add(thread);
                }
                var timer=Stopwatch.StartNew();
                long nextCheck=0;
                foreach(var worker in workers)worker.Start();
                while(workers.Any(t=>t.IsAlive)){
                    if(!live&&timer.ElapsedMilliseconds>=nextCheck){
                        foreach(var lane in lanes)lane.Watch();
                        nextCheck=timer.ElapsedMilliseconds+50;
                    }
                    if(GetAsyncKeyState(27)<0)Stop(5);
                    if(timer.ElapsedMilliseconds>75000)Stop(15);
                    if(stopped!=0){
                        var limit=timer.ElapsedMilliseconds+3000;
                        while(workers.Any(t=>t.IsAlive)&&timer.ElapsedMilliseconds<limit)Thread.Sleep(12);
                        return stopped;
                    }
                    Thread.Sleep(12);
                }
                return stopped;
            }catch(Failure f){return f.Code;}
            catch(DisplayUnavailable){return 11;}
            catch{return 6;}
        }
    }
}
