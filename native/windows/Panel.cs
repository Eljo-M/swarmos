// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Diagnostics;
using System.Drawing;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Forms;

namespace SwarmDesktop {
    sealed class OperatorPanel : Form {
        readonly Overlay overlay = new Overlay();
        readonly Timer tick = new Timer { Interval = 20 };
        readonly Stopwatch countdown = new Stopwatch();
        readonly Button pick = new Button { Text = "Pick in 3s", AccessibleDescription = "Move the pointer over the target editor during the countdown" };
        readonly Label status = new Label { AutoEllipsis = true };
        readonly Label source = new Label { UseMnemonic = false };
        readonly CheckBox show = new CheckBox { Text = "Show agent cursors", Checked = true };
        readonly TextBox preview = new TextBox {
            ReadOnly = true, Multiline = true, WordWrap = true, Font = new Font("Consolas", 10), BackColor = Color.White
        };
        readonly Button scratchButton = new Button { Text = "Open scratch" };
        readonly Button arm = new Button { Text = "Arm" };
        readonly Button disarm = new Button { Text = "Disarm" };
        readonly Button allow = new Button { Text = "Append once", TabStop = false };
        readonly Button deny = new Button { Text = "Deny" };
        readonly Stopwatch age = new Stopwatch();
        ScratchSession scratch;
        Target target;
        Request pending;
        bool armed, busy, f8;

        protected override CreateParams CreateParams {
            get { var p = base.CreateParams; p.ExStyle |= 0x08000000; return p; }
        }
        protected override bool ShowWithoutActivation { get { return true; } }

        readonly float scale;
        int Px(int value) { return (int)Math.Round(value * scale); }
        internal OperatorPanel() {
            AutoScaleMode = AutoScaleMode.None;
            using(var g=Graphics.FromHwnd(IntPtr.Zero)) scale=g.DpiX/96f;
            Text = "SwarmOS   /   Editor access";
            BackColor = Color.FromArgb(248,249,246);
            ForeColor = Color.FromArgb(16,29,55);
            Font = new Font("Segoe UI", 10);
            ClientSize = new Size(Px(548), Px(446));
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = MinimizeBox = false;
            StartPosition = FormStartPosition.Manual;
            var area = Screen.PrimaryScreen.WorkingArea;
            AutoScroll=true;
            AutoScrollMinSize=ClientSize;
            Size=new Size(Math.Min(Width,area.Width-16),Math.Min(Height,area.Height-16));
            Location = new Point(area.Right - Width - 8, area.Top + 8);
            TopMost = true;
            Place(new Label { Text = "Select Pick in 3s and hover over scratch or Notepad.\r\nOr point and hold F8. Use a disposable document." }, 16, 12, 516, 48);
            Place(scratchButton,16,64,126,36);
            Place(pick,148,64,98,36);
            Place(arm,252,64,69,36);
            Place(disarm,327,64,78,36);
            show.Text = "Cursors";
            Place(show,412,64,120,36);
            Place(status,16,112,516,48);
            Place(source,16,164,516,26);
            Place(preview,16,194,516,132);
            Place(allow,16,338,150,38);
            Place(deny,174,338,98,38);
            var stop = new Button { Text = "STOP  /  Esc", BackColor = Color.Firebrick, ForeColor = Color.White };
            Place(stop,350,338,182,38);
            Place(new Label { Text = "Approval appends the displayed text once.\r\nStop closes the session and discards the scratch editor." },16,390,516,52);
            foreach(var button in new[]{scratchButton,pick,arm,disarm,allow,deny,stop}) {
                button.FlatStyle=FlatStyle.Flat;
                button.FlatAppearance.BorderColor=Color.FromArgb(184,193,207);
                if(button!=stop) button.BackColor=Color.White;
            }
            foreach(var button in new[]{pick,allow}) {
                button.BackColor=Color.FromArgb(32,73,220);
                button.ForeColor=Color.White;
            }
            arm.Enabled=allow.Enabled=deny.Enabled=disarm.Enabled=false;
            pick.Click += delegate {
                if (armed || busy) return;
                if (countdown.IsRunning) {
                    countdown.Reset(); pick.Text="Pick in 3s"; State("Selection canceled."); return;
                }
                target=null;countdown.Restart();pick.Text="Cancel";
                State("Move the pointer over the editor. Selecting in 3 seconds.");
            };
            stop.Click += delegate { Program.Stop(); };
            FormClosing += delegate { Program.Stop(); };
            scratchButton.Click += async delegate {
                if (scratch != null) return;
                busy = true;
                State("Opening a temporary scratch editor...");
                try { scratch = await Task.Run(() => new ScratchSession(false)); }
                catch (Exception) { scratch = null; }
                busy = false;
                State(scratch == null ? "Cannot open editor." : "Hover over the editor's text field and press F8.");
            };
            arm.Click += delegate { Arm(); };
            disarm.Click += delegate { Disarm("Disarmed. Select a target with F8."); };
            deny.Click += delegate { Finish("denied","operator declined"); };
            // Require a deliberate mouse click. No default or keyboard approval.
            allow.MouseClick += delegate(object sender, MouseEventArgs e) {
                if (e.Button == MouseButtons.Left && age.ElapsedMilliseconds >= 500) Approve();
            };
            show.CheckedChanged += delegate {
                RefreshOverlay();
                Program.Reply("",armed ? "armed" : "ready",show.Checked ? "overlay on" : "overlay off");
            };
            tick.Tick += delegate {
                if (!busy && scratch != null && scratch.Closed) {
                    scratch.Dispose();
                    scratch = null;
                    Disarm("Scratch editor closed. Select a target with F8.");
                }
                if(countdown.IsRunning) {
                    long left=3000-countdown.ElapsedMilliseconds;
                    if(left>0) {status.Text="Hover over the target field. Selecting in "+((left+999)/1000)+" s.";return;}
                    countdown.Reset();pick.Text="Pick in 3s";SelectEditor();return;
                }
                if(!busy && armed && target!=null && !target.Stationary()) {
                    Disarm("The editor moved or closed. Select it again.");return;
                }
                bool key = Program.Pressed(Keys.F8);
                if (key && !f8 && !armed && !busy) SelectEditor();
                f8 = key;
                if (pending != null && !busy && age.Elapsed.TotalSeconds >= 45)
                    Finish("denied","approval expired");
            };
            State("Disarmed. Select a target with F8.");
            tick.Start();
        }

