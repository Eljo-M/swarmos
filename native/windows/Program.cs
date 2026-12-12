// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Runtime.Serialization.Json;
using System.Security.Principal;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;
using System.Windows.Forms;
using System.Xml;
using System.Xml.Linq;

namespace SwarmDesktop {
    sealed class Request {
        internal string Id, Agent, Color, Text;
        internal static bool Printable(string text) {
            if (String.IsNullOrWhiteSpace(text) || text.Length > 256) return false;
            for (int i = 0; i < text.Length; i++) {
                UnicodeCategory c = CharUnicodeInfo.GetUnicodeCategory(text, i);
                if (c == UnicodeCategory.Control || c == UnicodeCategory.Format ||
                    c == UnicodeCategory.Surrogate || c == UnicodeCategory.LineSeparator ||
                    c == UnicodeCategory.ParagraphSeparator || c == UnicodeCategory.OtherNotAssigned) return false;
                if (Char.IsHighSurrogate(text[i])) i++;
            }
            return true;
        }

        internal static Request Read(Stream input) {
            byte[] line = new byte[4096];
            int count = 0;
            for (;;) {
                int n = input.ReadByte();
                if (n < 0) return null;
                if (n == 10) break;
                if (count == line.Length) throw new InvalidDataException();
                line[count++] = (byte)n;
            }
            var utf8 = new UTF8Encoding(false, true);
            utf8.GetCharCount(line, 0, count);
            using (var reader = JsonReaderWriterFactory.CreateJsonReader(line, 0, count, utf8,
                new XmlDictionaryReaderQuotas { MaxDepth = 3, MaxStringContentLength = 1024 }, null)) {
                var root = XElement.Load(reader, LoadOptions.PreserveWhitespace);
                if ((string)root.Attribute("type") != "object" || root.Attributes().Count() != 1 || root.Elements().Count() != 4 ||
                    root.Elements().Any(x => (string)x.Attribute("type") != "string")) throw new InvalidDataException();
                var q = new Request {
                    Id = (string)root.Element("id"), Agent = (string)root.Element("agent"),
                    Color = (string)root.Element("color"), Text = (string)root.Element("text")
                };
                if (!Regex.IsMatch(q.Id ?? "", @"\A[A-Za-z0-9_.:-]{1,64}\z") ||
                    !Regex.IsMatch(q.Agent ?? "", @"\A[A-Za-z0-9_. -]{1,32}\z") ||
                    String.IsNullOrWhiteSpace(q.Agent) ||
                    !Regex.IsMatch(q.Color ?? "", @"\A#[0-9A-Fa-f]{6}\z") ||
                    !Printable(q.Text)) throw new InvalidDataException();
                return q;
            }
        }
    }

    static class Program {
        [DllImport("user32.dll")] static extern short GetAsyncKeyState(int key);
        [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
        static readonly object output = new object();
        static int stopped;
        static EventWaitHandle stopSignal;
        internal static bool Stopped { get { return Volatile.Read(ref stopped) != 0; } }
        internal static bool Pressed(Keys key) { return GetAsyncKeyState((int)key) < 0; }

        // Values are restricted to validated ASCII ids and fixed local messages.
        internal static void Reply(string id, string status, string detail) {
            lock (output) {
                if (Stopped && status != "stopped") return;
                try {
                    Console.WriteLine("{\"id\":\"" + id + "\",\"status\":\"" + status + "\",\"detail\":\"" + detail + "\"}");
                    Console.Out.Flush();
                } catch (IOException) { Environment.Exit(1); }
            }
        }

        internal static void Stop() {
            if (Interlocked.Exchange(ref stopped, 1) != 0) return;
            if (stopSignal!=null) stopSignal.Set();
            // Never let a blocked stdout reader prevent emergency shutdown.
            var watchdog = new Thread(delegate() { Thread.Sleep(150); Environment.Exit(1); });
            watchdog.IsBackground = true;
            watchdog.Start();
            Reply("", "stopped", "session closed");
            Environment.Exit(0);
        }

        static void Listen(OperatorPanel panel) {
            try {
                using (var input = new BufferedStream(Console.OpenStandardInput())) {
                    while (!Stopped) {
                        Request q = Request.Read(input);
                        if (q == null) break;
                        panel.Invoke((Action)(() => panel.Offer(q)));
                    }
                }
            } catch (Exception) { Console.Error.WriteLine("Desktop input closed or invalid."); }
            Stop();
        }

        [STAThread]
        static int Main(string[] args) {
            SetProcessDPIAware();
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            if (args.Length == 1 && args[0] == "--self-test") return SelfTest.Run();
            if (args.Length == 1 && (args[0] == "--scratch" || args[0] == "--fixture"))
                return Scratch.Run(args[0] == "--fixture");
            using (var identity = WindowsIdentity.GetCurrent()) {
                if (args.Length != 0 || !Environment.UserInteractive || !Console.IsInputRedirected ||
                    !Console.IsOutputRedirected || new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator)) {
                    Console.Error.WriteLine("Use the local host as a non-elevated interactive user.");
                    return 2;
                }
            }
            string stopId=Environment.GetEnvironmentVariable("SWARMOS_STOP_ID");
            if(!String.IsNullOrEmpty(stopId)) {
                if(!Regex.IsMatch(stopId,@"\A[0-9a-f]{32}\z")) return 2;
                try {stopSignal=EventWaitHandle.OpenExisting(@"Local\SwarmOS.Stop."+stopId);}
                catch(WaitHandleCannotBeOpenedException) {return 2;}
            }
            Application.ThreadException += delegate { Stop(); };
            var panel = new OperatorPanel();
            panel.Shown += delegate {
                var escape = new Thread(delegate() {
                    while (!Stopped) {
                        if (Pressed(Keys.Escape) || (stopSignal!=null && stopSignal.WaitOne(0))) { Stop(); return; }
                        Thread.Sleep(15);
                    }
                });
                escape.IsBackground = true;
                escape.Start();
                Reply("", "ready", "waiting for operator");
                var input = new Thread(delegate() { Listen(panel); });
                input.IsBackground = true;
                input.Start();
            };
            Application.Run(panel);
            Stop();
            return 0;
        }
    }
}
