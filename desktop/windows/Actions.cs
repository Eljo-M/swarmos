// SPDX-License-Identifier: MIT
// Explicit Windows desktop operations. Each invocation has one fixed purpose.
using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.Windows.Automation;
using System.Windows.Forms;
using System.Security.Principal;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Collections.Generic;
using System.Security.Cryptography;

// All coordinates are physical virtual-desktop pixels. The desktop origin need
// not be at the upper left of the chosen work area.
static class MonitorLayout {
    public static Rectangle Center(Rectangle work,Size size){
        if(size.Width<1||size.Height<1||size.Width>work.Width||size.Height>work.Height)throw new DisplayUnavailable();
        return new Rectangle(work.Left+(work.Width-size.Width)/2,work.Top+(work.Height-size.Height)/2,size.Width,size.Height);
    }
    public static Point Overlay(Rectangle work,Point contact,Size size){
        if(size.Width<1||size.Height<1||size.Width>work.Width||size.Height>work.Height||!work.Contains(contact))
            throw new DisplayUnavailable();
        return new Point(Math.Max(work.Left,Math.Min(work.Right-size.Width,contact.X-32)),
            Math.Max(work.Top,Math.Min(work.Bottom-size.Height,contact.Y-32)));
    }
    public static Size LaneSize(Rectangle area,int count,int dpi){
        if(count<1||count>4||dpi<72||dpi>480)throw new DisplayUnavailable();
        int cols=count>1?2:1,rows=count>2?2:1;
        // Expand the panel budget for high DPI text while preserving a work-area
        // margin for the non-client border and title bar.
        int width=Math.Min(650*dpi/96,(area.Width-64)/cols);
        int height=Math.Min(400*dpi/96,(area.Height-165)/rows);
        if(width<305||height<172)throw new DisplayUnavailable();
        return new Size(width,height);
    }
    public static Size FitContent(Size budget,int dpi,int dataRows,int lines){
        if(dpi<72||dpi>480||dataRows<0||dataRows>12||lines<0)throw new DisplayUnavailable();
        int table=dataRows==0?0:28+24*dataRows;
        int prose=Math.Min(13,lines)*21;
        int width=dataRows>0?490:540;
        int height=122+Math.Max(76,Math.Max(table,prose));
        return new Size(Math.Min(budget.Width,Math.Max(305,width*dpi/96)),
            Math.Min(budget.Height,Math.Max(172,height*dpi/96)));
    }
}
// Indexed by agent, never by file name or by a caption. Reordering changes
// only geometry. Widgets, timers, pending work and receipts keep their owner.
sealed class TileLayout {
    readonly Rectangle[] tiles;
    public TileLayout(int count,Size size){
        if(count<1||count>4||size.Width<305||size.Height<172)throw new DisplayUnavailable();
        tiles=new Rectangle[count];
        for(int i=0;i<count;i++){
            int span=count==3&&i==2?2:1;
            tiles[i]=new Rectangle(13+i%2*size.Width,64+i/2*size.Height,size.Width*span-10,size.Height-10);
        }
    }
    public Rectangle Bounds(int lane){return tiles[lane];}
    public int DropTarget(int from,Point point){
        if(from>=0&&from<tiles.Length)
            for(int i=0;i<tiles.Length;i++)if(i!=from&&tiles[i].Contains(point))return i;
        return -1;
    }
    public bool Swap(int from,int to){
        if(from<0||to<0||from>=tiles.Length||to>=tiles.Length||from==to)return false;
        var previous=tiles[from];tiles[from]=tiles[to];tiles[to]=previous;
        return true;
    }
}
sealed class DisplayUnavailable : Exception {}
sealed class DisplayTarget {
    [StructLayout(LayoutKind.Sequential)]
    struct Edges {
        public int left,top,right,bottom;
        public Rectangle Rect(){
            if(left<-1000000||top<-1000000||right>1000000||bottom>1000000||
               left>=right||top>=bottom||right-left>65535||bottom-top>65535)
                throw new DisplayUnavailable();
            return Rectangle.FromLTRB(left,top,right,bottom);
        }
    }
    [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
    struct Info {
        public uint size;
        public Edges bounds,work;
        public uint flags;
        [MarshalAs(UnmanagedType.ByValTStr,SizeConst=32)] public string device;
    }
    delegate bool Visit(IntPtr monitor,IntPtr dc,IntPtr rect,IntPtr state);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc,IntPtr clip,Visit callback,IntPtr state);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool GetMonitorInfo(IntPtr monitor,ref Info info);
    [DllImport("user32.dll")] static extern IntPtr MonitorFromWindow(IntPtr hwnd,uint flags);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern uint GetDpiForSystem();
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("shcore.dll")] static extern int GetScaleFactorForMonitor(IntPtr monitor,out int percent);
    static readonly Regex Device=new Regex(@"\A\\\\\.\\DISPLAY[0-9]{1,10}\z",RegexOptions.CultureInvariant);
    readonly IntPtr monitor;
    readonly Rectangle bounds;
    readonly int scale;
    public readonly string Id;
    public readonly Rectangle Work;
    public readonly bool Primary;
    public readonly int Dpi;
    uint windowDpi;
    public int WindowDpi {get{return (int)windowDpi;}}
    public int Width {get{return bounds.Width;}}
    bool requireSingle;
    public static DisplayTarget Active {get;private set;}
    static Info Read(IntPtr handle){
        var v=new Info{size=(uint)Marshal.SizeOf(typeof(Info))};
        if(!GetMonitorInfo(handle,ref v))throw new DisplayUnavailable();
        return v;
    }
    static int Scale(IntPtr handle){
        int value;
        if(GetScaleFactorForMonitor(handle,out value)!=0||value<75||value>500)throw new DisplayUnavailable();
        return value;
    }
    DisplayTarget(IntPtr handle){
        var v=Read(handle);
        if(String.IsNullOrEmpty(v.device)||!Device.IsMatch(v.device))throw new DisplayUnavailable();
        Id=v.device;monitor=handle;Primary=(v.flags&1)!=0;
        bounds=v.bounds.Rect();Work=v.work.Rect();
        if(!bounds.Contains(Work))throw new DisplayUnavailable();
        // Older framework binaries can receive a coarse compatibility bucket
        // from GetScaleFactorForMonitor. Treat inventory DPI as a layout hint.
        // Re-measure our actual window after placement, before showing it.
        scale=Scale(handle);Dpi=Primary?(int)GetDpiForSystem():(scale*96+50)/100;
        if(Dpi<72||Dpi>480)throw new DisplayUnavailable();
    }
    static List<DisplayTarget> All(){
        var handles=new List<IntPtr>();
        if(!EnumDisplayMonitors(IntPtr.Zero,IntPtr.Zero,delegate(IntPtr h,IntPtr dc,IntPtr rect,IntPtr arg){
            if(handles.Count>=32)return false;
            handles.Add(h);return true;
        },IntPtr.Zero))throw new DisplayUnavailable();
        var list=handles.Select(h=>new DisplayTarget(h)).ToList();
        if(list.Count<1||list.Count>32||list.Count(v=>v.Primary)!=1||
           list.Select(v=>v.Id).Distinct(StringComparer.Ordinal).Count()!=list.Count)throw new DisplayUnavailable();
        return list.OrderByDescending(v=>v.Primary).ThenBy(v=>v.Id,StringComparer.Ordinal).ToList();
    }
    public string Json(){
        // The validated alphabet contains no quotes, whitespace or control characters.
        return String.Format(CultureInfo.InvariantCulture,
            "{{\"id\":\"{0}\",\"x\":{1},\"y\":{2},\"width\":{3},\"height\":{4},\"primary\":{5},\"dpi\":{6}}}",
            Id.Replace("\\","\\\\"),Work.X,Work.Y,Work.Width,Work.Height,Primary?"true":"false",Dpi);
    }
    public static int Inventory(){
        var displayList=All();
        foreach(var d in displayList)d.Check();
        Console.WriteLine("["+String.Join(",",displayList.Select(d=>d.Json()))+"]");
        return 0;
    }
    // The parent pins the exact approved inventory record, including coordinates,
    // work area, primary flag and scale. Standalone fixtures may omit the pin.
    public static void VerifyApproval(string approved,string actual,bool explicitDisplay,int count){
        if(approved!=null && ((!explicitDisplay && count!=1) ||
           !String.Equals(approved,actual,StringComparison.Ordinal)))throw new DisplayUnavailable();
    }
    public static DisplayTarget Select(bool explicitDisplay){
        var all=All();
        DisplayTarget selected;
        if(!explicitDisplay){
            selected=all.Single(d=>d.Primary);
        }else{
            var id=Console.ReadLine();
            if(id==null||id.Length>31||!Device.IsMatch(id))throw new DisplayUnavailable();
            selected=all.SingleOrDefault(d=>String.Equals(d.Id,id,StringComparison.Ordinal));
            if(selected==null)throw new DisplayUnavailable();
        }
        var approved=Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY");
        VerifyApproval(approved,selected.Json(),explicitDisplay,all.Count);
        selected.requireSingle=approved!=null&&!explicitDisplay;
        selected.Check();
        Active=selected;
        return Active;
    }
    public void Check(){
        if(requireSingle&&GetSystemMetrics(80)!=1)throw new DisplayUnavailable(); // SM_CMONITORS
        var v=Read(monitor);
        if(v.device!=Id||((v.flags&1)!=0)!=Primary||v.bounds.Rect()!=bounds||
           v.work.Rect()!=Work||Scale(monitor)!=scale||(Primary&&GetDpiForSystem()!=Dpi))throw new DisplayUnavailable();
    }
    public void ValidateWindow(IntPtr window){
        Check();
        uint dpi=GetDpiForWindow(window);
        if(window==IntPtr.Zero||MonitorFromWindow(window,0)!=monitor||dpi==0||
           (windowDpi!=0 && dpi!=windowDpi))throw new DisplayUnavailable();
        windowDpi=dpi;
    }
    public void CheckNotes(Form form){
        ValidateWindow(form.Handle);
        if(form.WindowState!=FormWindowState.Normal||!Work.Contains(form.Bounds))throw new DisplayUnavailable();
    }
    public Size Measure(IntPtr handle,int count){
        ValidateWindow(handle);
        return MonitorLayout.LaneSize(Work,count,(int)windowDpi);
    }
    public void CheckCalculator(AutomationElement app,Point? point){
        ValidateWindow(new IntPtr(app.Current.NativeWindowHandle));
        var box=app.Current.BoundingRectangle;
        if(box.IsEmpty||box.Width<=0||box.Height<=0||box.Left<bounds.Left||box.Top<bounds.Top||
           box.Right>bounds.Right||box.Bottom>bounds.Bottom||(point.HasValue&&!Work.Contains(point.Value)))
            throw new DisplayUnavailable();
    }
}

