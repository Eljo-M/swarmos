// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Windows.Automation;
using System.Windows.Automation.Provider;
using System.Windows.Forms;

namespace SwarmDesktop {
    // Explicit UIA provider so an append cannot use a legacy accessibility
    // proxy that might focus the field. Compare and append on its owner thread.
    sealed class ScratchEdit : Control, IRawElementProviderSimple, IValueProvider {
        internal ScratchEdit() {
            SetStyle(ControlStyles.Selectable, false);
            BackColor = Color.White;
            TabStop = false;
        }
        protected override void OnPaint(PaintEventArgs e) {
            TextRenderer.DrawText(e.Graphics, Text, Font, ClientRectangle, Color.Black,
                TextFormatFlags.NoPrefix | TextFormatFlags.WordBreak);
        }
        protected override void WndProc(ref Message message) {
            if (message.Msg == 0x003D && message.LParam.ToInt32() == AutomationInteropProvider.RootObjectId) {
                message.Result = AutomationInteropProvider.ReturnRawElementProvider(
                    Handle, message.WParam, message.LParam, this);
                return;
            }
            base.WndProc(ref message);
        }
        public ProviderOptions ProviderOptions { get { return ProviderOptions.ServerSideProvider; } }
        public IRawElementProviderSimple HostRawElementProvider {
            get { return AutomationInteropProvider.HostProviderFromHandle(Handle); }
        }
        public object GetPatternProvider(int id) { return id == ValuePattern.Pattern.Id ? this : null; }
        public object GetPropertyValue(int id) {
            if (id == AutomationElement.AutomationIdProperty.Id) return "SwarmScratch";
            if (id == AutomationElement.ControlTypeProperty.Id) return ControlType.Edit.Id;
            if (id == AutomationElement.IsPasswordProperty.Id) return false;
            return null;
        }
        public bool IsReadOnly { get { return false; } }
        public string Value { get { return Text; } }
        public void SetValue(string next) {
            if (InvokeRequired) { Invoke((Action)(() => SetValue(next))); return; }
            string current = Text;
            if (next.Length > Target.Limit || !next.StartsWith(current, StringComparison.Ordinal) ||
                !Request.Printable(next.Substring(current.Length))) throw new InvalidOperationException();
            Text = next;
            Invalidate();
        }
    }

    // The optional editor is a separate application process. The pipe supplies
    // its own edit HWND once, then serves only as a lifetime signal.
    sealed class Scratch : Form {
        readonly ScratchEdit editor = new ScratchEdit {
            Dock = DockStyle.Fill,
            Font = new Font("Consolas", 12)
        };
        protected override CreateParams CreateParams {
            get { var p = base.CreateParams; p.ExStyle |= 0x08000000; return p; }
        }
        protected override bool ShowWithoutActivation { get { return true; } }
        Scratch() {
            Text = "SwarmOS | Temporary scratch editor (unsaved)";
            Size = new Size(590, 290);
            Controls.Add(editor);
            StartPosition = FormStartPosition.Manual;
            var area = Screen.PrimaryScreen.WorkingArea;
            Location = new Point(area.Left + 16, area.Top + 16);
        }
        internal static int Run(bool fixture) {
            if (!Console.IsInputRedirected || !Console.IsOutputRedirected) return 2;
            using (var form = new Scratch()) {
                if (fixture) {
                    form.Location = new Point(-30000,-30000);
                    form.ShowInTaskbar = false;
                    form.Opacity = 0;
                    form.editor.Text = "original";
                }
                Action signal = delegate {
                    Console.WriteLine(form.editor.Handle.ToInt64());
                    Console.Out.Flush();
                    System.Threading.ThreadPool.QueueUserWorkItem(delegate {
                        try { Console.In.Read(); } finally { Environment.Exit(0); }
                    });
                };
                if (fixture) {
                    // Never make the disposable test HWND visible or interactive.
                    signal();
                    Application.Run();
                } else {
                    form.Shown += delegate { signal(); };
                    Application.Run(form);
                }
            }
            return 0;
        }
    }

    sealed class ScratchSession : IDisposable {
        readonly Process child;
        internal readonly IntPtr Editor;
        internal bool Closed { get { return child.HasExited; } }
        internal bool Owns(int pid, IntPtr handle) {
            return !Closed && pid == child.Id && handle == Editor;
        }
        internal ScratchSession(bool fixture) {
            child = Process.Start(new ProcessStartInfo(Application.ExecutablePath, fixture ? "--fixture" : "--scratch") {
                UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true
            });
            try {
                var ready = child.StandardOutput.ReadLineAsync();
                if (!ready.Wait(5000)) throw new TimeoutException();
                Editor = new IntPtr(Int64.Parse(ready.Result));
            } catch {
                Dispose();
                throw;
            }
        }
        public void Dispose() {
            child.StandardInput.Close();
            child.WaitForExit(1000);
            child.Dispose();
        }
    }

