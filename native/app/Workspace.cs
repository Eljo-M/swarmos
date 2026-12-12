// SPDX-License-Identifier: MIT
using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;

namespace SwarmOS {
    sealed partial class Launcher {
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        readonly Timer keys = new Timer { Interval = 35 };
        Handoff job;
        bool busy, reviewed, compact, esc, modelBusy, dialogOpen, editorStopped;
        string localFile;
        readonly Stopwatch reviewAge=new Stopwatch();
        TaskDock dock;
        void SetupWork() {
            keys.Tick += delegate {
                bool down=(GetAsyncKeyState((int)Keys.Escape)&0x8000)!=0;
                if ((native && !editorStopped && services.EditorStopped) ||
                    (down && !esc && !dialogOpen && (busy || modelBusy || reviewed))) StopWork();
                esc=down;
            };
            if (!testing) keys.Start();
            FormClosing += delegate {
                keys.Stop();
                if (job!=null) job.Stop.Cancel();
                if (dock!=null) dock.Close();
            };
            FormClosed += delegate { keys.Dispose(); };
        }
        void Send(object data) {
            if (!closing && pageReady && services.Running && view.CoreWebView2.Source==services.Page)
                view.CoreWebView2.PostWebMessageAsJson(new JavaScriptSerializer().Serialize(data));
        }
        void Report(string role,string detail) {
            if (closing || !IsHandleCreated) return;
            try {
                BeginInvoke((Action)delegate {
                    if(closing) return;
                    if(dock!=null) dock.Describe(role);
                    Send(new {type="activity",role=role,detail=detail});
                });
            } catch(InvalidOperationException) {}
        }
        void StopWork() {
            if(native && !editorStopped) {
                editorStopped=true;
                services.StopEditor();
                Send(new {type="editor-stopped"});
            }
            if(job!=null && (busy || reviewed)) job.Stop.Cancel();
            reviewed=false;
            if (dock!=null) dock.Hide();
            Send(new {type="halt"});
        }
        void PauseWork() {
            if(!busy || job==null || job.Stop.IsCancellationRequested) return;
            if(job.Gate.IsSet) job.Gate.Reset(); else job.Gate.Set();
            if(dock!=null) dock.Paused(!job.Gate.IsSet);
            Send(new {type="paused",value=!job.Gate.IsSet});
        }
        void ToggleDock() {
            if(dock==null || dock.IsDisposed) {
                dock=new TaskDock(PauseWork,StopWork,()=>{WindowState=FormWindowState.Normal;Activate();});
            }
            if(dock.Visible) dock.Hide();
            else {dock.Describe(busy?"Working":modelBusy?"Local model":reviewed?"Review":"Ready");dock.Show();}
        }
        string[] Pick() {
            using(var pick=new OpenFileDialog {
                Title="Choose notes and an optional hours sheet from one folder",
                Filter="Project files|*.txt;*.md;*.csv",Multiselect=true,CheckFileExists=true,
                DereferenceLinks=false,RestoreDirectory=true
            }) return pick.ShowDialog(this)==DialogResult.OK?pick.FileNames:null;
        }
        internal static void ScaleWindow(Form form) {
            form.AutoScaleMode=AutoScaleMode.None;
            float factor;
            using(var g=Graphics.FromHwnd(IntPtr.Zero)) factor=g.DpiX/96f;
            if(factor==1) return;
            form.ClientSize=new Size((int)(form.ClientSize.Width*factor),(int)(form.ClientSize.Height*factor));
            foreach(Control c in form.Controls) c.SetBounds((int)(c.Left*factor),(int)(c.Top*factor),
                (int)(c.Width*factor),(int)(c.Height*factor));
        }
        bool Approve() {
            using(var sheet=new Form { Text="SwarmOS  /  Approve file changes",ClientSize=new Size(620,480),
                StartPosition=FormStartPosition.CenterParent,FormBorderStyle=FormBorderStyle.FixedDialog,
                MaximizeBox=false,MinimizeBox=false,BackColor=Color.FromArgb(248,249,246),Font=new Font("Segoe UI",10) }) {
                sheet.Controls.Add(new Label {Text="Create this handoff?",Font=new Font("Segoe UI",18,FontStyle.Bold),
                    Bounds=new Rectangle(24,20,565,44)});
                sheet.Controls.Add(new Label {Text="Create a new folder, one report and the listed note copies. Originals stay unchanged.",
                    Bounds=new Rectangle(26,73,565,48)});
                var preview=new TextBox {Multiline=true,ReadOnly=true,ScrollBars=ScrollBars.Vertical,WordWrap=true,
                    Bounds=new Rectangle(26,123,565,272),Font=new Font("Consolas",10),BackColor=Color.White};
                preview.Text=job.Destination+"\r\n\r\n"+String.Join("\r\n",job.Files.Where(f=>!f.Csv).Select(f=>"Notes\\"+f.Name))
                    +"\r\n\r\nSummary.txt\r\n\r\n"+job.Summary;
                sheet.Controls.Add(preview);
                var no=new Button {Text="Cancel",Bounds=new Rectangle(302,414,126,42),DialogResult=DialogResult.Cancel};
                var yes=new Button {Text="Create files",Bounds=new Rectangle(442,414,150,42),FlatStyle=FlatStyle.Flat,
                    BackColor=Color.FromArgb(32,73,220),ForeColor=Color.White,DialogResult=DialogResult.OK};
                sheet.Controls.Add(no);sheet.Controls.Add(yes);sheet.CancelButton=no;sheet.ActiveControl=no;
                ScaleWindow(sheet);
                sheet.AutoScroll=true;
                sheet.AutoScrollMinSize=sheet.ClientSize;
                var area=Screen.FromControl(this).WorkingArea;
                sheet.Size=new Size(Math.Min(sheet.Width,area.Width),Math.Min(sheet.Height,area.Height));
                return sheet.ShowDialog(this)==DialogResult.OK;
            }
        }
        async void WorkCommand(string action) {
            if(closing || !services.Running || view.CoreWebView2.Source!=services.Page) return;
            if(action=="stop") { StopWork();return; }
            if(action=="model-on" || action=="model-off"){
                modelBusy=action=="model-on";
                if(dock!=null && !busy) dock.Describe(modelBusy?"Local model":reviewed?"Review":"Ready");
                return;
            }
            if(action=="dock"){ToggleDock();return;}
            if(dialogOpen) return;
            if(action=="pause") {PauseWork();return;}
            if(busy) return;
            try {
                if(action.StartsWith("attach:",StringComparison.Ordinal)) {
                    if(reviewed && job!=null && action.StartsWith("attach:"+job.Id+":",StringComparison.Ordinal)) {
                        job.Attach(action.Substring(job.Id.Length+8));
                        Send(new {type="amended",summary=job.Summary});
                    }
                    return;
                }
                if(action=="memory" && !loading && !modelBusy) {
                    compact=!compact;
                    if(localFile!=null) LoadLocal(localFile); else Bootstrap();
                    return;
                }
                if(action=="discard") {
                    if (job!=null) job.Stop.Cancel();
                    job=null;reviewed=false;Send(new {type="idle"});return;
                }
                if(action=="folder" || action=="report") {
                    if(job!=null && job.Created && !reviewed && job.Digest!=null)
                        job.Open(action=="folder");
                    return;
                }
                if(action=="apply") {
                    if(!reviewed || job==null) return;
                    dialogOpen=true;
                    bool accepted=Approve();
                    dialogOpen=false;
                    if (!accepted || closing || !reviewed) return;
                    reviewed=false;
                    if(reviewAge.Elapsed.TotalMinutes>10) throw new InvalidDataException("Review expired. Choose the inputs again.");
                    busy=true;
                    Send(new {type="saving"});
                    await Task.Run(()=>job.Commit());
                    job.Stop.Token.ThrowIfCancellationRequested();
                    Send(new {type="saved",digest=job.Digest});
                    return;
                }
                if(action!="pick" && action!="example") return;
                dialogOpen=true;
                var files=action=="pick"?Pick():new[]{"Launch.txt","Budget.txt","Review.txt","Hours.csv"}
                    .Select(f=>Path.Combine(LocalServices.Root,"Example",f)).ToArray();
                dialogOpen=false;
                if(files==null || closing) return;
                reviewed=false;busy=true;job=null;
                Send(new {type="checking"});
                job=new Handoff(files,Report);
                await Task.Run(()=>job.Inspect());
                job.Stop.Token.ThrowIfCancellationRequested();
                reviewed=true;reviewAge.Restart();
                Send(new {type="review",id=job.Id,summary=job.Summary,hours=job.Hours,rows=job.Rows,
                    dest=job.Destination,files=job.Files.Select(f=>new {name=f.Name,bytes=f.Length,hash=f.Hash,csv=f.Csv}).ToArray()});
            } catch(Exception ex) {
                if(closing) return;
                reviewed=false;
                var reason=ex is OperationCanceledException?"Stopped by operator.":
                    ex is InvalidDataException?ex.Message:"Unable to complete this operation. Check the selected files and local permissions.";
                if(job!=null && job.Created) reason+=" Inspect any files already created in "+job.Destination+". Nothing was retried.";
                Send(new {type="problem",reason=reason});
            } finally {
                if(!closing && dock!=null) {dock.Paused(false);dock.Describe(reviewed?"Review":"Ready");}
                dialogOpen=false;busy=false;
            }
        }
    }