// Size text and controls together. On a high-scale display with a very small
// work area, budget for all four panes before assigning individual font sizes.
sealed class Metrics {
    readonly double scale;
    public Metrics(Size tile,int dpi){
        scale=Math.Max(.86,Math.Min(dpi/96.0,Math.Min((tile.Width-10)/410.0,(tile.Height-10)/177.0)));
    }
    public int Px(int value){return (int)Math.Round(scale*value);}
    public Font Type(int pixels,bool strong=false){
        return new Font("Segoe UI",Px(pixels),strong?FontStyle.Bold:FontStyle.Regular,GraphicsUnit.Pixel);
    }
    public void Prepare(Panel panel){
        panel.BackColor=Color.FromArgb(26,30,37);
        panel.Padding=new Padding(Px(15),Px(5),Px(15),Px(12));
    }
    public Button Save(string label,Color accent){
        var button=new Button{Text=label,Width=Px(98),Dock=DockStyle.Left,BackColor=Color.FromArgb(38,44,55),
            ForeColor=accent,FlatStyle=FlatStyle.Flat,Font=Type(13,true),TabStop=false};
        button.FlatAppearance.BorderColor=Color.FromArgb(65,73,86);
        return button;
    }
    public Label State(){
        return new Label{Text="Waiting",Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleRight,
            ForeColor=Color.FromArgb(186,195,210),Font=Type(13),AutoEllipsis=true};
    }
    public Panel Footer(Label status,Button button){
        var footer=new Panel{Height=Px(44),Dock=DockStyle.Bottom,Padding=new Padding(0,Px(10),0,0)};
        footer.Controls.Add(status);footer.Controls.Add(button);
        return footer;
    }
}
sealed class LaneTitle : Label {
    readonly string role,file;
    readonly Metrics metrics;
    public bool Draggable;
    public LaneTitle(Metrics style,string name,string path,Color accent){
        role=name;file=path;metrics=style;
        Text=AccessibleName=role+"  /  "+file;
        Dock=DockStyle.Top;Height=metrics.Px(43);ForeColor=accent;Font=style.Type(14,true);
        DoubleBuffered=true;
    }
    protected override void OnPaint(PaintEventArgs e){
        var g=e.Graphics;
        var flags=TextFormatFlags.VerticalCenter|TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis|TextFormatFlags.NoPadding;
        using(var light=metrics.Type(13)){
            int width=Math.Min(Width/2,TextRenderer.MeasureText(file,light).Width+4);
            int left=Draggable?metrics.Px(21):0;
            if(Draggable)using(var dots=new SolidBrush(Color.FromArgb(134,145,162))){
                int d=metrics.Px(2),pitch=metrics.Px(5);
                for(int x=0;x<2;x++)for(int y=-1;y<=1;y++)
                    g.FillRectangle(dots,2+x*pitch,(Height-d)/2+y*pitch,d,d);
            }
            TextRenderer.DrawText(g,role,Font,new Rectangle(left,0,Math.Max(1,Width-left-width-6),Height),ForeColor,flags);
            TextRenderer.DrawText(g,file,light,new Rectangle(Width-width,0,width,Height),Color.FromArgb(180,191,207),flags|TextFormatFlags.Right);
        }
    }
}
// The same ~446 px in a 1024 px frame took 200 ms for a quick target and
// 600 ms for close inspection. Durations describe motion only, never idle time.
static class PointerMotion {
    public const int Quick=200,Write=340,Review=460,Inspect=600;
    public static double Ease(double t){
        t=Math.Max(0,Math.Min(1,t));
        return t<.5?2*t*t:1-2*(1-t)*(1-t);
    }
    public static int Duration(double distance,int displayWidth,int referenceMs,bool animate){
        if(!animate||distance<=0||referenceMs<=0||displayWidth<=0)return 0;
        double reference=distance*1024.0/displayWidth;
        return (int)Math.Round(Math.Min(750,referenceMs*Math.Sqrt(reference/446.0)));
    }
    // Called with the rounded physical pixel that is about to be painted.
    // Never infer visibility of a path from its two endpoints.
    public static bool ObserverVisible(Rectangle bounds,Point next,Func<Point,bool> visible){
        return bounds.Contains(next)&&visible(next);
    }
}
sealed class Beacon : Form {
    readonly Color ink;
    readonly string label;
    readonly Panel pane;
    Rectangle clip;
    int badgeOffset;
    Point last,anchor=new Point(32,32);
    bool applied,tracking,observing;

    readonly Stopwatch arrival=new Stopwatch();

