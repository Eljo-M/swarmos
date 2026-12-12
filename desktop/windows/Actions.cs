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

sealed class Beacon : Form {
    readonly Color ink;
    readonly string label;
    Point last;
    bool applied;
    readonly int lane;
    readonly Stopwatch arrival=new Stopwatch();
    int leg;
    public Color Accent { get { return ink; } }
    public Beacon(string name,int index) {
        ink=new[]{Color.FromArgb(121,235,193),Color.FromArgb(186,166,255),Color.FromArgb(132,195,255),Color.FromArgb(255,193,136)}[index];
        label=name;lane=index;
        ShowInTaskbar=false;FormBorderStyle=FormBorderStyle.None;
        BackColor=TransparencyKey=Color.Fuchsia;
        StartPosition=FormStartPosition.Manual; TopMost=true; DoubleBuffered=true;
        Font=new Font("Segoe UI",9,FontStyle.Bold);
        Size=new Size(230,128);
    }
    protected override CreateParams CreateParams {
        get{var p=base.CreateParams;p.ExStyle|=0x080800a0;return p;}
    }
    protected override bool ShowWithoutActivation{get{return true;}}
    public void MoveTo(Point tip,bool click) {
        applied=click;
        if(click)arrival.Restart();
        if(Visible && !click && SystemInformation.IsMenuAnimationEnabled){
            Refresh();
            // Interpolate only between measured contacts. Distance sets travel time.
            var from=last;
            double dx=tip.X-from.X,dy=tip.Y-from.Y,d=Math.Sqrt(dx*dx+dy*dy);
            double ms=Math.Min(340,44+Math.Sqrt(d)*(7+((lane*3+leg)%6)));
            double arc=Math.Min(96,d*.24)*(((leg++ + lane)%2==0)?1:-1);
            var t=Stopwatch.StartNew();
            while(d>1&&t.Elapsed.TotalMilliseconds<ms){
                double u=t.Elapsed.TotalMilliseconds/ms, s=u*6.9;
                double f=(1-(1+s)*Math.Exp(-s))/(1-7.9*Math.Exp(-6.9));
                double bend=4*arc*f*(1-f);
                Location=new Point(from.X+(int)(dx*f-bend*dy/d)-32,from.Y+(int)(dy*f+bend*dx/d)-32);
                Host.Wait(10);
            }
        }
        last=tip;
        Location=new Point(tip.X-32,tip.Y-32);
        if(!Visible)Show();
        Refresh();
    }
    public void Confirm(Point at){
        MoveTo(at,true);
        if(!SystemInformation.IsMenuAnimationEnabled)return;
        while(arrival.ElapsedMilliseconds<240){Invalidate();Host.Wait(14);}
        Refresh();
    }
    protected override void OnPaint(PaintEventArgs e){
        var g=e.Graphics;
        g.TranslateTransform(12,12);
        Point[] arrow={new Point(20,20),new Point(27,46),new Point(33,35),new Point(47,32)};
        using(var fill=new SolidBrush(ink))
        using(var stroke=new Pen(Color.FromArgb(22,27,36),3))
        using(var ring=new Pen(ink,3)){
            if(applied && arrival.ElapsedMilliseconds<240 && SystemInformation.IsMenuAnimationEnabled){
                int radius=5+(int)(arrival.ElapsedMilliseconds/10);
                g.DrawEllipse(ring,20-radius,20-radius,2*radius,2*radius);
            }
            g.DrawPolygon(stroke,arrow);g.FillPolygon(fill,arrow);
            var text=label+(applied?"  ✓":"");
            var box=new Rectangle(37,43,Math.Min(175,TextRenderer.MeasureText(text,Font).Width+16),30);
            using(var badge=new System.Drawing.Drawing2D.GraphicsPath()){
                badge.AddArc(box.Left,box.Top,14,14,180,90);badge.AddArc(box.Right-14,box.Top,14,14,270,90);
                badge.AddArc(box.Right-14,box.Bottom-14,14,14,0,90);badge.AddArc(box.Left,box.Bottom-14,14,14,90,90);
                badge.CloseFigure();g.FillPath(fill,badge);g.DrawPath(stroke,badge);
            }
            TextRenderer.DrawText(g,text,Font,box,Color.FromArgb(16,20,26),TextFormatFlags.HorizontalCenter|TextFormatFlags.VerticalCenter);
        }
    }
}
sealed class Note : Form {
    protected override bool ShowWithoutActivation{get{return true;}}
    protected override CreateParams CreateParams { get{var p=base.CreateParams;p.ExStyle|=0x08000000;return p;} }
}
static class Host {
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr ctx);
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
    static void Write(int i,string role,string body,Rectangle area) {
        var saved=false;
        string path="Agent-"+(i+1)+".txt";
        using(var form=new Note())
        using(var cursor=new Beacon(role,i)){
            form.StartPosition=FormStartPosition.Manual;form.Bounds=area;
            form.Text="SwarmOS   /   "+role;form.TopMost=true;
            form.FormBorderStyle=FormBorderStyle.FixedToolWindow;
            form.BackColor=Color.FromArgb(25,28,36);
            form.Padding=new Padding(16);
            var text=new RichTextBox{ReadOnly=true,DetectUrls=false,BorderStyle=BorderStyle.None,
                BackColor=form.BackColor,ForeColor=Color.White,Font=new Font("Segoe UI",12),Dock=DockStyle.Fill};
            var bottom=new Panel{Height=50,Dock=DockStyle.Bottom};
            var save=new Button{Text="Save note",Width=148,Dock=DockStyle.Left,BackColor=cursor.Accent,FlatStyle=FlatStyle.Flat,Font=new Font("Segoe UI",10,FontStyle.Bold)};
            var info=new Label{Text="Esc to stop",Dock=DockStyle.Right,TextAlign=ContentAlignment.MiddleRight,ForeColor=Color.White,Width=148};
            bottom.Controls.Add(save);bottom.Controls.Add(info);
            var heading=new Label{Text=role+"    /    Agent-"+(i+1)+".txt",Font=new Font("Segoe UI",10,FontStyle.Bold),Dock=DockStyle.Top,Height=44,ForeColor=cursor.Accent};
            form.Controls.Add(text);form.Controls.Add(heading);form.Controls.Add(bottom);
            var ready=false;
            save.Click+=delegate {
                if(!ready||saved||text.Text!=body)return;
                using(var f=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
                    var bytes=Encoding.UTF8.GetBytes(text.Text);f.Write(bytes,0,bytes.Length);}
                Ensure(File.ReadAllText(path)==body);
                saved=true;save.Text="Saved";save.Enabled=false;
            };
            form.Show();
            // Independent content-bound bursts, staggered by the worker's assignment.
            var pace=new Random(Convert.ToInt32(Hash(role+"."+i+"."+body).Substring(0,7),16));
            Wait(72+pace.Next(48,226));
            var start=text.PointToScreen(new Point(10,12));
            Ensure(form.Visible && area.Contains(start));
            cursor.MoveTo(start,false);
            Event(i,"open",start,"");
            Wait(91+pace.Next(65,260));
            int offset=0;
            while(offset<body.Length){
                Ensure(form.Visible&&area.Contains(Mid(text))&&text.Text==body.Substring(0,offset));
                int chunk=Math.Max(6,(body.Length+23)/24);
                int n=Math.Min(body.Length,offset+chunk+pace.Next(0,11));
                for(int k=n-1;k>offset+chunk && n<body.Length;k--){
                    if(Char.IsWhiteSpace(body[k])){n=k+1;break;}
                }
                if(n<body.Length&&Char.IsHighSurrogate(body[n-1]))n++;
                text.AppendText(body.Substring(offset,n-offset));
                text.SelectionStart=text.TextLength;text.ScrollToCaret();offset=n;
                Ensure(text.Text==body.Substring(0,n));
                var caret=text.GetPositionFromCharIndex(text.TextLength);
                var contact=text.PointToScreen(new Point(Math.Max(0,Math.Min(text.Width-1,caret.X)),Math.Max(0,Math.Min(text.Height-1,caret.Y+text.Font.Height/2))));
                Ensure(area.Contains(contact));
                cursor.MoveTo(contact,false);
                Event(i,"insert",contact,text.Text);
                Wait(pace.Next(18,89)+(Char.IsPunctuation(body[n-1])?92:0));
            }
            var point=Mid(save);Ensure(area.Contains(point));cursor.MoveTo(point,false);Wait(pace.Next(75,197));
            Ensure(Mid(save)==point && form.Visible && !saved);
            ready=true;save.PerformClick();Ensure(saved);
            Event(i,"save",point,body);cursor.Confirm(point);Wait(700);
        }
    }
    static int Notes(){
        int count=int.Parse(Console.ReadLine(),CultureInfo.InvariantCulture);Ensure(count>=1&&count<=4);
        var screen=Screen.PrimaryScreen.WorkingArea;
        int cols=count>1?2:1,rows=count>2?2:1;
        int w=Math.Min(660,screen.Width/cols-16),h=Math.Min(485,screen.Height/rows-22);
        Ensure(w>=320 && h>=180);
        var threads=new List<Thread>();
        for(int index=0;index<count;index++){
            int i=index;
            string role=Console.ReadLine();
            Ensure(Regex.IsMatch(role,@"\A[A-Za-z]{1,24}\z"));
            string value=Encoding.UTF8.GetString(Convert.FromBase64String(Console.ReadLine()));
            Ensure(value.Length>=1&&value.Length<=16000&&!value.Contains('\0')&&!value.Contains('\r'));
            var box=new Rectangle(screen.Left+(screen.Width-cols*(w+10))/2+(i%cols)*(w+10),
               screen.Top+(screen.Height-rows*(h+10))/2+(i/cols)*(h+10),w,h);
            var worker=new Thread(delegate(){try{Write(i,role,value,box);}catch{Environment.Exit(7);}});
            worker.SetApartmentState(ApartmentState.STA);threads.Add(worker);
        }
        foreach(var t in threads)t.Start();
        foreach(var t in threads)t.Join();
        return 0;
    }

    static AutomationElement Find(AutomationElement root,string id){
        return root.FindFirst(TreeScope.Descendants,new PropertyCondition(AutomationElement.AutomationIdProperty,id));
    }
    static string Number(AutomationElement root){
        var item=Find(root,"CalculatorResults");
        Ensure(item!=null);
        string raw=item.Current.Name.Replace('\u2212','-');
        return Regex.Replace(raw,"[^0-9-]","");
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
    static Process[] Calculators(){
        return Process.GetProcessesByName("CalculatorApp").Concat(Process.GetProcessesByName("Calculator")).Where(p=>p.SessionId==Process.GetCurrentProcess().SessionId).ToArray();
    }
    static AutomationElement CalculatorWindow(int pid){
        var frames=AutomationElement.RootElement.FindAll(TreeScope.Children,new OrCondition(
            new PropertyCondition(AutomationElement.ClassNameProperty,"ApplicationFrameWindow"),
            new PropertyCondition(AutomationElement.ProcessIdProperty,pid)));
        foreach(AutomationElement frame in frames){
            if(frame.Current.IsOffscreen)continue;
            if(frame.Current.ProcessId!=pid && frame.Current.Name!="Calculator")continue;
            var digit=Find(frame,"num1Button");
            if(digit!=null && digit.Current.ProcessId==pid)return frame;
        }
        return null;
    }
    static int Calculate(){
        string expr=Console.ReadLine();
        var parts=Regex.Match(expr,@"\A(0|[1-9][0-9]{0,5})([-+*])(0|[1-9][0-9]{0,5})\z");
        Ensure(parts.Success);
        long a=long.Parse(parts.Groups[1].Value),b=long.Parse(parts.Groups[3].Value);
        char op=parts.Groups[2].Value[0];
        long total=op=='+'?a+b:op=='-'?a-b:a*b;
        bool open=Calculators().Any(p=>CalculatorWindow(p.Id)!=null);

        if(!open) Process.Start(new ProcessStartInfo(Path.Combine(Environment.SystemDirectory,"calc.exe")){UseShellExecute=false});
        var wait=Stopwatch.StartNew();
        Process target=null;
        AutomationElement root=null;
        while(wait.ElapsedMilliseconds<10000){
            Wait(150);
            var list=Calculators();

            if(list.Length==0)continue;
            Ensure(list.Length==1);
            target=list[0];

            string prefix=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),"WindowsApps","Microsoft.WindowsCalculator_");
            string image=target.MainModule.FileName;
            Ensure(image.StartsWith(prefix,StringComparison.OrdinalIgnoreCase)
                && image.EndsWith(@"__8wekyb3d8bbwe\CalculatorApp.exe",StringComparison.OrdinalIgnoreCase));
            root=CalculatorWindow(target.Id);
            if(root!=null && Find(root,"CalculatorResults")!=null&&Find(root,"num1Button")!=null)break;
            root=null;
        }
        if(root==null)return 9;
        Wait(900);
        target.Refresh();

        root=CalculatorWindow(target.Id);
        int id=target.Id;
        if(root==null)return 9;var window=root.Current.NativeWindowHandle;
        var initial=root.Current.BoundingRectangle;
        if(Number(root)!="0" || Find(root,"CalculatorExpression")==null||Regex.IsMatch(Find(root,"CalculatorExpression").Current.Name,"[0-9]"))return 9;
        string prior="0",digits="";
        using(var cursor=new Beacon("Calculator",0)){
            Event(0,"open",ButtonPoint(Find(root,"num1Button"),id),"0");
            foreach(char c in expr+"="){
                string key=Key(c);
                var button=Find(root,key);
                var point=ButtonPoint(button,id);
                cursor.MoveTo(point,false);Wait(190);
                target.Refresh();
                Ensure(!target.HasExited&&root.Current.NativeWindowHandle==window && root.Current.BoundingRectangle==initial && Number(root)==prior);
                Ensure(ButtonPoint(button,id)==point&&button.Current.AutomationId==key);
                var invoke=(InvokePattern)button.GetCurrentPattern(InvokePattern.Pattern);
                invoke.Invoke();
                if(Char.IsDigit(c))digits+=c;
                string expected=Char.IsDigit(c)?digits:c=='='?total.ToString(CultureInfo.InvariantCulture):prior;
                if(!Char.IsDigit(c))digits="";
                var clock=Stopwatch.StartNew();
                do{Wait(40);}while(Number(root)!=expected&&clock.ElapsedMilliseconds<1500);
                Ensure(Number(root)==expected);
                if(c==op){
                    var expression=Find(root,"CalculatorExpression");
                    Ensure(expression!=null&&!String.IsNullOrWhiteSpace(expression.Current.Name));
                }
                prior=expected;
                Event(0,key,point,prior);
                cursor.Confirm(point);
            }
            Ensure(Number(root)==total.ToString(CultureInfo.InvariantCulture));
            Wait(520);
        }
        return 0;
    }
    [STAThread] static int Main(string[] args){
        try{
            using(var identity=WindowsIdentity.GetCurrent()){
                if(new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator)||
                   !Environment.UserInteractive||!Console.IsInputRedirected||!Console.IsOutputRedirected||args.Length!=1)return 2;
            }
            SetProcessDpiAwarenessContext(new IntPtr(-4));
            Application.EnableVisualStyles();Application.SetCompatibleTextRenderingDefault(false);
            var watchdog=new Thread(delegate(){
                while(true){
                    if(GetAsyncKeyState(27)<0)Environment.Exit(5);
                    Thread.Sleep(12);
                }
            });
            watchdog.IsBackground=true;watchdog.Start();
            return args[0]=="notes"?Notes():args[0]=="calculator"?Calculate():2;
        }catch(Exception e){Console.Error.WriteLine(e.GetType().Name+" "+e.StackTrace);return 6;}
    }
}