        void Place(Control control, int x, int y, int w, int h) {
            control.SetBounds(Px(x),Px(y),Px(w),Px(h));
            Controls.Add(control);
        }

        void State(string message) {
            status.Text = message;
            arm.Enabled = !busy && !armed && target != null;
            disarm.Enabled = !busy && target != null;
            pick.Enabled = !busy && !armed;
            scratchButton.Enabled = !busy && !armed && !countdown.IsRunning && target == null && scratch == null;
            allow.Enabled = deny.Enabled = !busy && armed && pending != null;
        }

        async void SelectEditor() {
            busy = true;
            target = null;
            State("Checking the selected control...");
            Point location = Cursor.Position;
            try {
                target = await Task.Run(() => new Target(AutomationElement.FromPoint(
                    new System.Windows.Point(location.X,location.Y)), scratch));
            } catch (Exception) { target = null; }
            busy = false;
            State(target == null ? "Unsupported control. Choose a writable scratch or Notepad editor." :
                target.Label + " at " + target.Bounds.Location + ". Click Arm to monitor changes.");
        }

        async void Arm() {
            busy = true;
            State("Rechecking selection...");
            try { await Task.Run(() => target.Arm()); }
            catch (Exception) { busy = false; Disarm("Cannot arm this editor. Try an empty scratch editor."); return; }
            busy = false;
            armed = true;
            State("Armed for " + target.Label + ". Waiting for a proposal.");
            Program.Reply("","armed","operator armed");
        }

        void RefreshOverlay() {
            if (show.Checked && overlay.Count != 0) overlay.Show();
            else overlay.Hide();
        }

        void ClearProposal() {
            pending = null;
            age.Reset();
            preview.Clear();
            source.Text = "";
        }

        void Disarm(string message) {
            countdown.Reset();pick.Text="Pick in 3s";
            armed = false;
            target = null;
            ClearProposal();
            overlay.ClearMarkers();
            State(message);
            Program.Reply("","disarmed","selection released");
        }

        internal void Offer(Request q) {
            if (!armed || busy || pending != null || Program.Stopped) {
                Program.Reply(q.Id,"denied","not available");
                return;
            }
            pending = q;
            source.Text = q.Agent + " requests an append (" + q.Text.Length + " UTF-16 units)";
            preview.Text = q.Text;
            overlay.Mark(q,target.Bounds);
            RefreshOverlay();
            State("Target: " + target.Label + " at " + target.Bounds.Location + ". Approval expires in 45 seconds.");
            age.Restart();
        }

        void Finish(string outcome,string detail) {
            string id = pending.Id;
            if(outcome!="applied") overlay.ClearMarkers();
            ClearProposal();
            State(outcome + ". Armed for " + target.Label + ".");
            Program.Reply(id,outcome,detail);
        }

        async void Approve() {
            if (!armed || busy || pending == null || age.Elapsed.TotalSeconds >= 45) return;
            busy = true;
            State("Checking the document and applying this append...");
            try {
                await Task.Run(() => target.Append(pending.Text, () => Program.Stopped || age.Elapsed.TotalSeconds >= 45));
            } catch (Exception) {
                busy = false;
                Disarm("Target changed or write unconfirmed. Inspect the document before rearming.");
                return;
            }
            busy = false;
            overlay.Mark(pending,target.Bounds,true);
            Finish("applied","append verified");
        }

        protected override void Dispose(bool disposing) {
            if (disposing) { tick.Dispose(); overlay.Dispose(); }
            base.Dispose(disposing);
        }
    }
}
