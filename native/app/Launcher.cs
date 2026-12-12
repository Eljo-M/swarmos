// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Threading.Tasks;
using System.Web.Script.Serialization;
using System.Windows.Forms;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.WinForms;

namespace SwarmOS {
    sealed partial class Launcher : Form {
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
        readonly WebView2 view = new WebView2 { Dock = DockStyle.Fill, AllowExternalDrop = false };
        readonly Timer monitor = new Timer { Interval = 1000 };
        readonly LocalServices services;
        readonly bool testing, native;
        readonly DateTime deadline = DateTime.UtcNow.AddSeconds(150);
        string origin = "", status = "Choose a GGUF or connect to a local server.";
        bool pageReady, authenticated, catalog, loading, closing, fixture;
        int result = 1;

        Launcher(LocalServices services, bool native, bool testing) {
            this.services = services;
            this.native = native;
            this.testing = testing;
            Text = "SwarmOS";
            StartPosition = FormStartPosition.CenterScreen;
            MinimumSize = new Size(800, 600);
            Size = new Size(1360, 880);
            WindowState = testing ? FormWindowState.Normal : FormWindowState.Maximized;
            BackColor = Color.FromArgb(248,249,246);
            SetupWork();
            Controls.Add(view);
            FormClosing += delegate { closing = true; };
            monitor.Tick += delegate {
                if (!services.Running || (testing && DateTime.UtcNow > deadline)) {
                    Fail(5, "The local desktop stopped responding. Close and reopen SwarmOS.");
                } else if (origin != "" && !services.Serving) {
                    origin = "";
                    status = "The local model stopped. Choose a GGUF to retry.";
                    Bootstrap();
                }
            };
        }

        async void Initialize() {
            try {
                await services.StartDesktop(native);
                if (closing) return;
                monitor.Start();
            } catch {
                Fail(2, "Cannot start the local desktop. Check swarmd.exe, index.html and the optional Native Mode companion.");
                return;
            }
            try {
                string profile = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
                    "SwarmOS", "WebView");
                var env = await CoreWebView2Environment.CreateAsync(null, profile);
                if (closing) return;
                await view.EnsureCoreWebView2Async(env);
                if (closing) return;
                var web = view.CoreWebView2;
                var settings = web.Settings;
                settings.AreDevToolsEnabled = false;
                settings.AreDefaultContextMenusEnabled = false;
                settings.AreBrowserAcceleratorKeysEnabled = false;
                settings.AreHostObjectsAllowed = false;
                settings.IsPasswordAutosaveEnabled = false;
                settings.IsGeneralAutofillEnabled = false;
                settings.IsWebMessageEnabled = true;
                web.NavigationStarting += (sender, e) => {
                    if (e.Uri != services.Page || !services.Running) e.Cancel = true;
                    else pageReady = false;
                };
                web.FrameNavigationStarting += (sender, e) => e.Cancel = true;
                web.NewWindowRequested += (sender, e) => e.Handled = true;
                web.DownloadStarting += (sender, e) => e.Cancel = true;
                web.PermissionRequested += (sender, e) => e.State = CoreWebView2PermissionState.Deny;
                web.LaunchingExternalUriScheme += (sender, e) => e.Cancel = true;
                web.AddWebResourceRequestedFilter("*", CoreWebView2WebResourceContext.All);
                string socket = services.Page.Replace("http://", "ws://");
                web.WebResourceRequested += (sender, e) => {
                    if (!e.Request.Uri.StartsWith(services.Page, StringComparison.Ordinal) &&
                        !e.Request.Uri.StartsWith(socket, StringComparison.Ordinal))
                        e.Response = env.CreateWebResourceResponse(null, 403, "Forbidden", "");
                };
                web.WebMessageReceived += Receive;
                web.NavigationCompleted += (sender, e) => {
                    if (!closing && !e.IsSuccess && web.Source != services.Page)
                        Fail(4, "Unable to load the local desktop.");
                };
                if (testing) await InstallTest(web);
                if (closing) return;
                web.Navigate(services.Page);
                string file = LocalServices.DefaultModel();
                if (file != null) LoadLocal(file);
                else if (!File.Exists(LocalServices.Runtime))
                    status = "Connect to a local server. The bundled inference runtime is missing.";
            } catch {
                Fail(3, "Cannot initialize Microsoft Edge WebView2. Install or update the x64 Evergreen runtime and reopen SwarmOS.");
            }
        }