    sealed class TaskDock : Form {
        readonly Label state=new Label();
        readonly Button pause=new Button();
        protected override bool ShowWithoutActivation {get{return true;}}
        protected override CreateParams CreateParams {
            get {var cp=base.CreateParams;cp.ExStyle|=0x08000000|0x00000080;return cp;}
        }
        internal TaskDock(Action toggle,Action stop,Action open) {
            FormBorderStyle=FormBorderStyle.None;TopMost=true;ShowInTaskbar=false;
            StartPosition=FormStartPosition.Manual;
            BackColor=Color.FromArgb(17,25,37);ForeColor=Color.White;
            Font=new Font("Segoe UI",10,FontStyle.Bold);ClientSize=new Size(420,52);
            var area=Screen.FromPoint(Cursor.Position).WorkingArea;
            state.SetBounds(16,14,121,28);state.ForeColor=Color.Aquamarine;Controls.Add(state);
            Add(new Button(),"Open",134,open);Add(pause,"Pause",204,toggle);
            var halt=new Button();Add(halt,"Esc  Stop",282,stop);halt.ForeColor=Color.LightSalmon;halt.Width=90;
            var hide=new Button();Add(hide,"×",373,Hide);hide.Width=41;
            Paused(false);
            Launcher.ScaleWindow(this);
            Location=new Point(area.Left+(area.Width-Width)/2,area.Bottom-Height-18);
        }
        void Add(Button button,string label,int x,Action action) {
            button.Text=label;button.SetBounds(x,6,72,39);button.FlatStyle=FlatStyle.Flat;
            button.FlatAppearance.BorderSize=0;button.Click+=delegate{action();};Controls.Add(button);
        }
        internal void Describe(string label) {state.Text=label;pause.Enabled=label!="Ready" && label!="Review" && label!="Local model";}
        internal void Paused(bool value){pause.Text=value?"Resume":"Pause";}
    }
}