    public Color Accent { get { return ink; } }
    // Optional passive reader. The clip is an observed HWND on the
    // approved display. No change to interactive or editor markers.
    Func<Point,bool> observerVisible;
    public void RestrictObserver(Rectangle bounds,Func<Point,bool> visible=null){
        if(pane!=null||Visible||bounds.IsEmpty)throw new InvalidOperationException();
        clip=bounds;observing=true;observerVisible=visible;
    }
    public Point ObserverTip {get{return last;}}
    public int ObserverPaints {get;private set;}
    public Beacon(string name,int index,Panel panel=null,Metrics style=null) {
        pane=panel;
        ink=new[]{Color.FromArgb(121,235,193),Color.FromArgb(186,166,255),Color.FromArgb(132,195,255),Color.FromArgb(255,193,136)}[index];
        label=name;
        ShowInTaskbar=false;FormBorderStyle=FormBorderStyle.None;
        BackColor=TransparencyKey=Color.Fuchsia;
        StartPosition=FormStartPosition.Manual; TopMost=true; DoubleBuffered=true;AutoScaleMode=AutoScaleMode.None;
        Font=style==null?new Font("Segoe UI",9,FontStyle.Bold):style.Type(12,true);
        Size=new Size(style==null?230:Math.Min(DisplayTarget.Active.Work.Width,style.Px(index==1?338:205)),128);
    }
    protected override CreateParams CreateParams {
        get{var p=base.CreateParams;p.ExStyle|=0x080800a0;return p;}
    }
    protected override bool ShowWithoutActivation{get{return true;}}
    Point source,destination;
    long began,checkedAt;
    int duration;
    public void ClearTarget(){tracking=false;Hide();}
    public int Aim(Point point,long now,int referenceMs,int offset=0){
        if(pane!=null)clip=pane.RectangleToScreen(pane.ClientRectangle);
        badgeOffset=offset;
        tracking=true;
        source=Visible?last:point;destination=point;began=now;
        double d=Math.Sqrt(Math.Pow(point.X-source.X,2)+Math.Pow(point.Y-source.Y,2));
        duration=PointerMotion.Duration(d,DisplayTarget.Active.Width,referenceMs,SystemInformation.IsMenuAnimationEnabled);
        applied=false;
        Tick(now);Refresh();
        return duration;
    }
    public void Tick(long now){
        if(!tracking)return;
        double f=duration==0?1:PointerMotion.Ease((now-began)/(double)duration);
        var p=new Point(source.X+(int)Math.Round((destination.X-source.X)*f),source.Y+(int)Math.Round((destination.Y-source.Y)*f));
        if(observerVisible!=null&&!PointerMotion.ObserverVisible(clip,p,observerVisible)){
            ClearTarget();throw new InvalidOperationException();
        }
        if(last!=p||!Visible){
            last=p;
            var target=DisplayTarget.Active;
            var at=target==null?new Point(p.X-32,p.Y-32):MonitorLayout.Overlay(target.Work,p,Size);
            if(observing){
                // Leave room for the badge on the other side of the tip
                // when a measured point lies near the window's edges.
                if(clip.Right-p.X<135)at.X=Math.Min(target.Work.Right-Width,Math.Max(target.Work.Left,p.X-Width+34));
                if(clip.Bottom-p.Y<70)at.Y=Math.Min(target.Work.Bottom-Height,Math.Max(target.Work.Top,p.Y-Height+34));
            }
            var tip=new Point(p.X-at.X,p.Y-at.Y);
            if(tip!=anchor){anchor=tip;Invalidate();}
            if(pane!=null||observing)Invalidate();
            Location=at;
        }
        if(!Visible)Show();
        if(applied&&now-checkedAt<300)Invalidate();
    }
    public void Checked(long now){applied=true;checkedAt=now;arrival.Restart();Refresh();}
    public void MoveTo(Point point){
        var timer=Stopwatch.StartNew();
        int ms=Aim(point,0,PointerMotion.Quick);
        while(timer.ElapsedMilliseconds<ms){Host.Frame();Tick(timer.ElapsedMilliseconds);}
        Tick(ms);
    }
    protected override void OnPaint(PaintEventArgs e){
        var g=e.Graphics;
        if(pane!=null||observing){
            var visibleRegion=clip;
            visibleRegion.Offset(-Left,-Top);
            g.SetClip(visibleRegion);
            if(observing)ObserverPaints++;
        }
        g.TranslateTransform(anchor.X-20,anchor.Y-20);
        Point[] arrow={new Point(20,20),new Point(27,46),new Point(33,35),new Point(47,32)};
        if(anchor.X>Width-33||((pane!=null||observing)&&clip.Right-last.X<32))for(int j=0;j<arrow.Length;j++)arrow[j].X=40-arrow[j].X;
        if(anchor.Y>Height-33||((pane!=null||observing)&&clip.Bottom-last.Y<32))for(int j=0;j<arrow.Length;j++)arrow[j].Y=40-arrow[j].Y;
        using(var fill=new SolidBrush(ink))
        using(var stroke=new Pen(Color.FromArgb(22,27,36),3))
        using(var ring=new Pen(ink,3)){
            if(applied && arrival.ElapsedMilliseconds<240 && SystemInformation.IsMenuAnimationEnabled){
                int radius=5+(int)(arrival.ElapsedMilliseconds/10);
                g.DrawEllipse(ring,20-radius,20-radius,2*radius,2*radius);
            }
            g.DrawPolygon(stroke,arrow);g.FillPolygon(fill,arrow);
            var text=label+(applied?"  ✓":"");
            int height=Font.Height+8;
            var box=new Rectangle(37,43,Math.Min(200,TextRenderer.MeasureText(text,Font).Width+16),height);
            if(badgeOffset>0){box.X=20+badgeOffset;box.Y=20-height/2;}
            int right=Width-anchor.X-4,bottom=Height-anchor.Y-4;
            if(pane!=null||observing){
                right=Math.Min(right,clip.Right-last.X-6);
                bottom=Math.Min(bottom,clip.Bottom-last.Y-6);
            }
            if(box.Right-20>right)box.X=20+right-box.Width;
            if(box.Bottom-20>bottom)box.Y=20+bottom-box.Height;
            if(observing){
                if(box.Y<42)box.Y=10-height;
                if(box.X<clip.Left-last.X+24||box.Y<clip.Top-last.Y+24)return;
            }
            // Never relocate a badge into a sibling workspace, over the
            // checkbox text or directly over the pointer's current operation.
            if(box.X<24-anchor.X||box.Y<24-anchor.Y||
                (badgeOffset>0&&box.X<20+badgeOffset)||
                (box.Y<42&&(!observing||box.Bottom>15)&&box.X<51&&box.Right>15))return;
            using(var badge=new System.Drawing.Drawing2D.GraphicsPath()){
                badge.AddArc(box.Left,box.Top,14,14,180,90);badge.AddArc(box.Right-14,box.Top,14,14,270,90);
                badge.AddArc(box.Right-14,box.Bottom-14,14,14,0,90);badge.AddArc(box.Left,box.Bottom-14,14,14,90,90);
                badge.CloseFigure();g.FillPath(fill,badge);g.DrawPath(stroke,badge);
            }
            TextRenderer.DrawText(g,text,Font,box,Color.FromArgb(16,20,26),TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter|TextFormatFlags.PreserveGraphicsTranslateTransform|TextFormatFlags.PreserveGraphicsClipping|TextFormatFlags.SingleLine|TextFormatFlags.EndEllipsis);
        }
    }
}
sealed class Note : Form {
    bool editRequested;
    // Interactive work panes may allow a subsequent real click to focus an
    // editor after the operator explicitly requests it. No activation API.
    public void AllowEditing(){editRequested=true;UpdateStyles();}
    protected override bool ShowWithoutActivation{get{return true;}}
    protected override CreateParams CreateParams { get{var p=base.CreateParams;if(!editRequested)p.ExStyle|=0x08000000;return p;} }
}
static partial class Host {
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr ctx);
    [DllImport("user32.dll")] static extern IntPtr GetThreadDpiAwarenessContext();
    [DllImport("user32.dll")] static extern bool AreDpiAwarenessContextsEqual(IntPtr a,IntPtr b);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr hwnd,IntPtr after,int x,int y,int cx,int cy,uint flags);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr hwnd,uint flags);

    [DllImport("dwmapi.dll")] static extern int DwmFlush();
    public static void Frame(){
        Application.DoEvents();
        if(DwmFlush()!=0)Thread.Sleep(12);
        if(DisplayTarget.Active!=null)DisplayTarget.Active.Check();
    }
    static readonly object output=new object();
    static string Hash(string data){using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(Encoding.UTF8.GetBytes(data))).Replace("-","").ToLowerInvariant();}
    static void Ensure(bool valid){if(!valid)throw new InvalidDataException();}
    public static void Wait(int ms){
        var timer=Stopwatch.StartNew();
        while(timer.ElapsedMilliseconds<ms){Application.DoEvents();Thread.Sleep(6);}
    }
    static void Event(int index,string op,Point p,string value){
        lock(output){
            Console.WriteLine("{0}|{1}|{2}|{3}|{4}",index,op,p.X,p.Y,Hash(value));
            Console.Out.Flush();
        }
    }
    static Point Mid(Control c){
        Ensure(c.Visible && c.Enabled);
        return c.PointToScreen(new Point(c.Width/2,c.Height/2));
    }
    // All surfaces share one display clock. Each editor advances only on its own
    // measured text changes, content boundaries and control preconditions.
    interface IWorkLane : IDisposable {
        Label Heading {get;}
        void Reflow();
        void Hide();
        bool Visible();
        bool Advance(long now);
        void Finish(long now);
    }
    sealed class Lane : IWorkLane {
        public Label Heading {get;private set;}
        readonly int i;
        readonly string body,role,path;
        readonly Beacon cursor;
        readonly RichTextBox text;
        readonly Button save;
        readonly Label status;
        readonly Random pacing;
        bool ready,saved;
        int offset,phase;
        long due;
        Point savePoint;
        public Lane(int index,string name,string value,Panel panel,Metrics style) {
            i=index;role=name;body=value;path="Agent-"+(i+1)+".txt";
            cursor=new Beacon(role,i,panel,style);
            pacing=new Random(Convert.ToInt32(Hash(role+"."+i+"."+body).Substring(0,7),16));
            style.Prepare(panel);
            Heading=new LaneTitle(style,role,path,cursor.Accent);
            text=new RichTextBox{ReadOnly=true,DetectUrls=false,BorderStyle=BorderStyle.None,
                BackColor=panel.BackColor,ForeColor=Color.FromArgb(231,235,242),Font=style.Type(15),Dock=DockStyle.Fill};
            save=style.Save("Save draft",cursor.Accent);
            status=style.State();
            var bottom=style.Footer(status,save);
            panel.Controls.Add(text);panel.Controls.Add(Heading);panel.Controls.Add(bottom);
            save.Click+=delegate{
                if(!ready||saved||text.Text!=body)return;
                var bytes=Encoding.UTF8.GetBytes(text.Text);
                using(var f=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                    f.Write(bytes,0,bytes.Length);}
                Ensure(File.ReadAllBytes(path).SequenceEqual(bytes)&&File.ReadAllText(path)==body);
                saved=true;save.Enabled=false;save.Text="Saved";
            };
        }
        Point Caret(){
            var p=text.GetPositionFromCharIndex(text.TextLength);
            if(!text.ClientRectangle.Contains(p)&&text.TextLength>0)
                p=text.GetPositionFromCharIndex(text.TextLength-1);
            Ensure(text.ClientRectangle.Contains(p));
            if(p.Y+text.Font.Height/2<text.Height)p.Y+=text.Font.Height/2;
            return text.PointToScreen(p);
        }
        public void Reflow(){
            cursor.ClearTarget();
            if(phase==3)phase=2; // measure the Save button again before dispatch
            if(!saved){
                text.SelectionStart=text.TextLength;
                text.ScrollToCaret();
            }
        }
        public void Hide(){cursor.Hide();}
        public bool Visible(){
            return WindowFromPoint(Mid(text))==text.Handle &&
                (saved || (WindowFromPoint(Mid(save))==save.Handle && WindowFromPoint(Caret())==text.Handle));
        }
        public bool Advance(long now) {
            if(phase!=0)cursor.Tick(now);
            if(phase==4)return true;
            if(now<due)return false;
            if(phase==0){
                Point p=Caret();
                cursor.Aim(p,now,0);Event(i,"open",p,"");phase=1;
                status.Text="Unverified draft";
            } else if(phase==1){
                Ensure(text.Text==body.Substring(0,offset));
                int chunk=Math.Max(6,(body.Length+27)/28);
                int n=Math.Min(body.Length,offset+chunk+pacing.Next(0,11));
                for(int k=n-1;k>offset+chunk && n<body.Length;k--){
                    if(Char.IsWhiteSpace(body[k])){n=k+1;break;}
                }
                if(n<body.Length&&Char.IsHighSurrogate(body[n-1]))n++;
                text.AppendText(body.Substring(offset,n-offset));
                text.SelectionStart=text.TextLength;text.ScrollToCaret();offset=n;
                text.Refresh();Ensure(text.Text==body.Substring(0,n));
                var p=Caret();
                Ensure(WindowFromPoint(p)==text.Handle);
                int duration=cursor.Aim(p,now,PointerMotion.Write);
                Event(i,"insert",p,text.Text);
                status.Text="Draft   ·   "+n+" / "+body.Length;
                due=now+duration;
                if(offset==body.Length)phase=2;
            } else if(phase==2){
                savePoint=Mid(save);
                due=now+cursor.Aim(savePoint,now,PointerMotion.Quick);
                phase=3;
            } else if(phase==3){
                DisplayTarget.Active.CheckNotes(save.FindForm());
                Ensure(Mid(save)==savePoint && WindowFromPoint(savePoint)==save.Handle && text.Text==body);
                ready=true;save.PerformClick();Ensure(saved);
                Event(i,"save",savePoint,body);
                cursor.Checked(now);status.ForeColor=cursor.Accent;
                status.Text="Draft   ·   Bytes verified";
                phase=4;
            }
            return false;
        }
        public void Finish(long now){cursor.Tick(now);}
        public void Dispose(){cursor.Dispose();}
    }
    // Narrow JSON subset emitted by the trusted table profiler. No model-generated
    // expressions, spreadsheet formulas, headers or filenames reach the widgets.
    static readonly string[] Headers={"column","blank","numeric","sum"};
    static string[][] ReadColumns(){
        var line=Console.ReadLine();
        Ensure(line!=null && line.Length<=8192);
        var json=new UTF8Encoding(false,true).GetString(Convert.FromBase64String(line));
        const string ws=@"[ \t\r\n]*";
        var start=Regex.Match(json,@"\A"+ws+@"\["+ws+@"\["+ws+@"""column"""+ws+","+ws+@"""blank"""+ws+","+ws+@"""numeric"""+ws+","+ws+@"""sum"""+ws+@"\]"+ws);
        Ensure(start.Success);
        var row=new Regex(@"\G,"+ws+@"\["+ws+@"""([1-9]|1[0-2])"""+ws+","+ws+
            @"""(0|[1-9][0-9]{0,4})"""+ws+","+ws+@"""(0|[1-9][0-9]{0,4})"""+ws+","+ws+
            @"""(-?[0-9]{1,28}(?:\.[0-9]{1,6})?)?"""+ws+@"\]"+ws);
        var columns=new List<string[]>();
        var ids=new HashSet<string>();
        int pos=start.Length;
        while(pos<json.Length && json[pos]==','){
            var match=row.Match(json,pos);
            Ensure(match.Success && columns.Count<12);
            var values=new[]{match.Groups[1].Value,match.Groups[2].Value,match.Groups[3].Value,match.Groups[4].Value};
            Ensure(ids.Add(values[0]) && values[3].Length<=28);
            int blank=int.Parse(values[1],CultureInfo.InvariantCulture);
            int numeric=int.Parse(values[2],CultureInfo.InvariantCulture);
            Ensure(blank+numeric<=10000 && (values[3]=="" || numeric>0));
            columns.Add(values);pos+=match.Length;
        }
        Ensure(columns.Count>0 && Regex.IsMatch(json.Substring(pos),@"\A\]"+ws+@"\z"));
        return columns.ToArray();
    }
    static int ColumnNumber(string[] row){return int.Parse(row[0],CultureInfo.InvariantCulture);}
    static string CheckText(string[] row){
        return "Column "+row[0]+": "+(row[1]=="0"?"complete":row[1]+" blank");
    }
    static string TableText(IEnumerable<string[]> rows){
        return string.Join("\n",new[]{Headers}.Concat(rows).Select(row=>string.Join("\t",row)));
    }
    sealed class ProjectLane : IWorkLane {
        public Label Heading {get;private set;}
        readonly int i;
        readonly string[][] rows;
        readonly string path,expected;
        readonly Beacon cursor;
        readonly DataGridView grid;
        readonly CheckedListBox checklist;
        readonly Control surface;
        readonly Label status;
        readonly Button save;
        int next;
        bool ready,saved;
        Point contact;
        long due;
        enum Phase { Open, Row, ReviewApproach, Review, Sort, SaveApproach, Save, Finished }
        Phase phase;
        public ProjectLane(int index,string role,string[][] input,Panel panel,Metrics style){
            i=index;rows=input;
            path=i==0?"Table.tsv":"Checks.txt";
            expected=i==0?TableText(rows.OrderByDescending(ColumnNumber)):string.Join("\n",rows.Select(CheckText));
            cursor=new Beacon(role,i,panel,style);
            style.Prepare(panel);
            Heading=new LaneTitle(style,role,path,cursor.Accent);
            save=style.Save(i==0?"Save table":"Save checks",cursor.Accent);
            status=style.State();
            var bottom=style.Footer(status,save);
            if(i==0){
                grid=new DataGridView{ReadOnly=true,AllowUserToAddRows=false,AllowUserToDeleteRows=false,
                    AllowUserToOrderColumns=false,AllowUserToResizeColumns=false,AllowUserToResizeRows=false,
                    RowHeadersVisible=false,BorderStyle=BorderStyle.None,MultiSelect=false,EnableHeadersVisualStyles=false,
                    AutoSizeColumnsMode=DataGridViewAutoSizeColumnsMode.Fill,ScrollBars=ScrollBars.Vertical,
                    ColumnHeadersHeightSizeMode=DataGridViewColumnHeadersHeightSizeMode.DisableResizing,
                    ColumnHeadersHeight=style.Px(26),ColumnHeadersBorderStyle=DataGridViewHeaderBorderStyle.None,
                    BackgroundColor=panel.BackColor,GridColor=Color.FromArgb(46,53,63),
                    CellBorderStyle=DataGridViewCellBorderStyle.SingleHorizontal,ClipboardCopyMode=DataGridViewClipboardCopyMode.Disable};
                grid.RowTemplate.Height=style.Px(24);
                grid.DefaultCellStyle.BackColor=panel.BackColor;
                grid.DefaultCellStyle.ForeColor=Color.FromArgb(224,231,240);
                grid.DefaultCellStyle.SelectionBackColor=Color.FromArgb(36,66,62);
                grid.DefaultCellStyle.SelectionForeColor=cursor.Accent;
                grid.DefaultCellStyle.Padding=new Padding(style.Px(4),0,0,0);
                grid.ColumnHeadersDefaultCellStyle.BackColor=Color.FromArgb(36,42,51);
                grid.ColumnHeadersDefaultCellStyle.ForeColor=Color.FromArgb(193,205,219);
                grid.ColumnHeadersDefaultCellStyle.Font=style.Type(12,true);
                grid.ColumnHeadersDefaultCellStyle.WrapMode=DataGridViewTriState.False;
                for(int j=0;j<Headers.Length;j++){
                    grid.Columns.Add(new DataGridViewTextBoxColumn{Name=Headers[j],HeaderText=Headers[j],
                        ValueType=j==0?typeof(int):typeof(string),FillWeight=j==3?130:90,
                        SortMode=j==0?DataGridViewColumnSortMode.Programmatic:DataGridViewColumnSortMode.NotSortable});
                }
                surface=grid;
            }else{
                checklist=new CheckedListBox{BorderStyle=BorderStyle.None,IntegralHeight=false,
                    CheckOnClick=true,BackColor=panel.BackColor,ForeColor=Color.White};
                surface=checklist;
            }
            surface.Dock=DockStyle.Fill;surface.Font=style.Type(13);
            panel.Controls.Add(surface);panel.Controls.Add(Heading);panel.Controls.Add(bottom);
            save.Click+=delegate{
                if(!ready||saved)return;
                var actual=ReadSurface();
                Ensure(actual==expected);
                var data=new UTF8Encoding(false,true).GetBytes(actual);
                using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                    file.Write(data,0,data.Length);
                }
                Ensure(File.ReadAllBytes(path).SequenceEqual(data));
                saved=true;save.Enabled=false;save.Text="Saved";
            };
        }
        string ReadSurface(){
            if(grid!=null){
                Ensure(grid.Rows.Count==next && grid.Columns.Count==Headers.Length);
                for(int j=0;j<Headers.Length;j++)Ensure(grid.Columns[j].HeaderText==Headers[j]);
                return TableText(grid.Rows.Cast<DataGridViewRow>().Select(r=>
                    r.Cells.Cast<DataGridViewCell>().Select(c=>Convert.ToString(c.Value,CultureInfo.InvariantCulture)).ToArray()));
            }
            Ensure(checklist.Items.Count==next);
            var lines=new List<string>();
            for(int j=0;j<next;j++){
                var row=rows[j];
                Ensure(checklist.GetItemChecked(j)==(row[1]=="0"));
                var label=(string)checklist.Items[j];
                Ensure(label==CheckText(row));
                lines.Add(label);
            }
            return string.Join("\n",lines);
        }
        Point OnSurface(Rectangle rect,bool checkbox){
            var r=Rectangle.Intersect(surface.ClientRectangle,rect);
            Ensure(r.Width>2&&r.Height>2);
            var p=surface.PointToScreen(new Point(r.Left+(checkbox?Math.Min(8,r.Width-1):r.Width/2),r.Top+r.Height/2));
            Ensure(WindowFromPoint(p)==surface.Handle);
            return p;
        }
        Point Header(){return OnSurface(grid.GetCellDisplayRectangle(0,-1,true),false);}
        Point CheckPoint(){return OnSurface(checklist.GetItemRectangle(next),true);}
        void ApproachCheck(long now){
            if(!checklist.ClientRectangle.Contains(checklist.GetItemRectangle(next)))checklist.TopIndex=next;
            checklist.Refresh();
            contact=CheckPoint();
            int gutter=TextRenderer.MeasureText((string)checklist.Items[next],checklist.Font).Width+checklist.Font.Height*2;
            due=now+cursor.Aim(contact,now,PointerMotion.Inspect,gutter);
            phase=Phase.Review;
        }
        public void Reflow(){
            cursor.ClearTarget();
            // Discard pending screen points. Never add a row or toggle a box twice.
            if(phase==Phase.Review)phase=Phase.ReviewApproach;
            else if(phase==Phase.Sort)phase=Phase.Row;
            else if(phase==Phase.Save)phase=Phase.SaveApproach;
        }
        public void Hide(){cursor.Hide();}
        public bool Visible(){
            return WindowFromPoint(Mid(surface))==surface.Handle &&
                (saved || WindowFromPoint(Mid(save))==save.Handle);
        }
        public bool Advance(long now){
            if(phase!=Phase.Open)cursor.Tick(now);
            if(phase==Phase.Finished)return true;
            if(now<due)return false;
            if(phase==Phase.Open){
                var point=grid!=null?Header():Mid(surface);
                cursor.Aim(point,now,0);
                Event(i,"open",point,"");
                phase=Phase.Row;
                status.Text=grid!=null?"Loading rows":"Checking blanks";
            }else if(phase==Phase.Row && next<rows.Length){
                var row=rows[next];
                if(grid!=null){
                    int n=grid.Rows.Add(ColumnNumber(row),row[1],row[2],row[3]);
                    Ensure(n==next);next++;
                    grid.CurrentCell=grid.Rows[n].Cells[3];
                    grid.Refresh();
                    var p=OnSurface(grid.GetCellDisplayRectangle(3,n,true),false);
                    string view=ReadSurface();
                    Ensure(view==TableText(rows.Take(next)));
                    due=now+cursor.Aim(p,now,PointerMotion.Review);
                    Event(i,"row",p,view);
                    status.Text=next+" / "+rows.Length+" rows";
                }else{
                    Ensure(checklist.Items.Add(CheckText(row),false)==next);
                    // Scrolling and state are independent of native keyboard focus.
                    // Avoid the OS-wide selected-row fill during background review.
                    ApproachCheck(now);
                }
            }else if(phase==Phase.ReviewApproach){
                ApproachCheck(now);
            }else if(phase==Phase.Review){
                Ensure(contact==CheckPoint() && !checklist.GetItemChecked(next));
                bool complete=rows[next][1]=="0";
                if(complete)checklist.SetItemChecked(next,true);
                checklist.Refresh();
                next++;
                var view=ReadSurface();
                Event(i,"check",contact,view);
                if(complete)cursor.Checked(now);
                status.Text=checklist.CheckedItems.Count+" of "+next+" complete";
                phase=Phase.Row;
            }else if(phase==Phase.Row && grid!=null){
                contact=Header();
                status.Text="Sort by column";
                due=now+cursor.Aim(contact,now,PointerMotion.Inspect);phase=Phase.Sort;
            }else if(phase==Phase.Sort){
                Ensure(contact==Header() && ReadSurface()==TableText(rows));
                grid.Sort(grid.Columns[0],System.ComponentModel.ListSortDirection.Descending);
                grid.Columns[0].HeaderCell.SortGlyphDirection=SortOrder.Descending;
                grid.CurrentCell=grid.Rows[0].Cells[0];
                grid.FirstDisplayedScrollingRowIndex=0;
                grid.Refresh();
                var view=ReadSurface();
                Ensure(view==expected);
                Event(i,"sort",contact,view);
                cursor.Checked(now);status.Text="Descending";
                phase=Phase.SaveApproach;
            }else if(phase==Phase.Row || phase==Phase.SaveApproach){
                Ensure(ReadSurface()==expected);
                contact=Mid(save);
                due=now+cursor.Aim(contact,now,PointerMotion.Quick);
                phase=Phase.Save;
            }else if(phase==Phase.Save){
                DisplayTarget.Active.CheckNotes(save.FindForm());
                Ensure(contact==Mid(save) && WindowFromPoint(contact)==save.Handle);
                ready=true;save.PerformClick();Ensure(saved);
                Event(i,"save",contact,expected);
                cursor.Checked(now);status.ForeColor=cursor.Accent;
                status.Text=next+" rows   ·   Bytes verified";
                phase=Phase.Finished;
            }
            return false;
        }
        public void Finish(long now){cursor.Tick(now);}
        public void Dispose(){cursor.Dispose();}
    }
    // No modal drag loop or global input hook. WinForms delivers the operator's
    // gesture to the header. Only the host frame loop may commit a new layout.
    sealed class TileDrag {
        [DllImport("user32.dll")] static extern IntPtr BeginDeferWindowPos(int count);
        [DllImport("user32.dll")] static extern IntPtr DeferWindowPos(IntPtr batch,IntPtr window,IntPtr after,int x,int y,int width,int height,uint flags);
        [DllImport("user32.dll")] static extern bool EndDeferWindowPos(IntPtr batch);
        readonly Note form;
        readonly TileLayout tiles;
        readonly List<IWorkLane> lanes;
        readonly Stopwatch held=new Stopwatch();
        int source=-1,hover=-1,drop=-1;
        bool enabled;
        public TileDrag(Note owner,TileLayout layout,List<IWorkLane> work){
            form=owner;tiles=layout;lanes=work;
            enabled=lanes.Count>1;
            if(enabled)for(int i=0;i<work.Count;i++)Bind(i,work[i].Heading);
        }
        void Bind(int index,Label header){
            ((LaneTitle)header).Draggable=true;
            header.AccessibleDescription="Drag this title over a different pane to swap positions.";
            header.Cursor=Cursors.SizeAll;
            header.MouseDown+=delegate(object sender,MouseEventArgs e){
                if(!enabled||source!=-1||e.Button!=MouseButtons.Left)return;
                source=index;held.Restart();
                header.BackColor=Color.FromArgb(47,55,69);
            };
            header.MouseMove+=delegate(object sender,MouseEventArgs e){
                if(source==index&&drop<0)Highlight(Hit(header.PointToScreen(e.Location)));
            };
            header.MouseUp+=delegate(object sender,MouseEventArgs e){
                if(source!=index||drop>=0||e.Button!=MouseButtons.Left)return;
                drop=Hit(header.PointToScreen(e.Location));
                if(drop<0)Reset();
            };
            header.MouseCaptureChanged+=delegate{
                if(source==index&&drop<0&&!header.Capture)Reset();
            };
        }
        int Hit(Point point){
            if(GetAncestor(WindowFromPoint(point),2)!=form.Handle)return -1;
            return tiles.DropTarget(source,form.PointToClient(point));
        }
        void Highlight(int target){
            if(target==hover)return;
            if(hover>=0)lanes[hover].Heading.BackColor=Color.Empty;
            hover=target;
            if(hover>=0)lanes[hover].Heading.BackColor=Color.FromArgb(44,75,74);
        }
        void Reset(){
            var header=lanes[source].Heading;
            Highlight(-1);source=drop=-1;held.Reset();
            header.BackColor=Color.Empty;
            if(header.Capture)header.Capture=false;
        }
        public void Finish(){
            enabled=false;
            if(lanes.Count>1)foreach(var lane in lanes){
                lane.Heading.Cursor=Cursors.Default;
                ((LaneTitle)lane.Heading).Draggable=false;
                lane.Heading.Invalidate();
            }
        }
        public bool PauseFrame(){
            if(source<0)return false;
            if(held.ElapsedMilliseconds>6000 || (drop<0&&(Control.MouseButtons&MouseButtons.Left)==0)){
                Reset();return false;
            }
            if(drop>=0){
                // Both HWNDs share a parent. Move them in one refresh without
                // changing focus or z-order, then remeasure before any dispatch.
                var pair=new[]{source,drop};
                Ensure(tiles.Swap(source,drop));
                foreach(int i in pair)lanes[i].Hide();
                IntPtr batch=BeginDeferWindowPos(pair.Length);
                Ensure(batch!=IntPtr.Zero);
                foreach(int i in pair){
                    var r=tiles.Bounds(i);
                    batch=DeferWindowPos(batch,lanes[i].Heading.Parent.Handle,IntPtr.Zero,
                        r.X,r.Y,r.Width,r.Height,0x0014); // SWP_NOACTIVATE | SWP_NOZORDER
                    Ensure(batch!=IntPtr.Zero);
                }
                Ensure(EndDeferWindowPos(batch));
                foreach(int i in pair){
                    Control panel=lanes[i].Heading.Parent;
                    Ensure(panel.Parent==form&&panel.Bounds==tiles.Bounds(i)&&form.ClientRectangle.Contains(panel.Bounds));
                    panel.PerformLayout();
                    lanes[i].Reflow();
                }
                Reset();form.Refresh();
            }
            return true;
        }
    }
    static int Notes(bool project,bool explicitDisplay){
        int count=int.Parse(Console.ReadLine(),CultureInfo.InvariantCulture);Ensure(count>=(project?2:1)&&count<=4);
        var names=new string[count];var values=new string[count];
        for(int i=0;i<count;i++){
            names[i]=Console.ReadLine();Ensure(Regex.IsMatch(names[i],@"\A[A-Za-z]{1,24}\z"));
            values[i]=new UTF8Encoding(false,true).GetString(Convert.FromBase64String(Console.ReadLine()));
            Ensure(values[i].Length>=1&&values[i].Length<=16000&&!values[i].Contains('\0')&&!values[i].Contains('\r'));
        }
        var columns=project?ReadColumns():null;
        var target=DisplayTarget.Select(explicitDisplay);
        var screen=target.Work;
        int cols=count>1?2:1,rows=count>2?2:1;
        var size=MonitorLayout.LaneSize(screen,count,target.Dpi);
        int w=size.Width,h=size.Height;
        var lanes=new List<IWorkLane>();
        string caption=project?"Table review":"Windows notes";
        using(var form=new Note()){
            form.StartPosition=FormStartPosition.Manual;
            form.AutoScaleMode=AutoScaleMode.None;
            form.Text="SwarmOS   /   "+caption;form.TopMost=true;
            form.FormBorderStyle=FormBorderStyle.FixedToolWindow;
            form.BackColor=Color.FromArgb(15,17,22);
            form.ClientSize=new Size(w*cols+16,h*rows+80);
            form.Bounds=MonitorLayout.Center(screen,form.Size);
            // Create the handle on the chosen monitor, then center again using
            // measured DPI and the final non-client metrics before showing it.
            target.Check();
            var handle=form.Handle;
            int lines=values.Skip(project?2:0).Select(body=>
                body.Split('\n').Sum(line=>Math.Max(1,(line.Length+53)/54))).DefaultIfEmpty(0).Max();
            var budget=target.Measure(handle,count);
            size=MonitorLayout.FitContent(budget,target.WindowDpi,project?columns.Length:0,lines);
            var style=new Metrics(size,target.WindowDpi);
            w=size.Width;h=size.Height;
            form.ClientSize=new Size(w*cols+16,h*rows+80);
            form.Bounds=MonitorLayout.Center(screen,form.Size);
            target.CheckNotes(form);
            var normalTitle="SwarmOS    /    "+caption+(count>1?"      ·      Drag titles to swap":"");
            int stopWidth=style.Px(92);
            var title=new Label{Text=normalTitle,AutoEllipsis=true,ForeColor=Color.FromArgb(226,232,242),Font=style.Type(14,true),
                Bounds=new Rectangle(18,9,form.ClientSize.Width-stopWidth-52,44),TextAlign=ContentAlignment.MiddleLeft};
            var exit=new Button{Text="Stop   Esc",BackColor=form.BackColor,ForeColor=Color.White,Font=style.Type(13),
                FlatStyle=FlatStyle.Flat,Width=stopWidth,Height=Math.Min(46,style.Px(32)),Left=form.ClientSize.Width-stopWidth-14};
            exit.Top=(64-exit.Height)/2;
            exit.FlatAppearance.BorderColor=Color.FromArgb(67,75,89);
            bool completed=false;
            exit.Click+=delegate{if(completed)form.Close();else Environment.Exit(5);};
            form.Controls.Add(title);form.Controls.Add(exit);
            try{
                var tiles=new TileLayout(count,size);
                for(int i=0;i<count;i++){
                    var panel=new Panel{Bounds=tiles.Bounds(i)};
                    form.Controls.Add(panel);
                    if(project && i<2)lanes.Add(new ProjectLane(i,names[i],columns,panel,style));
                    else lanes.Add(new Lane(i,names[i],values[i],panel,style));
                }
                var drag=new TileDrag(form,tiles,lanes);
                target.CheckNotes(form);
                form.Show();
                Ensure(SetWindowPos(handle,new IntPtr(-1),0,0,0,0,0x0053));
                form.Refresh();
                var clock=Stopwatch.StartNew();var covered=new Stopwatch();
                var origin=form.Location;
                while(true){
                    Frame();
                    if(!form.Visible)return 5;
                    target.CheckNotes(form);
                    if(origin!=form.Location){
                        origin=form.Location;
                        foreach(var lane in lanes)lane.Reflow();
                        continue;
                    }
                    if(drag.PauseFrame()){
                        clock.Stop();
                        foreach(var lane in lanes)lane.Hide();
                        title.Text="Paused     /     Drop on another pane to swap";
                        continue;
                    }
                    long now=clock.ElapsedMilliseconds;
                    if(!lanes.All(l=>l.Visible())){
                        if(!covered.IsRunning){covered.Restart();clock.Stop();foreach(var lane in lanes)lane.Hide();title.Text="Paused     /     Uncover the window to resume";}
                        if(covered.ElapsedMilliseconds>7000)return 10;
                        continue;
                    }
                    if(!clock.IsRunning){covered.Reset();clock.Start();title.Text=normalTitle;}
                    bool done=true;
                    foreach(var lane in lanes)if(!lane.Advance(now))done=false;
                    if(done)break;
                }
                drag.Finish();
                title.Text="Bytes verified    /    "+count+(count==1?" file":" files")+(count>(project?2:0)?"    ·    Draft content unverified":"");
                completed=true;exit.Text="Close";
                var doneTime=clock.ElapsedMilliseconds;
                while(form.Visible&&clock.ElapsedMilliseconds-doneTime<1800){
                    target.CheckNotes(form);
                    if(origin!=form.Location)break;
                    if(!lanes.All(l=>l.Visible()))break;
                    foreach(var lane in lanes)lane.Finish(clock.ElapsedMilliseconds);
                    Frame();
                }
                return 0;
            }finally{foreach(var lane in lanes)lane.Dispose();}
        }
    }
    // Calculator UIA strings contain a localized prompt. A pending decimal
    // has a separate spoken suffix, even when the display still looks like 0.
    // See microsoft/calculator src/Calculator/Resources/*/Resources.resw,
    // Format_CalculatorResults, Format_CalculatorResults_Decimal.
    static readonly string[][] CalculatorLabels={
        new[]{"Display is ","Expression is "},
        new[]{"Die Anzeige lautet ","Der Ausdruck lautet "},
        new[]{"L’affichage est ","L’expression est "},
        new[]{"Lo schermo è ","L'espressione è "},
        new[]{"La pantalla muestra ","La expresión es "},
        new[]{"A exibição é ","Expression é "},
        new[]{"显示为 ","表达式为 "},
        new[]{"表示は ","式は "},
    };
    static bool EmptyExpression(string raw){
        return raw==""||CalculatorLabels.Any(v=>raw==v[1]||raw==v[1].TrimEnd(' '));
    }
    static string CalculatorInteger(string raw,NumberFormatInfo fmt){
        if(String.IsNullOrEmpty(raw)||raw.Length>100||fmt==null)return null;
        foreach(var names in CalculatorLabels){
            if(!raw.StartsWith(names[0],StringComparison.Ordinal))continue;
            raw=raw.Substring(names[0].Length);
            if(names[0]=="表示は "){
                if(!raw.EndsWith(" です",StringComparison.Ordinal))return null;
                raw=raw.Substring(0,raw.Length-3);
            }
            break;
        }
        bool negative=raw.StartsWith("-",StringComparison.Ordinal)||raw.StartsWith("\u2212",StringComparison.Ordinal);
        if(negative)raw=raw.Substring(1);
        string group=fmt.NumberGroupSeparator,decimalMark=fmt.NumberDecimalSeparator;
        if(String.IsNullOrEmpty(decimalMark)||raw.Contains(decimalMark))return null;
        // Normalize NBSP width variants used by Windows and .NET. Never infer
        // a locale from the value or silently drop punctuation/decimal marks.
        if(group=="\u00a0"||group=="\u202f"){
            if(decimalMark=="\u00a0"||decimalMark=="\u202f")return null;
            raw=raw.Replace('\u00a0',group[0]).Replace('\u202f',group[0]);
        }
        string digits=raw;
        if(!String.IsNullOrEmpty(group)&&raw.Contains(group)){
            if(group.Length!=1||",.'\u2019 \u00a0\u202f\u066c".IndexOf(group[0])<0)return null;
            digits=raw.Replace(group,"");
        }
        if(!Regex.IsMatch(digits,@"\A(?:0|[1-9][0-9]{0,11})\z")||(negative&&digits=="0"))return null;
        if(raw!=digits&&raw!=long.Parse(digits,CultureInfo.InvariantCulture).ToString("N0",fmt))return null;
        return negative?"-"+digits:digits;
    }
    static AutomationElement Find(AutomationElement root,string id,int pid){
        var matches=root.FindAll(TreeScope.Descendants,new PropertyCondition(AutomationElement.AutomationIdProperty,id));
        if(matches.Count==0)return null;
        Ensure(matches.Count==1&&matches[0].Current.ProcessId==pid&&!matches[0].Current.IsPassword);
        return matches[0];
    }
    static string Number(AutomationElement root,int pid){
        var item=Find(root,"CalculatorResults",pid);
        Ensure(item!=null&&!item.Current.IsOffscreen);
        string parsed=CalculatorInteger(item.Current.Name,CultureInfo.CurrentCulture.NumberFormat);
        Ensure(parsed!=null);return parsed;
    }
    static string Key(char c){
        if(Char.IsDigit(c))return "num"+c+"Button";
        return c=='+'?"plusButton":c=='-'?"minusButton":c=='*'?"multiplyButton":"equalButton";
    }
    static Point ButtonPoint(AutomationElement b,int pid){
        Ensure(b!=null && b.Current.ProcessId==pid && b.Current.IsEnabled && !b.Current.IsOffscreen && b.Current.ControlType==ControlType.Button);
        var r=b.Current.BoundingRectangle;
        Ensure(!r.IsEmpty && r.Width>5 && r.Height>5);
        return new Point((int)(r.Left+r.Width/2),(int)(r.Top+r.Height/2));
    }
    static Process SingleCalculator(){
        Process result=null;
        int session;
        using(var me=Process.GetCurrentProcess())session=me.SessionId;
        var all=Process.GetProcessesByName("CalculatorApp").Concat(Process.GetProcessesByName("Calculator")).ToArray();
        try{
            var found=all.Where(p=>p.SessionId==session).SingleOrDefault();
            if(found!=null)Ensure(found.StartTime!=DateTime.MinValue&&!found.HasExited);
            result=found;return found;
        }finally{foreach(var p in all)if(p!=result)p.Dispose();}
    }
    // Reuse the native client with verified AutoSetFocus(false). Only this
    // calculator path is extended; no new generic UIA action is exposed.
    static partial class Access {
        [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr root,Visitor visit,IntPtr data);
        static bool CalculatorImage(string family,string full,string location,string image,string apps){
            return family=="Microsoft.WindowsCalculator_8wekyb3d8bbwe"&&
                Regex.IsMatch(full,@"\AMicrosoft\.WindowsCalculator_[0-9]+(?:\.[0-9]+){3}_(?:x86|x64|arm64|arm|neutral)__8wekyb3d8bbwe\z")&&
                Same(location,Path.Combine(apps,full))&&Same(image,Path.Combine(location,"CalculatorApp.exe"));
        }
        public static void VerifyCalculator(Process process){
            var family=new StringBuilder(256);var full=new StringBuilder(256);var root=new StringBuilder(1024);
            uint a=256,b=256,c=1024;
            string apps=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"WindowsApps");
            IntPtr handle=OpenProcess(0x1000,false,process.Id);
            Ensure(handle!=IntPtr.Zero);
            try{
                Ensure(!process.HasExited&&GetPackageFamilyName(handle,ref a,family)==0&&
                    GetPackageFullName(handle,ref b,full)==0&&GetPackagePathByFullName(full.ToString(),ref c,root)==0&&
                    CalculatorImage(family.ToString(),full.ToString(),root.ToString(),process.MainModule.FileName,apps));
            }finally{CloseHandle(handle);}
        }
        static bool CalculatorFrame(string klass,bool direct,bool systemHost){
            return direct?(klass=="Windows.UI.Core.CoreWindow"||klass=="WinUIDesktopWin32WindowClass"):
                (klass=="ApplicationFrameWindow"&&systemHost);
        }
        static bool OneRoot(int count,IntPtr actual,IntPtr expected){
            return count==1&&actual!=IntPtr.Zero&&(expected==IntPtr.Zero||actual==expected);
        }
        // A single packaged PID can back several top-level windows. Resolve
        // by Win32 ownership before reading any UIA text. Never use titles.
        public static AutomationElement CalculatorWindow(int pid,IntPtr expected){
            int count=0;IntPtr candidate=IntPtr.Zero;
            bool valid=true;
            bool complete=EnumWindows(delegate(IntPtr h,IntPtr unused){
                try{
                    int owner=Pid(h);
                    bool direct=owner==pid;
                    bool systemHost=false;
                    if(!direct){
                        var name=new StringBuilder(128);
                        if(GetClassName(h,name,name.Capacity)==0||name.ToString()!="ApplicationFrameWindow")return true;
                        bool child=false;
                        EnumChildWindows(h,delegate(IntPtr w,IntPtr context){if(Pid(w)==pid)child=true;return !child;},IntPtr.Zero);
                        if(!child)return true;
                        using(var host=Process.GetProcessById(owner))
                            systemHost=Same(host.MainModule.FileName,Path.Combine(Environment.SystemDirectory,"ApplicationFrameHost.exe"));
                    }else if(!IsWindowVisible(h)&&Class(h)!="Windows.UI.Core.CoreWindow"&&Class(h)!="WinUIDesktopWin32WindowClass"){
                        // Non-document thread dispatcher/helper windows.
                        return true;
                    }
                    if(!CalculatorFrame(Class(h),direct,systemHost)){valid=false;return false;}
                    count++;candidate=h;
                    return count<2;
                }catch{valid=false;return false;}
            },IntPtr.Zero);
            Ensure(complete&&valid);
            if(count==0&&expected==IntPtr.Zero)return null;
            Ensure(OneRoot(count,candidate,expected));
            // A newly created frame can still be cloaked or have no content.
            // Allow startup to finish before the first bind only.
            if(expected==IntPtr.Zero){
                int cloak;Bounds r;
                if(!IsWindowVisible(candidate)||!IsWindowEnabled(candidate)||IsIconic(candidate)
                    ||DwmGetWindowAttribute(candidate,14,out cloak,4)!=0||cloak!=0
                    ||!GetWindowRect(candidate,out r)||r.Rect().Width<100||r.Rect().Height<60)return null;
            }
            Visible(candidate);
            var root=AutomationElement.FromHandle(candidate);
            if(expected==IntPtr.Zero&&root.Current.IsOffscreen)return null;
            Ensure(!root.Current.IsOffscreen&&root.Current.NativeWindowHandle==candidate.ToInt32());
            return root;
        }
        public static IntPtr Foreground(){return GetForegroundWindow();}
        public static bool ExposedButton(IntPtr window,int pid,AutomationElement button,Point point){
            var hit=WindowFromPoint(point);
            if(hit==IntPtr.Zero||GetAncestor(hit,2)!=window)return false;
            int owner=Pid(hit);if(owner!=pid&&owner!=Pid(window))return false;
            var element=AutomationElement.FromPoint(new System.Windows.Point(point.X,point.Y));
            return element!=null&&element.Current.ProcessId==pid&&Automation.Compare(element,button);
        }
        public static Action CalculatorInvoke(AutomationElement button,Point point){
            var client=BackgroundClient();
            var invoke=(InvokeAction)Pattern(client,point,button,InvokePattern.Pattern);
            return delegate{
                int focus;client.GetAutoSetFocus(out focus);
                Ensure(focus==0);invoke.Invoke();
            };
        }
    }
    static int Calculate(bool explicitDisplay){
        string expr=Console.ReadLine();
        var parts=Regex.Match(expr,@"\A(0|[1-9][0-9]{0,5})([-+*])(0|[1-9][0-9]{0,5})\z");
        Ensure(parts.Success);
        long a=long.Parse(parts.Groups[1].Value),b=long.Parse(parts.Groups[3].Value);
        char op=parts.Groups[2].Value[0];
        long total=op=='+'?a+b:op=='-'?a-b:a*b;
        var display=DisplayTarget.Select(explicitDisplay);
        var target=SingleCalculator();
        try{
            var start=DateTime.UtcNow;
            bool launched=target==null;
            if(launched){
                if(explicitDisplay)return 11;
                display.Check();
                using(var launcher=Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"calc.exe")){UseShellExecute=false})){
                    Ensure(launcher!=null);
                }
            }
            var wait=Stopwatch.StartNew();
            AutomationElement root=null;
            while(wait.ElapsedMilliseconds<10000){
                Wait(150);display.Check();
                if(target==null)target=SingleCalculator();
                if(target==null)continue;
                if(launched)Ensure(target.StartTime.ToUniversalTime()>=start);
                Access.VerifyCalculator(target);
                root=Access.CalculatorWindow(target.Id,IntPtr.Zero);
                if(root!=null&&Find(root,"CalculatorResults",target.Id)!=null&&Find(root,"num1Button",target.Id)!=null)break;
                root=null;
            }
            if(root==null)return 9;
            Wait(900);
            int id=target.Id;
            var window=new IntPtr(root.Current.NativeWindowHandle);
            var original=Access.Foreground();
            Ensure(original!=IntPtr.Zero&&!target.HasExited);
            root=Access.CalculatorWindow(id,window);
            display.CheckCalculator(root,null);
            var initial=root.Current.BoundingRectangle;
            var expression=Find(root,"CalculatorExpression",id);
            if(Number(root,id)!="0"||expression==null||!EmptyExpression(expression.Current.Name))return 9;
            string prior="0",digits="";bool startedOperand=false;
            using(var cursor=new Beacon("Calculator",0)){
                var first=Find(root,"num1Button",id);
                var origin=ButtonPoint(first,id);
                display.CheckCalculator(root,origin);
                if(!Access.ExposedButton(window,id,first,origin))return 10;
                Event(0,"open",origin,"0");
                foreach(char c in expr+"="){
                    string key=Key(c);
                    var button=Find(root,key,id);
                    var point=ButtonPoint(button,id);
                    display.CheckCalculator(root,point);
                    if(Access.Foreground()!=original||!Access.ExposedButton(window,id,button,point))return 10;
                    cursor.MoveTo(point);
                    if(!Access.ExposedButton(window,id,button,point))return 10;
                    var invoke=Access.CalculatorInvoke(button,point);
                    target.Refresh();
                    using(var current=SingleCalculator()){
                        Ensure(current!=null&&!target.HasExited&&current.Id==id&&current.StartTime==target.StartTime);
                    }
                    var now=Access.CalculatorWindow(id,window);
                    Ensure(Automation.Compare(now,root)&&now.Current.BoundingRectangle==initial&&Number(now,id)==prior);
                    Ensure(Automation.Compare(button,Find(now,key,id))&&ButtonPoint(button,id)==point);
                    if(!startedOperand&&!EmptyExpression(Find(now,"CalculatorExpression",id).Current.Name))return 9;
                    display.CheckCalculator(now,point);
                    if(!Access.ExposedButton(window,id,button,point)||Access.Foreground()!=original)return 10;
                    if(GetAsyncKeyState(27)<0)return 5;
                    invoke();
                    startedOperand=true;
                    if(Char.IsDigit(c))digits+=c;
                    string expected=Char.IsDigit(c)?digits:c=='='?total.ToString(CultureInfo.InvariantCulture):prior;
                    if(!Char.IsDigit(c))digits="";
                    var clock=Stopwatch.StartNew();
                    do{
                        Wait(40);
                        if(Access.Foreground()!=original)return 10;
                    }while(Number(root,id)!=expected&&clock.ElapsedMilliseconds<1500);
                    Ensure(Number(root,id)==expected);
                    display.CheckCalculator(root,point);
                    if(c==op){
                        var active=Find(root,"CalculatorExpression",id);
                        Ensure(active!=null&&!String.IsNullOrWhiteSpace(active.Current.Name)&&!EmptyExpression(active.Current.Name));
                    }
                    if(!Access.ExposedButton(window,id,button,point)||Access.Foreground()!=original)return 10;
                    prior=expected;
                    Event(0,key,point,prior);
                    cursor.Checked(0);Frame();
                }
                Ensure(Number(root,id)==total.ToString(CultureInfo.InvariantCulture));
                Wait(520);
            }
            return 0;
        }finally{if(target!=null)target.Dispose();}
    }
    [STAThread] static int Main(string[] args){
        try{
            bool explicitDisplay=args.Length==2&&args[1]=="--display";
            if(args.Length!=1&&!explicitDisplay)return 2;
            using(var identity=WindowsIdentity.GetCurrent()){
                if(new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator)||
                   !Environment.UserInteractive||!Console.IsInputRedirected||!Console.IsOutputRedirected)return 2;
            }
            var context=new IntPtr(-4);
            if(!SetProcessDpiAwarenessContext(context)&&!AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(),context))return 11;
            if(args[0]=="displays")return explicitDisplay?2:DisplayTarget.Inventory();
            if(args[0]=="office-status")return explicitDisplay?2:Office.Status();
            if(args[0]=="powerpoint")return explicitDisplay?2:Office.PowerPoint();
            if(args[0]=="notepad-status")return explicitDisplay?2:Notepad.Status();
            if(args[0].StartsWith("access-",StringComparison.Ordinal))
                return explicitDisplay?Access.Run(args[0]):2;
            if(args[0]=="office"||args[0]=="office-live"){
                if(!explicitDisplay)return 2;
                Application.EnableVisualStyles();Application.SetCompatibleTextRenderingDefault(false);
                return Office.Run(args[0]=="office-live");
            }
            bool studio=args[0]=="studio"&&explicitDisplay;
            bool notepad=args[0]=="notepad"&&explicitDisplay;
            if(args[0]!="notes"&&args[0]!="project"&&args[0]!="calculator"&&args[0]!="work"&&!studio&&!notepad)return 2;
            Application.EnableVisualStyles();Application.SetCompatibleTextRenderingDefault(false);
            var watchdog=new Thread(delegate(){
                while(true){
                    if(GetAsyncKeyState(27)<0)Environment.Exit(5);
                    Thread.Sleep(12);
                }
            });
            watchdog.IsBackground=true;watchdog.Start();
            if(notepad)return Notepad.Run();
            if(studio)return Studio.Run();
            if(args[0]=="work")return Work(explicitDisplay);
            return args[0]=="calculator"?Calculate(explicitDisplay):Notes(args[0]=="project",explicitDisplay);
        }catch(DisplayUnavailable){return 11;}
        catch(Exception e){Console.Error.WriteLine(e.GetType().Name+" "+e.StackTrace);return 6;}
    }
}
