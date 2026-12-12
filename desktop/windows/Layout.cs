// SPDX-License-Identifier: MIT
// A fixed arrangement for explicitly selected, freshly verified app windows.
// Never activates, raises, restores from minimized, or synthesizes user input.
using System;
using System.Drawing;
using System.Globalization;
using System.Linq;
using System.Runtime.InteropServices;
using System.Threading;

static partial class Host {
    static partial class Access {
        [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr h);
        [DllImport("user32.dll")] static extern bool IsHungAppWindow(IntPtr h);
        [DllImport("user32.dll")] static extern IntPtr BeginDeferWindowPos(int count);
        [DllImport("user32.dll")] static extern IntPtr DeferWindowPos(IntPtr batch,IntPtr window,
            IntPtr after,int x,int y,int width,int height,uint flags);
        [DllImport("user32.dll")] static extern bool EndDeferWindowPos(IntPtr batch);

        // Keep the native resize border inside the work area. All quantities
        // are physical pixels in the approved monitor's coordinate system.
        static Rectangle[] Tiles(Rectangle area,int dpi,int count){
            Check(count>=2&&count<=4&&dpi>=72&&dpi<=480,17);
            int gap=(8*dpi+95)/96;
            int columns=count==2&&area.Width<area.Height?1:2;
            int rows=count==2&&columns==2?1:2;
            int width=(area.Width-(columns+1)*gap)/columns;
            int height=(area.Height-(rows+1)*gap)/rows;
            Check(width>=320*dpi/96&&height>=200*dpi/96,17);
            var result=new Rectangle[count];
            for(int i=0;i<count;i++){
                int col=i%columns,row=i/columns;
                if(count==3&&i==2)col=1;
                int h=count==3&&i==0?height*2+gap:height;
                var r=new Rectangle(area.X+gap+col*(width+gap),area.Y+gap+row*(height+gap),width,h);
                Check(area.Contains(r),17);
                result[i]=r;
            }
            return result;
        }
        static bool InWorkArea(Rectangle r,Rectangle work){
            return r.Width>=100&&r.Height>=60&&r.Left>=work.Left&&r.Top>=work.Top&&
                   (long)r.Left+r.Width<=work.Right&&(long)r.Top+r.Height<=work.Bottom;
        }
        static bool StandardFrame(int style,int extra){
            const int required=0x00c00000|0x00040000|0x10000000; // caption, thick frame, visible
            const int excluded=0x40000000|0x20000000|0x08000000|0x01000000; // child, minimized, disabled, maximized
            const int unsafeExtra=0x8|0x20|0x80|0x80000|0x08000000; // topmost, transparent, tool, layered, noactivate
            return (style&required)==required&&(style&excluded)==0&&(extra&unsafeExtra)==0;
        }
        static void IdleThread(int thread){
            var gui=new GuiThread{size=Marshal.SizeOf(typeof(GuiThread))};
            Check(GetGUIThreadInfo(thread,ref gui)&&(gui.flags&0x1e)==0&&gui.capture==IntPtr.Zero&&
                gui.menu==IntPtr.Zero&&gui.move==IntPtr.Zero,17);
        }
        static void Quiet(IntPtr expected){
            Check(GetAsyncKeyState(27)>=0,5);
            Check(expected!=IntPtr.Zero&&GetForegroundWindow()==expected&&GetAsyncKeyState(1)>=0&&
                GetAsyncKeyState(2)>=0&&GetAsyncKeyState(4)>=0,17);
            IdleThread(0);
        }
        static void Eligible(Window w){
            int pid,thread=GetWindowThreadProcessId(w.H,out pid);
            Check(thread!=0&&pid==w.PidValue&&GetAncestor(w.H,2)==w.H&&!IsZoomed(w.H)&&
                StandardFrame(WindowStyle(w.H,-16),WindowStyle(w.H,-20))&&
                !IsHungAppWindow(w.H)&&InWorkArea(w.Area,DisplayTarget.Active.Work),17);
            IdleThread(thread);
        }
        static void SignedApp(Window w){
            CheckNotHosted(w);
            if(Same(w.Image,"notepad.exe")||Same(w.Image,"notepad++.exe"))Check(Editor(w));
            else Check(Family(w.Image)!=null?CaptureIdentity(w):Trusted(w.PathName));
        }
        static string Repositioned(Window w,Rectangle r){
            // Same encoding as Window.Describe. Never accept a new identity
            // merely because its visible title or executable name matches.
            return Pin("window.v1",w.PidValue,w.Ticks,w.H.ToInt64(),w.ClassName,w.PathName,w.FullTitle,
                       r.Left,r.Top,r.Width,r.Height,DisplayTarget.Active.Json());
        }
        static string RectangleText(Rectangle r){
            return String.Format(Inv,"{0},{1},{2},{3}",r.Left,r.Top,r.Width,r.Height);
        }
        static Rectangle Previous(string line){
            string[] cells=line.Split(',');
            Check(cells.Length==4&&line.Length<=48,6);
            int[] v=cells.Select(s=>int.Parse(s,NumberStyles.AllowLeadingSign,Inv)).ToArray();
            Rectangle r=new Rectangle(v[0],v[1],v[2],v[3]);
            Check(RectangleText(r)==line,6);
            return r;
        }
        static string Geometry(Window w,Rectangle r){
            return "{\"id\":"+Q(w.Id)+",\"before\":["+RectangleText(w.Area)+"],\"after\":["+
                RectangleText(r)+"],\"next\":"+Q(Repositioned(w,r))+"}";
        }
        static void ApplyTiles(Window[] targets,Rectangle[] destinations,IntPtr foreground){
            // WM_WINDOWPOSCHANGING can adjust geometry. A successful API call
            // alone does not establish the result, and failure is not atomic.
            const uint flags=0x10|0x4|0x200; // NOACTIVATE | NOZORDER | NOOWNERZORDER
            Quiet(foreground);
            IntPtr batch=BeginDeferWindowPos(targets.Length);
            Check(batch!=IntPtr.Zero,14);
            for(int i=0;i<targets.Length;i++){
                var w=targets[i];
                var r=destinations[i];
                batch=DeferWindowPos(batch,w.H,IntPtr.Zero,r.Left,r.Top,r.Width,r.Height,flags);
                Check(batch!=IntPtr.Zero,14);
            }
            // No EndDeferWindowPos on a failed precondition. Any uncommitted
            // batch handles die with this short-lived helper.
            foreach(var w in targets){w.Confirm(true);Eligible(w);}
            Quiet(foreground);
            Check(EndDeferWindowPos(batch),14);
            for(int pass=0;pass<2;pass++){
                if(pass!=0)Thread.Sleep(60);
                DisplayTarget.Active.Check();
                Quiet(foreground);
                for(int i=0;i<targets.Length;i++){
                    var w=targets[i];
                    var observed=Window.Describe(w.H);
                    Eligible(observed);
                    Check(observed.Id==Repositioned(w,destinations[i])&&observed.Area==destinations[i],14);
                }
            }
            Quiet(foreground);
        }
        static string LayoutRequest(bool apply){
            string kind=Line();
            bool undo=kind=="restore";
            Check(kind=="arrange"||undo,6);
            string number=Line();
            Check(number=="2"||number=="3"||number=="4",6);
            int count=number[0]-'0';
            var ids=new string[count];
            var handles=new IntPtr[count];
            var originals=new string[count];
            var prior=new Rectangle[count];
            for(int i=0;i<count;i++){
                ids[i]=Key();
                long h=long.Parse(Line(),NumberStyles.None,Inv);
                Check(h>0,6);
                handles[i]=new IntPtr(h);
                if(undo){originals[i]=Key();prior[i]=Previous(Line());}
            }
            Check(ids.Distinct().Count()==count&&handles.Distinct().Count()==count,6);
            string approved=apply?Key():null;
            Check(!String.IsNullOrEmpty(Environment.GetEnvironmentVariable("SWARM_APPROVED_DISPLAY")),11);
            var display=DisplayTarget.Select(true);
            var cancel=new Thread(delegate(){
                try{if(Console.ReadLine()!=null||apply)Environment.Exit(5);}catch{Environment.Exit(5);}
            });
            cancel.IsBackground=true;cancel.Start();
            IntPtr foreground=GetForegroundWindow();
            var tiles=Tiles(display.Work,display.Dpi,count);
            var next=undo?prior:tiles;
            var targets=new Window[count];
            for(int i=0;i<count;i++){
                var w=Window.Describe(handles[i]);
                Check(w.Id==ids[i],12);
                SignedApp(w);
                Eligible(w);
                if(undo){
                    Check(w.Area==tiles[i]&&InWorkArea(prior[i],display.Work)&&
                        Repositioned(w,prior[i])==originals[i],12);
                }
                targets[i]=w;
            }
            Check(targets.Select(w=>w.PidValue).Distinct().Count()==count,17);
            Check(targets.Where((w,i)=>w.Area!=next[i]).Any(),17);
            string report="["+String.Join(",",targets.Select((w,i)=>Geometry(w,next[i])))+"]";
            foreach(var w in targets)w.Confirm(true);
            if(apply){
                Check(Hash(report)==approved,12);
                // The existing independent watchdog checks the initial
                // foreground HWND at 12 ms intervals during the batch.
                Check(foreground!=IntPtr.Zero&&GetForegroundWindow()==foreground,17);
                Interlocked.Exchange(ref handoff,foreground.ToInt64());
                ApplyTiles(targets,next,foreground);
            }
            return report;
        }
    }
}
