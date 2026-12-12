// SPDX-License-Identifier: MIT
// Two independently authorised scopes. Only these already-realized numeric
// cells may be read; never select, GetItem, Realize, scroll or read a document.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Diagnostics;
using System.Linq;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Automation;
using System.Security.Cryptography;
using System.Globalization;

static partial class Host {
    static partial class Access {
        static int GridIndex(string s,int max) {
            int n;
            Check(Int32.TryParse(s,NumberStyles.None,Inv,out n)&&n>=1&&n<=max&&n.ToString(Inv)==s,6);
            return n;
        }
        static long MinorUnits(string s) {
            Check(s!=null&&s.Length<=13&&Regex.IsMatch(s,@"\A-?(?:0|[1-9][0-9]{0,8})(?:\.[0-9]{2})?\z"),18);
            bool negative=s[0]=='-';
            string value=negative?s.Substring(1):s;
            long n=Int64.Parse(value.Replace(".",""),Inv);
            if(!value.Contains("."))n=checked(n*100);
            Check(n!=0||!negative,18);
            return negative?-n:n;
        }
        static bool GridLabel(string label){
            return ExactCaption(label)&&!Sensitive.IsMatch(label)&&
                !Regex.IsMatch(label,@"\b(?:OTP|PIN|MFA|login|token|passwords?|key|credentials?|card|mail|inbox|balance|payroll)\b",
                    RegexOptions.IgnoreCase|RegexOptions.CultureInvariant);
        }
        static bool GridCells(Rectangle bounds,Rectangle[] boxes){
            if(boxes.Length<1||boxes.Length>12)return false;
            for(int i=0;i<boxes.Length;i++){
                var b=boxes[i];
                if(b.Width<16||b.Height<8||!bounds.Contains(b))return false;
                if(i>0&&(b.Left!=boxes[0].Left||b.Width!=boxes[0].Width||boxes[i-1].Bottom>b.Top))return false;
            }
            return true;
        }
        static string GridMac(byte[] key,int offset,long number){
            using(var mac=new HMACSHA256(key)){
                var plain=Encoding.ASCII.GetBytes("swarmos.grid.v1/"+offset.ToString(Inv)+"/"+number.ToString(Inv));
                try{return BitConverter.ToString(mac.ComputeHash(plain)).Replace("-","").ToLowerInvariant();}
                finally{Array.Clear(plain,0,plain.Length);}
            }
        }
        sealed class GridReader {
            readonly Window target;
            readonly IntPtr foreground;
            readonly string label;
            readonly int first,column,rows;
            readonly TreeWalker walker=TreeWalker.ControlViewWalker;
            AutomationElement grid;
            int visited,similar;
            public GridReader(Window window,IntPtr focus,string name,int start,int col,int count){
                target=window;foreground=focus;label=name;first=start-1;column=col-1;rows=count;
            }
            public sealed class Cell {
                public AutomationElement Element;
                public Rectangle Box;
                public string Identity;
                public Point Point {get{return new Point(Box.Left+Box.Width/2,Box.Top+Box.Height/2);}}
                public string Json(){
                    return String.Format(Inv,"[{0},{1},{2},{3}]",Box.X,Box.Y,Box.Width,Box.Height);
                }
            }
            public sealed class Snapshot {
                public string Identity;
                public Cell[] Cells;
            }
            static Rectangle BoundsOf(AutomationElement e){
                var b=e.Current.BoundingRectangle;
                Check(!b.IsEmpty&&b.Width>=1&&b.Height>=1&&b.Width<=65535&&b.Height<=65535&&
                    b.Left>=-1000000&&b.Right<=1000000&&b.Top>=-1000000&&b.Bottom<=1000000,18);
                return Rectangle.FromLTRB((int)Math.Floor(b.Left),(int)Math.Floor(b.Top),
                    (int)Math.Ceiling(b.Right),(int)Math.Ceiling(b.Bottom));
            }
            public void Guard(){
                Check(GetForegroundWindow()==foreground&&GetAsyncKeyState(27)>=0,10);
                target.Confirm(false);
            }
            void Walk(AutomationElement parent,int depth,Cell[] cells){
                Check(depth<=14,18);
                for(var e=walker.GetFirstChild(parent);e!=null;e=walker.GetNextSibling(e)){
                    Check(++visited<=480,18);
                    var info=e.Current;
                    var role=info.ControlType;
                    if(info.ProcessId!=target.PidValue||info.IsPassword||info.IsOffscreen)continue;
                    if(role==ControlType.Document||role==ControlType.Window||role==ControlType.Menu||
                       role==ControlType.MenuItem||role==ControlType.Edit||role==ControlType.ComboBox)continue;
                    if(role==ControlType.DataGrid||role==ControlType.Table){
                        if(cells!=null)throw new Refusal(18);
                        string name=info.Name;
                        Check(name!=null&&name.Length<=128,18);
                        if(Same(Shadow(name),Shadow(label)))similar++;
                        if(name==label&&info.IsEnabled)grid=e;
                        continue;
                    }
                    if(!info.IsEnabled)continue;
                    object pattern;
                    if(cells!=null&&e.TryGetCurrentPattern(GridItemPattern.Pattern,out pattern)){
                        var g=((GridItemPattern)pattern).Current;
                        if(g.Row<first+rows&&(long)g.Row+g.RowSpan>first&&
                           g.Column<=column&&(long)g.Column+g.ColumnSpan>column){
                            Check(g.Row>=first&&g.Column==column&&g.RowSpan==1&&g.ColumnSpan==1&&
                                Automation.Compare(g.ContainingGrid,grid)&&cells[g.Row-first]==null,18);
                            cells[g.Row-first]=Inspect(e,g.Row);
                        }
                        continue;
                    }
                    // Never walk into unrelated text, action controls, or nested edit providers.
                    if(role==ControlType.Pane||role==ControlType.Custom||role==ControlType.Group||
                       role==ControlType.DataItem||role==ControlType.Tab||role==ControlType.TabItem||
                       role==ControlType.SplitButton||role==ControlType.List)Walk(e,depth+1,cells);
                }
            }
            Cell Inspect(AutomationElement e,int row){
                var info=e.Current;
                Check(info.ProcessId==target.PidValue&&!info.IsPassword&&info.IsEnabled&&!info.IsOffscreen&&
                    (info.ControlType==ControlType.DataItem||info.ControlType==ControlType.Custom||
                     info.ControlType==ControlType.Text),18);
                object obj;
                Check(!e.TryGetCurrentPattern(VirtualizedItemPattern.Pattern,out obj)&&
                    e.TryGetCurrentPattern(GridItemPattern.Pattern,out obj),18);
                var data=((GridItemPattern)obj).Current;
                Check(data.Column==column&&data.Row==row&&data.RowSpan==1&&data.ColumnSpan==1&&
                    Automation.Compare(data.ContainingGrid,grid),18);
                Check(e.TryGetCurrentPattern(ValuePattern.Pattern,out obj)&&((ValuePattern)obj).Current.IsReadOnly,18);
                var b=BoundsOf(e);
                Check(b.Width>=16&&b.Height>=8&&BoundsOf(grid).Contains(b)&&target.Area.Contains(b)&&
                    DisplayTarget.Active.Work.Contains(b),10);
                var cell=new Cell{Element=e,Box=b,Identity=Pin("cell.v1",NativeId(e),info.ControlType.Id,
                    column,row,b.X,b.Y,b.Width,b.Height)};
                Check(Hit(target,e,cell.Point)&&Hit(target,e,new Point(b.Left+2,b.Top+2))&&
                     Hit(target,e,new Point(b.Right-3,b.Bottom-3))&&Hit(target,e,new Point(b.Left+2,b.Bottom-3))&&
                     Hit(target,e,new Point(b.Right-3,b.Top+2)),10);
                return cell;
            }
            static void Exposed(Window target,Rectangle region){
                IntPtr h=target.H;
                for(int i=0;i<256;i++){
                    h=GetWindow(h,3);
                    if(h==IntPtr.Zero)return;
                    if(!IsWindowVisible(h)||IsIconic(h))continue;
                    Bounds bounds;
                    Check(GetWindowRect(h,out bounds),10);
                    if(!region.IntersectsWith(bounds.Rect()))continue;
                    int cloaked;
                    Check(DwmGetWindowAttribute(h,14,out cloaked,4)==0&&cloaked!=0,10);
                }
                throw new Refusal(10);
            }
            public Snapshot Probe(){
                Guard();visited=0;similar=0;grid=null;
                var root=AutomationElement.FromHandle(target.H);
                Check(root.Current.ProcessId==target.PidValue&&!root.Current.IsPassword,18);
                Walk(root,0,null);
                object obj;
                Check(similar==1&&grid!=null,18);
                Check(grid.TryGetCurrentPattern(GridPattern.Pattern,out obj),18);
                var shape=((GridPattern)obj).Current;
                int n=shape.RowCount,m=shape.ColumnCount;
                Check(n>=first+rows&&m>column,18);
                var cells=new Cell[rows];
                Walk(grid,0,cells);
                Check(cells.All(c=>c!=null)&&cells.Select(c=>NativeId(c.Element)).Distinct().Count()==rows&&
                    GridCells(BoundsOf(grid),cells.Select(c=>c.Box).ToArray()),18);
                Exposed(target,Rectangle.Union(cells[0].Box,cells[rows-1].Box));
                var box=BoundsOf(grid);
                Guard();
                return new Snapshot{Cells=cells,Identity=Pin("grid.v1",target.Id,label,NativeId(grid),
                    n,m,first,column,rows,box.X,box.Y,box.Width,box.Height,String.Join(".",cells.Select(c=>c.Identity)))};
            }
            public string[] Read(Snapshot snapshot){
                var values=new string[rows];
                for(int i=0;i<rows;i++){
                    Guard();
                    var cell=snapshot.Cells[i];
                    Exposed(target,cell.Box);
                    Check(Inspect(cell.Element,first+i).Identity==cell.Identity,12);
                    var v=((ValuePattern)cell.Element.GetCurrentPattern(ValuePattern.Pattern)).Current;
                    Check(v.IsReadOnly&&cell.Element.Current.Name!=null&&!cell.Element.Current.IsPassword,18);
                    string raw=v.Value;
                    MinorUnits(raw);
                    Check(cell.Element.Current.Name==raw,18);
                    values[i]=raw;
                    Check(Inspect(cell.Element,first+i).Identity==cell.Identity,12);
                }
                Guard();
                return values;
            }
            public string Marks(Snapshot snap,int slot,long start){
                var list=new List<string>();
                using(var marker=new Observer(target,slot,foreground)){
                    int n=Math.Min(6,rows);
                    for(int j=0;j<n;j++){
                        int i=n==1?0:j*(rows-1)/(n-1);
                        var cell=snap.Cells[i];
                        Guard();
                        Check(Inspect(cell.Element,first+i).Identity==cell.Identity,12);
                        long time=marker.Present(new Control{Point=cell.Point,Action="observe"});
                        if(time==0)break;
                        Guard();
                        Check(Inspect(cell.Element,first+i).Identity==cell.Identity,12);
                        list.Add(String.Format(Inv,"{{\"offset\":{0},\"x\":{1},\"y\":{2},\"elapsed_ms\":{3}}}",
                            i+1,cell.Point.X,cell.Point.Y,(time-start)*1000/Stopwatch.Frequency));
                    }
                    marker.FinishFrame();
                }
                return String.Join(",",list);
            }
        }
        static string GridRequest(bool read){
            string id=Key();
            long hwnd=Int64.Parse(Line(),NumberStyles.None,Inv);
            string label=Line();
            Check(hwnd>0&&GridLabel(label),6);
            int row=GridIndex(Line(),100000),column=GridIndex(Line(),512),rows=GridIndex(Line(),12);
            Check(row+rows-1<=100000,6);
            string slot=Line(),show=Line();
            Check((slot=="0"||slot=="1")&&(show=="0"||(read&&show=="1")),6);
            string pin=read?Key():null,key=read?Key():null;
            Check(!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")),11);
            DisplayTarget.Select(true);
            var cancel=new Thread(delegate(){try{Console.ReadLine();}finally{Environment.Exit(5);}});
            cancel.IsBackground=true;cancel.Start();
            var original=GetForegroundWindow();Check(original!=IntPtr.Zero,10);
            Interlocked.Exchange(ref handoff,original.ToInt64());
            var w=Window.Describe(new IntPtr(hwnd));
            Check(w.Id==id,12);
            CheckNotHosted(w);
            Check(Family(w.Image)!=null?CaptureIdentity(w):Trusted(w.PathName));
            if(Same(w.Image,"notepad++.exe"))Check(EditorIdentity(w.PathName));
            var reader=new GridReader(w,original,label,row,column,rows);
            var first=reader.Probe();
            string common="{\"target\":"+Q(id)+",\"slot\":"+slot+",\"pin\":"+Q(first.Identity)+
                ",\"cells\":["+String.Join(",",first.Cells.Select(c=>c.Json()))+"]";
            if(!read){w.Confirm(true);reader.Guard();return common+"}";}
            Check(first.Identity==pin,12);
            long start=Stopwatch.GetTimestamp();
            var values=reader.Read(first);
            var second=reader.Probe();
            Check(second.Identity==pin,12);
            Check(values.SequenceEqual(reader.Read(second)),12);
            long end=Stopwatch.GetTimestamp();
            Check(reader.Probe().Identity==pin,12);
            var macs=new string[rows];
            long total=0;
            var secret=Encoding.ASCII.GetBytes(key);
            try{
                for(int i=0;i<rows;i++){
                    long minor=MinorUnits(values[i]);
                    total=checked(total+minor);
                    macs[i]=Q(GridMac(secret,i+1,minor));
                }
            }finally{Array.Clear(secret,0,secret.Length);Array.Clear(values,0,values.Length);}
            string marks=show=="1"?reader.Marks(second,slot[0]-'0',start):"";
            w.Confirm(true);reader.Guard();
            return common+",\"overlay\":"+(show=="1"?"true":"false")+",\"macs\":["+String.Join(",",macs)+
                "],\"total\":"+total.ToString(Inv)+",\"marked\":["+marks+"],\"start_tick\":"+start.ToString(Inv)+
                ",\"end_tick\":"+end.ToString(Inv)+",\"hz\":"+Stopwatch.Frequency.ToString(Inv)+"}";
        }
    }
}