    sealed class Target {
        internal const int Limit = 8192;
        [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr hwnd, uint flags);
        [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
        [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
        [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
        [DllImport("UIAutomationCore.dll")] static extern bool UiaHasServerSideProvider(IntPtr hwnd);
        [DllImport("user32.dll")] static extern bool IsIconic(IntPtr hwnd);
        [DllImport("user32.dll", EntryPoint="GetWindowLongW")] static extern int Style(IntPtr hwnd, int index);
        [DllImport("advapi32.dll", SetLastError=true)] static extern bool OpenProcessToken(IntPtr process, uint access, out IntPtr token);
        [DllImport("advapi32.dll")] static extern bool GetTokenInformation(IntPtr token, int field, out int elevated, int size, out int returned);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        readonly AutomationElement element;
        readonly IntPtr handle, root;
        readonly int pid;
        readonly long started;
        readonly bool scratch;
        readonly bool testing;
        string baseline;

        internal readonly Rectangle Bounds;
        [StructLayout(LayoutKind.Sequential)]
        struct Box { internal int Left,Top,Right,Bottom; }
        [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd,out Box box);
        Box initial;
        internal bool Stationary() {
            Box now;int owner;
            return !IsIconic(root) && IsWindowVisible(handle) && GetAncestor(handle,2)==root &&
                GetWindowThreadProcessId(handle,out owner)!=0 && owner==pid &&
                GetWindowRect(handle,out now) && now.Equals(initial);
        }
        internal string Label { get { return scratch ? "Temporary scratch editor" : "Windows Notepad"; } }

        static void Require(bool condition) {
            if (!condition) throw new InvalidOperationException("Target validation failed.");
        }

        // Only accept OS-installed Notepad, under the same local user, unelevated.
        static bool Notepad(Process process) {
            if (!String.Equals(process.ProcessName, "notepad", StringComparison.OrdinalIgnoreCase)) return false;
            string image = process.MainModule.FileName;
            string windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
            string store = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "WindowsApps") + "\\";
            bool known = String.Equals(image, Path.Combine(windows, "System32", "notepad.exe"), StringComparison.OrdinalIgnoreCase)
                || String.Equals(image, Path.Combine(windows, "notepad.exe"), StringComparison.OrdinalIgnoreCase)
                || (image.StartsWith(store + "Microsoft.WindowsNotepad_", StringComparison.OrdinalIgnoreCase)
                    && image.EndsWith("__8wekyb3d8bbwe\\Notepad\\Notepad.exe", StringComparison.OrdinalIgnoreCase)
                    && image.Substring(store.Length).Split('\\').Length == 3);
            if (!known) return false;
            IntPtr token;
            if (!OpenProcessToken(process.Handle, 8, out token)) return false;
            try {
                int elevated, returned;
                if (!GetTokenInformation(token, 20, out elevated, sizeof(int), out returned) || elevated != 0) return false;
                using (var owner = new WindowsIdentity(token))
                using (var caller = WindowsIdentity.GetCurrent())
                    return caller.User.Equals(owner.User);
            } finally { CloseHandle(token); }
        }

        internal Target(AutomationElement field, ScratchSession session, bool selfTest = false) {
            element = field;
            handle = new IntPtr(field.Current.NativeWindowHandle);
            Require(handle != IntPtr.Zero);
            root = GetAncestor(handle, 2);
            pid = field.Current.ProcessId;
            using (var process = Process.GetProcessById(pid))
            using (var own = Process.GetCurrentProcess()) {
                started = process.StartTime.Ticks;
                scratch = session != null && session.Owns(pid, handle);
                Require(!selfTest || scratch);
                Require(process.SessionId == own.SessionId);
            }
            testing = selfTest;
            var box = field.Current.BoundingRectangle;
            Bounds = new Rectangle((int)box.X, (int)box.Y, (int)box.Width, (int)box.Height);
            Require(testing || (Bounds.Width > 0 && Bounds.Height > 0));
            Require(GetWindowRect(handle,out initial));
            // Validate capability before selection. Read text only after arming.
            Pattern();
        }

        ValuePattern Pattern() {
            int owner;
            Require(GetWindowThreadProcessId(handle, out owner) != 0 && owner == pid);
            Require(root != IntPtr.Zero && GetAncestor(handle, 2) == root && !IsIconic(root));
            if (testing) Require(!IsWindowVisible(handle) && !IsWindowVisible(root) && GetForegroundWindow() != root);
            else Require(IsWindowVisible(handle));
            using (var process = Process.GetProcessById(pid))
                Require(process.StartTime.Ticks == started && (scratch || Notepad(process)));
            int style = Style(handle, -16);
            Require((scratch || (style & 4) != 0) && (style & (0x20 | 0x800)) == 0); // multiline, no password or read-only style
            Require(UiaHasServerSideProvider(handle));
            var live = AutomationElement.FromHandle(handle);
            Require(Automation.Compare(element, live));
            var current = live.Current;
            if (scratch) Require(current.AutomationId == "SwarmScratch");
            Require(current.ProcessId == pid && current.IsEnabled && (testing || !current.IsOffscreen));
            Require(false.Equals(live.GetCurrentPropertyValue(AutomationElement.IsPasswordProperty, true)));
            Require(current.ControlType == ControlType.Edit || current.ControlType == ControlType.Document);
            // Keep the same visible target and reject moved or switched windows.
            var rect = current.BoundingRectangle;
            Require(Bounds == new Rectangle((int)rect.X, (int)rect.Y, (int)rect.Width, (int)rect.Height));
            var value = (ValuePattern)live.GetCurrentPattern(ValuePattern.Pattern);
            Require(!value.Current.IsReadOnly);
            return value;
        }

        internal void Arm() {
            string text = Pattern().Current.Value;
            Require(text != null && text.Length <= Limit);
            baseline = text;
        }

        // Called once after an operator approves a specific proposal.
        internal void Append(string suffix, Func<bool> canceled) {
            Require(baseline != null && Request.Printable(suffix) && baseline.Length + suffix.Length <= Limit);
            var value = Pattern();
            Require(value.Current.Value == baseline);
            string next = baseline + suffix;
            Require(!canceled());
            value.SetValue(next);
            var timeout = Stopwatch.StartNew();
            // Some providers return before the control processes the change.
            // Never repeat a write, even if confirmation times out.
            while (true) {
                string observed = Pattern().Current.Value;
                if (observed == next) break;
                Require(observed == baseline && !canceled() && timeout.ElapsedMilliseconds < 500);
                System.Threading.Thread.Sleep(15);
            }
            baseline = next;
        }
    }
}