        // Never expose credentials in command-line arguments, the URL or logs.
        void Bootstrap() {
            if (closing || !pageReady || !services.Running || view.CoreWebView2.Source != services.Page) return;
            string body = new JavaScriptSerializer().Serialize(new {
                type = "bootstrap", code = services.Code, origin = origin, modelStatus = status,
                compact = compact, modelName = localFile == null ? "" : Path.GetFileNameWithoutExtension(localFile), native = native
            });
            view.CoreWebView2.PostWebMessageAsJson(body);
        }

        void Receive(object sender, CoreWebView2WebMessageReceivedEventArgs e) {
            if (closing || e.Source != services.Page || view.CoreWebView2.Source != services.Page || !services.Running) return;
            string action;
            try { action = e.TryGetWebMessageAsString(); }
            catch (ArgumentException) { return; }
            if (action == null) return;
            if (pageReady && (!testing || action=="work:example") && action.StartsWith("work:",StringComparison.Ordinal)) {
                BeginInvoke((Action)(()=>WorkCommand(action.Substring(5))));
                return;
            }
            switch (action) {
                case "ready":
                    pageReady = true;
                    Bootstrap();
                    break;
                case "choose-model":
                    if (pageReady && !loading && !testing) {
                        // A native modal loop must run outside the WebView event callback.
                        BeginInvoke((Action)Choose);
                    }
                    break;
                case "self-test-authorized":
                    if (testing) { authenticated = true; CheckTest(); }
                    break;
                case "self-test-fixture":
                    if (testing) { fixture = true; CheckTest(); }
                    break;
                case "self-test-model":
                    if (testing) { catalog = true; CheckTest(); }
                    break;
                case "self-test-denied":
                    if (testing) Fail(6, "");
                    break;
            }
        }

        void Choose() {
            if (closing || loading || !services.Running || view.CoreWebView2.Source != services.Page) return;
            if (!File.Exists(LocalServices.Runtime)) {
                status = "Missing runtime/llama-server.exe. Connect to an existing server.";
                Bootstrap();
                return;
            }
            using (var picker = new OpenFileDialog {
                Title = "Open a trusted local GGUF model", Filter = "GGUF models (*.gguf)|*.gguf",
                Multiselect = false, CheckFileExists = true, RestoreDirectory = true,
                InitialDirectory = Directory.Exists(LocalServices.Models) ? LocalServices.Models : LocalServices.Root
            }) {
                if (picker.ShowDialog(this) == DialogResult.OK) LoadLocal(picker.FileName);
            }
        }

        async void LoadLocal(string file) {
            localFile = file;
            loading = true;
            origin = "";
            status = "Loading local GGUF...";
            Bootstrap();
            try { origin = await services.LoadModel(file,compact); }
            catch { origin = ""; }
            loading = false;
            if (closing) return;
            status = origin == "" ? "Could not start this model. Choose another GGUF or connect to a server." : "Local model ready";
            Bootstrap();
            if (testing) {
                if (origin == "") Fail(7, "");
                else CheckTest();
            }
        }

