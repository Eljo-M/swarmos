// SPDX-License-Identifier: MIT
// Fixed, approved in-memory review. No file paths, execution, mail or printer APIs.
using System;
using System.IO;
using System.IO.Compression;
using System.Xml;
using System.Text;
using System.Drawing;
using System.Drawing.Imaging;
using System.Diagnostics;
using System.Globalization;
using System.Windows.Forms;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

static class Studio {
    static readonly UTF8Encoding Utf8=new UTF8Encoding(false,true);
    static readonly CultureInfo Inv=CultureInfo.InvariantCulture;
    static void Check(bool ok){if(!ok)throw new InvalidDataException();}
    static byte[] Decode(string line,int max){
        Check(line!=null&&line.Length>0&&line.Length<=4*((max+2)/3));
        byte[] bytes=Convert.FromBase64String(line);
        Check(bytes.Length<=max&&Convert.ToBase64String(bytes)==line);
        return bytes;
    }
    static string TextInput(string line,int limit){
        var s=Utf8.GetString(Decode(line,limit*4));
        Check(Plain(s,limit));return s;
    }
    static bool Plain(string s,int limit){
        if(String.IsNullOrWhiteSpace(s)||s.Length>limit)return false;
        foreach(char c in s)if(Char.IsControl(c)&&c!='\t'&&c!='\n')return false;
        return true;
    }
    static string Digest(byte[] bytes){
        using(var h=SHA256.Create())return BitConverter.ToString(h.ComputeHash(bytes)).Replace("-","").ToLowerInvariant();
    }
    static void Event(int lane,string action,Point point,byte[] data){
        Console.WriteLine("{0}|{1}|{2}|{3}|{4}",lane,action,point.X,point.Y,Digest(data));
        Console.Out.Flush();
    }
    // Accept only the self-contained, uncompressed one-object package emitted by
    // fabrication.rs. Bound the archive and XML before constructing the geometry.
    internal sealed class Mesh {
        const string Core="http://schemas.microsoft.com/3dmanufacturing/core/2015/02";
        const int Vertices=274,Faces=544;
        readonly double[,] vertices=new double[Vertices,3];
        readonly int[,] triangles=new int[Faces,3];
        readonly double[] size=new double[3];
        public string Dimensions {get{return String.Format(Inv,"{0:0.#} × {1:0.#} × {2:0.#} mm",size[0],size[1],size[2]);}}
        public Mesh(byte[] bytes){
            Check(bytes.Length>0&&bytes.Length<=96000);
            var doc=new XmlDocument{XmlResolver=null};
            using(var zip=new ZipArchive(new MemoryStream(bytes,false),ZipArchiveMode.Read)){
                Check(zip.Entries.Count==3);
                foreach(var name in new[]{"[Content_Types].xml","_rels/.rels","3D/3dmodel.model"}){
                    var entry=zip.GetEntry(name);
                    Check(entry!=null&&entry.Length>0&&entry.Length==entry.CompressedLength&&entry.Length<=bytes.Length);
                }
                var options=new XmlReaderSettings{DtdProcessing=DtdProcessing.Prohibit,XmlResolver=null,MaxCharactersInDocument=96000};
                using(var part=zip.GetEntry("3D/3dmodel.model").Open())
                using(var reader=XmlReader.Create(part,options))doc.Load(reader);
            }
            var root=doc.DocumentElement;
            Check(root.NamespaceURI==Core&&root.LocalName=="model"&&root.GetAttribute("unit")=="millimeter");
            var ns=new XmlNamespaceManager(doc.NameTable);ns.AddNamespace("m",Core);
            var item=root.SelectNodes("m:build/*",ns);
            var objects=root.SelectNodes("m:resources/*",ns);
            Check(item.Count==1&&objects.Count==1&&item[0].LocalName=="item"&&objects[0].LocalName=="object");
            Check(((XmlElement)item[0]).GetAttribute("objectid")=="1"&&item[0].Attributes.Count==1&&
                ((XmlElement)objects[0]).GetAttribute("id")=="1"&&((XmlElement)objects[0]).GetAttribute("type")=="model");
            var v=objects[0].SelectNodes("m:mesh/m:vertices/m:vertex",ns);
            var f=objects[0].SelectNodes("m:mesh/m:triangles/m:triangle",ns);
            Check(v.Count==Vertices&&f.Count==Faces);
            for(int i=0;i<Vertices;i++)for(int j=0;j<3;j++){
                double n=Double.Parse(((XmlElement)v[i]).GetAttribute("xyz"[j].ToString()),NumberStyles.AllowDecimalPoint,Inv);
                Check(n>=0&&n<=(j==2?180:300));
                vertices[i,j]=n;size[j]=Math.Max(n,size[j]);
            }
            Check(size[0]>=20&&size[1]>=20&&size[2]>=4);
            for(int i=0;i<Faces;i++)for(int j=0;j<3;j++){
                int n=Int32.Parse(((XmlElement)f[i]).GetAttribute("v"+(j+1)),NumberStyles.None,Inv);
                Check(n>=0&&n<Vertices);triangles[i,j]=n;
            }
        }
        // Orthographic projection with per-pixel depth testing. The returned
        // contact is an actual visible fragment, never a guessed bounding-box center.
        public int[] Render(int width,int height,int degrees,out Point contact){
            Check(width>16&&height>16&&width<=4096&&height<=2160);
            int[] pixels=new int[width*height];
            var depth=new float[pixels.Length];
            for(int i=0;i<pixels.Length;i++){depth[i]=Single.NegativeInfinity;pixels[i]=unchecked((int)0xff14181e);}
            double yaw=degrees*Math.PI/180.0,cos=Math.Cos(yaw),sin=Math.Sin(yaw);
            const double tilt=0.58;
            double rise=Math.Sin(tilt),run=Math.Cos(tilt);
            double scale=.89*Math.Min(width/(size[0]*Math.Abs(cos)+size[1]*Math.Abs(sin)),
                height/((size[0]*Math.Abs(sin)+size[1]*Math.Abs(cos))*rise+size[2]*run));
            var x=new double[Vertices];var y=new double[Vertices];var z=new double[Vertices];
            for(int i=0;i<Vertices;i++){
                double a=vertices[i,0]-size[0]/2,b=vertices[i,1]-size[1]/2,c=vertices[i,2]-size[2]/2;
                double forward=a*sin+b*cos;
                x[i]=width*.5+scale*(a*cos-b*sin);
                y[i]=height*.5-scale*(forward*rise+c*run);
                z[i]=scale*(-forward*run+c*rise);
            }
            int nearest=Int32.MaxValue;
            contact=Point.Empty;
            for(int i=0;i<Faces;i++){
                int a=triangles[i,0],b=triangles[i,1],c=triangles[i,2];
                double ux=x[b]-x[a],uy=y[b]-y[a],uz=z[b]-z[a];
                double vx=x[c]-x[a],vy=y[c]-y[a],vz=z[c]-z[a];
                double det=ux*vy-uy*vx;
                if(det>=-1e-8)continue; // the screen Y axis runs downward
                double nx=uy*vz-uz*vy,ny=uz*vx-ux*vz;
                double light=Math.Max(0,(.46*nx+.66*ny-.59*det)/Math.Sqrt(nx*nx+ny*ny+det*det));
                double shade=.38+.61*light;
                if(vertices[a,2]==vertices[b,2]&&vertices[a,2]==vertices[c,2]&&vertices[a,2]<size[2])shade*=.82;
                int rgb=Color.FromArgb((int)(124*shade),(int)(235*shade),(int)(202*shade)).ToArgb();
                int left=(int)Math.Max(0,Math.Min(x[a],Math.Min(x[b],x[c])));
                int top=(int)Math.Max(0,Math.Min(y[a],Math.Min(y[b],y[c])));
                int right=(int)Math.Min(width-1,Math.Max(x[a],Math.Max(x[b],x[c])));
                int bottom=(int)Math.Min(height-1,Math.Max(y[a],Math.Max(y[b],y[c])));
                for(int py=top;py<=bottom;py++)for(int px=left;px<=right;px++){
                    double dx=px+.5-x[a],dy=py+.5-y[a];
                    double u=(dx*vy-dy*vx)/det,v=(ux*dy-uy*dx)/det;
                    if(u<0||v<0||u+v>1)continue;
                    int pos=py*width+px;
                    float d=(float)(z[a]+u*uz+v*vz);
                    if(d<=depth[pos])continue;
                    depth[pos]=d;pixels[pos]=rgb;
                    int sx=px-width/2,sy=py-height/2,distance=sx*sx+sy*sy;
                    if(distance<nearest){nearest=distance;contact=new Point(px,py);}
                }
            }
            Check(nearest!=Int32.MaxValue);return pixels;
        }
    }
    sealed class Viewport : Control {
        Bitmap frame;
        public Point Contact {get;private set;}
        public int Angle {get;private set;}
        public string PixelHash {get;private set;}
        public Viewport(){DoubleBuffered=true;BackColor=Color.FromArgb(20,24,30);}
        public void Project(Mesh mesh,int angle){
            Point hit;
            int[] pixels=mesh.Render(Width,Height,angle,out hit);
            var copy=new byte[pixels.Length*4];
            Buffer.BlockCopy(pixels,0,copy,0,copy.Length);
            if(frame!=null)frame.Dispose();
            frame=new Bitmap(Width,Height,PixelFormat.Format32bppArgb);
            var data=frame.LockBits(ClientRectangle,ImageLockMode.WriteOnly,PixelFormat.Format32bppArgb);
            try{Check(data.Stride==Width*4);Marshal.Copy(pixels,0,data.Scan0,pixels.Length);}
            finally{frame.UnlockBits(data);}
            PixelHash=Digest(copy);Angle=angle;Contact=hit;
            Refresh();
        }
        protected override void OnPaint(PaintEventArgs e){
            if(frame!=null)e.Graphics.DrawImageUnscaled(frame,0,0);
        }
        protected override void Dispose(bool disposing){if(disposing&&frame!=null)frame.Dispose();base.Dispose(disposing);}
    }

    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point point);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr window,IntPtr after,int x,int y,int w,int h,uint flags);
    sealed class Workspace : Form {
        readonly DisplayTarget target;
        readonly byte[] archive;
        readonly Mesh mesh;
        readonly string original,source;
        readonly Metrics metrics;
        readonly Viewport preview=new Viewport();
        readonly RichTextBox draft=new RichTextBox(),code=new RichTextBox();
        readonly Beacon[] cursors=new Beacon[3];
        readonly Panel[] panes=new Panel[3];
        readonly Label[] states=new Label[3];
        readonly Button turn,edit,keep,close,review;
        readonly Label notice;
        readonly Stopwatch reviewTime=new Stopwatch();
        readonly Rectangle fixedBounds;
        bool complete,touched,done,editing,autoTurn;
        string approved;

        protected override bool ShowWithoutActivation{get{return true;}}
        protected override CreateParams CreateParams {
            get{
                var cp=base.CreateParams;
                if(!editing)cp.ExStyle|=0x08000000;
                return cp;
            }
        }
        public Workspace(DisplayTarget display,byte[] bytes,string message,string js){
            target=display;archive=bytes;mesh=new Mesh(archive);original=message;source=js;
            Text="SwarmOS    /    Studio";
            AutoScaleMode=AutoScaleMode.None;
            StartPosition=FormStartPosition.Manual;FormBorderStyle=FormBorderStyle.FixedSingle;
            ControlBox=false;MaximizeBox=false;MinimizeBox=false;TopMost=true;
            BackColor=Color.FromArgb(15,18,23);
            var area=target.Work;
            var size=MonitorLayout.LaneSize(area,3,target.Dpi);
            ClientSize=new Size(2*size.Width+16,2*size.Height+80);
            Bounds=MonitorLayout.Center(area,Size);
            size=target.Measure(Handle,3);
            int w=Math.Min(size.Width,560*target.WindowDpi/96);
            int h=Math.Min(size.Height,326*target.WindowDpi/96);
            if(w<354||h<205)throw new DisplayUnavailable();
            metrics=new Metrics(new Size(w,h),target.WindowDpi);
            int lower=Math.Min(h,metrics.Px(215));
            int bar=Math.Min(80,metrics.Px(56)),gap=metrics.Px(10);
            ClientSize=new Size(2*w+gap,bar+h+lower+gap);
            Bounds=MonitorLayout.Center(area,Size);
            fixedBounds=Bounds;target.CheckNotes(this);
            var caption=new Label{Text="SwarmOS   /   Studio",Font=metrics.Type(15,true),ForeColor=Color.White,
                TextAlign=ContentAlignment.MiddleLeft,Bounds=new Rectangle(gap*2,0,metrics.Px(162),bar)};
            close=TopButton("Stop   Esc",ClientSize.Width-gap,bar,112);
            review=TopButton("Review",close.Left-gap,bar,80);
            review.Enabled=false;
            notice=new Label{Text="Preparing local review",Font=metrics.Type(12),ForeColor=Color.FromArgb(192,202,216),
                Bounds=new Rectangle(caption.Right,0,review.Left-caption.Right-gap,bar),
                AutoEllipsis=true,TextAlign=ContentAlignment.MiddleRight};
            Controls.Add(caption);Controls.Add(notice);
            string[] names={"Designer","Writer","Developer"};
            string[] files={"3MF   ·   Geometry","Draft   ·   Unsent","app.js   ·   New file"};
            for(int i=0;i<3;i++){
                var panel=new Panel{Bounds=new Rectangle(gap+(i==1?w:0),bar+(i==2?h:0),
                    (i==2?2*w:w)-gap,i==2?lower-gap:h-gap)};
                panes[i]=panel;metrics.Prepare(panel);Controls.Add(panel);
                var cursor=new Beacon(names[i],i,panel,metrics);cursors[i]=cursor;
                var header=new LaneTitle(metrics,names[i],files[i],cursor.Accent);
                states[i]=metrics.State();
                Control body=i==0?(Control)preview:(i==1?draft:code);
                body.Dock=DockStyle.Fill;body.AccessibleName=files[i];
                panel.Controls.Add(body);panel.Controls.Add(header);
            }
            turn=metrics.Save("Rotate 35°",cursors[0].Accent);
            panes[0].Controls.Add(metrics.Footer(states[0],turn));
            edit=metrics.Save("Edit draft",cursors[1].Accent);edit.Enabled=false;
            keep=metrics.Save("Keep edits",cursors[1].Accent);keep.Enabled=false;keep.Visible=false;
            var draftFooter=metrics.Footer(states[1],edit);
            draftFooter.Controls.Add(keep);
            panes[1].Controls.Add(draftFooter);
            states[2].Dock=DockStyle.Bottom;states[2].Height=metrics.Px(28);
            panes[2].Controls.Add(states[2]);
            foreach(var text in new[]{draft,code}){
                text.ReadOnly=true;text.DetectUrls=false;text.BorderStyle=BorderStyle.None;
                text.ForeColor=Color.FromArgb(229,234,242);text.BackColor=panes[1].BackColor;
                text.EnableAutoDragDrop=false;text.AllowDrop=false;text.TabStop=false;
            }
            draft.Font=metrics.Type(14);draft.MaxLength=16000;
            code.Font=new Font("Consolas",metrics.Px(14),FontStyle.Regular,GraphicsUnit.Pixel);
            code.WordWrap=false;code.ScrollBars=RichTextBoxScrollBars.Both;
            states[0].Text="Inspecting geometry";
            states[1].Text="Unsent";
            states[2].Text="Source only   ·   No execution";
            turn.Click+=delegate{
                if(!autoTurn&&!complete)return;
                CheckWorkspace();
                preview.Project(mesh,(preview.Angle+35)%360);
                states[0].Text=mesh.Dimensions+"   ·   "+preview.Angle+"°";
            };
            edit.Click+=delegate{
                if(!complete||editing)return;
                CheckWorkspace();
                // A deliberate operator action allows normal click-to-focus.
                // No activation, focus API or physical input is ever injected.
                editing=true;UpdateStyles();
                draft.ReadOnly=false;draft.TabStop=true;
                edit.Visible=false;keep.Visible=true;
                states[1].Text="Click text to edit   ·   Unsent";
            };
            draft.TextChanged+=delegate{
                if(!editing)return;
                bool changed=draft.Text!=original;
                keep.Enabled=changed&&Plain(draft.Text,16000);
                close.Text=changed?"Discard edits":"Close";
                states[1].Text=changed?(keep.Enabled?"Edited   ·   Unsent":"Check draft length"):"Unsent";
            };
            keep.Click+=delegate{
                if(!complete||!editing||!keep.Enabled||reviewTime.ElapsedMilliseconds>=180000)return;
                CheckWorkspace();
                var text=draft.Text;
                if(!Plain(text,16000)||text==original||!Exposed(keep)||!Exposed(draft))return;
                approved=Convert.ToBase64String(Utf8.GetBytes(text));
                done=true;
            };
            review.Click+=delegate{touched=true;};
            close.Click+=delegate{done=true;};
            FormClosing+=delegate(object sender,FormClosingEventArgs args){
                if(args.CloseReason!=CloseReason.UserClosing)return;
                args.Cancel=true;
                if(editing&&draft.Text!=original){touched=true;return;}
                done=true;
            };
            Track(this);
        }
        Button TopButton(string name,int right,int bar,int width){
            var button=metrics.Save(name,Color.White);
            button.Dock=DockStyle.None;button.Width=metrics.Px(width);
            button.Height=Math.Min(bar-8,metrics.Px(32));button.Left=right-button.Width;
            button.Top=(bar-button.Height)/2;Controls.Add(button);
            return button;
        }
        void Track(Control c){
            c.MouseDown+=delegate{touched=true;};
            c.MouseWheel+=delegate{touched=true;};
            c.KeyDown+=delegate{touched=true;};
            foreach(Control child in c.Controls)Track(child);
        }
        void CheckWorkspace(){
            target.CheckNotes(this);
            if(Bounds!=fixedBounds)throw new DisplayUnavailable();
        }
        static Point Center(Control c){return c.PointToScreen(new Point(c.Width/2,c.Height/2));}
        static bool Exposed(Control c){
            return c.Visible&&c.Enabled&&WindowFromPoint(Center(c))==c.Handle;
        }
        Point Verify(Control c,Point p){
            CheckWorkspace();
            Check(c.FindForm()==this&&c.Visible&&c.Enabled&&target.Work.Contains(p)&&
                c.ClientRectangle.Contains(c.PointToClient(p))&&WindowFromPoint(p)==c.Handle);
            return p;
        }
        Point AtText(RichTextBox box,int offset){
            var point=box.GetPositionFromCharIndex(offset);
            if(!box.ClientRectangle.Contains(point)&&offset>0)point=box.GetPositionFromCharIndex(offset-1);
            if(point.Y+box.Font.Height/2<box.Height)point.Y+=box.Font.Height/2;
            return Verify(box,box.PointToScreen(point));
        }
        int meshPhase,codePhase,written,start,count;
        long nextMesh,nextDraft,nextCode;
        Point turnPoint,changePoint;
        void InspectModel(long now){
            var pointer=cursors[0];
            pointer.Tick(now);
            if(now<nextMesh||meshPhase==3)return;
            if(meshPhase==0){
                preview.Project(mesh,25);
                var point=Verify(preview,preview.PointToScreen(preview.Contact));
                pointer.Aim(point,now,0);
                states[0].Text=mesh.Dimensions+"   ·   25°";
                Event(0,"mesh",point,archive);
                meshPhase=1;
            }else if(meshPhase==1){
                turnPoint=Verify(turn,Center(turn));
                nextMesh=now+pointer.Aim(turnPoint,now,PointerMotion.Inspect);
                meshPhase=2;
            }else{
                Check(Verify(turn,Center(turn))==turnPoint&&preview.Angle==25);
                string before=preview.PixelHash;
                autoTurn=true;
                try{turn.PerformClick();}finally{autoTurn=false;}
                Check(preview.Angle==60&&before!=preview.PixelHash);
                Verify(preview,preview.PointToScreen(preview.Contact));
                Verify(turn,turnPoint);
                pointer.Checked(now);Event(0,"rotate",turnPoint,archive);
                meshPhase=3;
            }
        }
        void StageDraft(long now){
            var pointer=cursors[1];
            pointer.Tick(now);
            if(now<nextDraft||written==original.Length)return;
            Check(draft.ReadOnly&&draft.Text==original.Substring(0,written));
            int end=Math.Min(original.Length,written+Math.Max(8,(original.Length+9)/10));
            if(end<original.Length&&Char.IsHighSurrogate(original[end-1]))end++;
            draft.AppendText(original.Substring(written,end-written));
            draft.SelectionStart=draft.TextLength;draft.ScrollToCaret();draft.Refresh();
            Check(draft.Text==original.Substring(0,end));
            var point=AtText(draft,draft.TextLength);
            nextDraft=now+pointer.Aim(point,now,PointerMotion.Write);
            written=end;
            if(end==original.Length){
                states[1].Text="Staged   ·   Unsent";
                Event(1,"draft",point,Utf8.GetBytes(draft.Text));
            }else states[1].Text="Staging   ·   "+(100*written/original.Length)+"%";
        }
        void InspectSource(long now){
            var pointer=cursors[2];
            pointer.Tick(now);
            if(now<nextCode||codePhase==3)return;
            if(codePhase==0){
                Check(code.TextLength==0); // this is a new file, not a comparison with a user's project
                code.Text=source;
                while(start<source.Length&&Char.IsWhiteSpace(source[start]))start++;
                int end=source.IndexOf('\n',start);
                count=(end<0?source.Length:end)-start;
                Check(count>0&&code.Text==source);
                code.Select(start,0);code.ScrollToCaret();code.Refresh();
                var point=AtText(code,start);
                pointer.Aim(point,now,0);
                Event(2,"source",point,Utf8.GetBytes(code.Text));
                codePhase=1;
            }else if(codePhase==1){
                changePoint=AtText(code,start+Math.Min(15,count-1));
                nextCode=now+pointer.Aim(changePoint,now,PointerMotion.Review);
                codePhase=2;
            }else{
                Check(code.Text==source&&AtText(code,start+Math.Min(15,count-1))==changePoint);
                var shade=Color.FromArgb(35,66,67);
                code.Select(start,count);code.SelectionBackColor=shade;
                Check(code.SelectedText==source.Substring(start,count)&&code.SelectionBackColor.ToArgb()==shade.ToArgb());
                code.Select(start,0);code.Refresh();
                Check(code.Text==source&&AtText(code,start+Math.Min(15,count-1))==changePoint);
                states[2].ForeColor=cursors[2].Accent;
                states[2].Text="First added line highlighted   ·   Source only";
                pointer.Checked(now);Event(2,"highlight",changePoint,Utf8.GetBytes(code.Text));
                codePhase=3;
            }
        }
        public int Review(){
            Show();CheckWorkspace();
            Check(SetWindowPos(Handle,new IntPtr(-1),0,0,0,0,0x0053));
            Refresh();
            var elapsed=Stopwatch.StartNew();var covered=new Stopwatch();
            while(!done){
                Host.Frame();
                if(done||!Visible)return 5;
                CheckWorkspace();
                if(!Exposed(preview)||!Exposed(turn)||!Exposed(code)||!Exposed(draft)){
                    if(!covered.IsRunning){
                        covered.Restart();elapsed.Stop();
                        foreach(var cursor in cursors)cursor.Hide();
                        notice.Text="Paused   ·   Uncover Studio to resume";
                    }
                    if(covered.ElapsedMilliseconds>7000)return 10;
                    continue;
                }
                if(covered.IsRunning){covered.Reset();elapsed.Start();notice.Text="Preparing local review";}
                long now=elapsed.ElapsedMilliseconds;
                InspectModel(now);StageDraft(now);InspectSource(now);
                if(meshPhase==3&&codePhase==3&&written==original.Length&&
                   now>=Math.Max(nextDraft,Math.Max(nextMesh,nextCode)))break;
            }
            foreach(var cursor in cursors)cursor.ClearTarget();
            Check(draft.Text==original&&code.Text==source&&preview.Angle==60);
            complete=true;edit.Enabled=true;review.Enabled=true;close.Text="Close";
            reviewTime.Start();
            while(!done&&reviewTime.ElapsedMilliseconds<180000){
                long seconds=reviewTime.ElapsedMilliseconds/1000;
                if(!touched&&seconds>=8)break;
                review.Visible=!touched;
                notice.Text=!touched?"Closes in "+(8-seconds)+" s   ·   Review to stay":
                    (editing?"Unsaved edits discarded in ":"Review ends in ")+(180-seconds)+" s   ·   Esc stops";
                Host.Frame();
                if(!Visible)return 5;
                CheckWorkspace();
            }
            if(approved!=null){Console.WriteLine("draft64|"+approved);Console.Out.Flush();}
            return 0;
        }
        protected override void Dispose(bool disposing){
            if(disposing)foreach(var cursor in cursors)if(cursor!=null)cursor.Dispose();
            base.Dispose(disposing);
        }
    }
    public static int Run(){
        if(String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")))throw new DisplayUnavailable();
        var bytes=Decode(Console.ReadLine(),96000);
        var draft=TextInput(Console.ReadLine(),16000);
        var source=TextInput(Console.ReadLine(),32768);
        var display=DisplayTarget.Select(true);
        using(var workspace=new Workspace(display,bytes,draft,source))return workspace.Review();
    }
}