        // The hidden test may inspect the bundled example. It cannot save or open files.
        static Task<string> InstallTest(CoreWebView2 web) {
            return web.AddScriptToExecuteOnDocumentCreatedAsync(@"
                let checkedFiles = false;
                chrome.webview.addEventListener('message', async ({data}) => {
                    if(data.type==='problem') chrome.webview.postMessage('self-test-denied');
                    if(data.type==='review'){
                        setTimeout(()=>{
                            const ok=data.hours==='6.5' && data.files.length===4 &&
                              document.querySelectorAll('#inputList .wLine').length===4 &&
                              document.querySelector('#report11 pre').textContent===data.summary;
                            chrome.webview.postMessage(ok?'self-test-fixture':'self-test-denied');
                        },0);
                    }
                    if(data.type !== 'bootstrap') return;
                    try {
                        if(!document.getElementById('workbench') || !window.workspaceReady) throw Error();
                        if(!checkedFiles){checkedFiles=true;document.querySelector('[data-do=example]').click()}
                        const reply = await fetch('/desktop/status', {method:'POST',
                            headers:{'Authorization':'Bearer '+data.code,'Content-Type':'application/json'},body:'{}'});
                        const state = await reply.json();
                        if(!reply.ok || state.armed !== false || state.native !== false) throw Error();
                        if(document.getElementById('desktopCode').value !== data.code) throw Error();
                        if(data.origin) {
                            if(document.getElementById('baseURL').value !== data.origin) throw Error();
                            const models = await fetch('/desktop/models', {method:'POST',
                                headers:{'Authorization':'Bearer '+data.code,'Content-Type':'application/json'},
                                body:JSON.stringify({origin:data.origin,protocol:'sse'})});
                            if(!models.ok || !(await models.json()).models.includes('local')) throw Error();
                            chrome.webview.postMessage('self-test-model');
                        }
                        chrome.webview.postMessage('self-test-authorized');
                    } catch { chrome.webview.postMessage('self-test-denied'); }
                });");
        }

        void CheckTest() {
            if (!loading && authenticated && fixture && (origin == "" || catalog)) EndTest(0);
        }
        void EndTest(int code) {
            if (closing) return;
            closing = true;
            result = code;
            BeginInvoke((Action)Application.ExitThread);
        }
        void Fail(int code, string message) {
            if (closing) return;
            if (testing) { EndTest(code); return; }
            closing = true;
            BeginInvoke((Action)delegate {
                MessageBox.Show(this, message, "SwarmOS", MessageBoxButtons.OK, MessageBoxIcon.Error);
                Close();
            });
        }
        protected override void Dispose(bool disposing) {
            if (disposing) monitor.Dispose();
            base.Dispose(disposing);
        }

        [STAThread]
        static int Main(string[] args) {
            bool test = args.Length == 1 && args[0] == "--self-test";
            bool native = args.Length == 1 && args[0] == "--native";
            if (args.Length != 0 && !test && !native) return 64;
            foreach (var option in new[] { "ADDITIONAL_BROWSER_ARGUMENTS", "USER_DATA_FOLDER",
                "BROWSER_EXECUTABLE_FOLDER", "WAIT_FOR_SCRIPT_DEBUGGER", "PIPE_FOR_SCRIPT_DEBUGGER" })
                Environment.SetEnvironmentVariable("WEBVIEW2_" + option, null);
            SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            try {
                using (var services = new LocalServices())
                using (var window = new Launcher(services, native, test)) {
                    if (test) {
                        // Create handles without displaying the form or taking focus.
                        if (window.Handle == IntPtr.Zero || window.view.Handle == IntPtr.Zero) return 8;
                        window.BeginInvoke((Action)window.Initialize);
                        Application.Run();
                        return window.result;
                    }
                    window.Shown += delegate { window.Initialize(); };
                    Application.Run(window);
                    return 0;
                }
            } catch (Exception failure) {
                if (test) Console.Error.WriteLine(failure.GetType().Name);
                if (!test) MessageBox.Show("SwarmOS could not start. Check that the complete application folder is present.",
                    "SwarmOS", MessageBoxButtons.OK, MessageBoxIcon.Error);
                return 1;
            }
        }
    }
}
