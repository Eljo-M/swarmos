// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading.Tasks;

namespace SwarmOS {
    // The job also retires descendants if the launcher terminates abnormally.
    sealed class LocalServices : IDisposable {
        [StructLayout(LayoutKind.Sequential)]
        struct Limits {
            public long processTime, jobTime;
            public uint flags;
            public UIntPtr workingMin, workingMax;
            public uint active;
            public UIntPtr affinity;
            public uint priority, scheduling;
            public ulong read, write, other, bytesRead, bytesWritten, bytesOther;
            public UIntPtr processMemory, jobMemory, peakProcess, peakJob;
        }
        [DllImport("kernel32.dll")] static extern IntPtr CreateJobObject(IntPtr attrs, string name);
        [DllImport("kernel32.dll")] static extern bool SetInformationJobObject(IntPtr job, int info, ref Limits limits, int size);
        [DllImport("kernel32.dll")] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
        [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);

        internal static readonly string Root = AppDomain.CurrentDomain.BaseDirectory;
        internal static readonly string Models = Path.Combine(Root, "models");
        internal static readonly string Runtime = Path.Combine(Root, "runtime", "llama-server.exe");
        IntPtr job;
        readonly string stopId = Guid.NewGuid().ToString("N");
        readonly System.Threading.EventWaitHandle stopSignal;
        internal bool EditorStopped { get { return stopSignal.WaitOne(0); } }
        internal void StopEditor() { stopSignal.Set(); }
        Process daemon, server;
        internal string Code { get; private set; }
        internal string Page { get; private set; }
        internal bool Running { get { return daemon != null && !daemon.HasExited; } }
        internal bool Serving { get { return server != null && !server.HasExited; } }

        internal LocalServices() {
            stopSignal = new System.Threading.EventWaitHandle(false,System.Threading.EventResetMode.ManualReset,
                @"Local\SwarmOS.Stop."+stopId);
            var limits = new Limits { flags = 0x2000 }; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            job = CreateJobObject(IntPtr.Zero, null);
            if (job == IntPtr.Zero || !SetInformationJobObject(job, 9, ref limits, Marshal.SizeOf(limits))) {
                if (job != IntPtr.Zero) CloseHandle(job);
                throw new InvalidOperationException();
            }
        }

        Process Start(string file, string args, bool desktop) {
            var info = new ProcessStartInfo(file, args) {
                WorkingDirectory = Root, UseShellExecute = false, CreateNoWindow = true,
                RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true
            };
            info.EnvironmentVariables.Remove("SWARMOS_TOKEN");
            if (desktop) {
                info.EnvironmentVariables["SWARMOS_DESKTOP_STDIN"] = "1";
                info.EnvironmentVariables["SWARMOS_STOP_ID"] = stopId;
            }
            var process = Process.Start(info);
            try {
                if (!AssignProcessToJobObject(job, process.Handle)) throw new InvalidOperationException();
                process.BeginOutputReadLine();
                if (!desktop) process.BeginErrorReadLine();
                return process;
            } catch {
                Terminate(process);
                throw;
            }
        }

        internal async Task StartDesktop(bool native) {
            string args = "-desktop -listen 127.0.0.1:0 -web index.html";
            if (native) args += " -native-bridge \"" + Path.Combine(Root, "SwarmDesktop.exe") + "\"";
            daemon = Start(Path.Combine(Root, "swarmd.exe"), args, true);
            var ready = new TaskCompletionSource<bool>();
            daemon.ErrorDataReceived += (sender, e) => {
                if (e.Data == null) { ready.TrySetResult(false); return; }
                if (ready.Task.IsCompleted) return;
                var key = Regex.Match(e.Data, @"^Private desktop code \(enter locally, do not share\): ([0-9a-f]{32})$");
                if (key.Success) Code = key.Groups[1].Value;
                var page = Regex.Match(e.Data, @"^swarmd listening at (http://127\.0\.0\.1:[1-9][0-9]{0,4}/) \(controls enabled: false\)$");
                if (page.Success && Code != null) {
                    Page = page.Groups[1].Value;
                    ready.TrySetResult(true);
                }
            };
            daemon.BeginErrorReadLine();
            if (await Task.WhenAny(ready.Task, Task.Delay(15000)) != ready.Task || !await ready.Task || !Running)
                throw new InvalidOperationException();
        }

        internal static string DefaultModel() {
            if (!File.Exists(Runtime) || !Directory.Exists(Models)) return null;
            return Directory.EnumerateFiles(Models, "*.gguf").Where(IsModel)
                .OrderBy(x => x, StringComparer.OrdinalIgnoreCase).FirstOrDefault();
        }
        internal static bool IsModel(string path) {
            return path != null && Path.IsPathRooted(path) && !path.StartsWith(@"\\") &&
                String.Equals(Path.GetExtension(path), ".gguf", StringComparison.OrdinalIgnoreCase) &&
                path.IndexOfAny(Path.GetInvalidPathChars()) < 0 && File.Exists(path);
        }

        internal async Task<string> LoadModel(string path,bool compact) {
            if (!IsModel(path) || !File.Exists(Runtime)) return "";
            var listener = new TcpListener(IPAddress.Loopback, 0);
            int port;
            try {
                listener.Start();
                port = ((IPEndPoint)listener.LocalEndpoint).Port;
            } finally { listener.Stop(); }
            StopModel();
            server = Start(Runtime, "--host 127.0.0.1 --port " + port +
                (compact ? " -a local -c 8192 -np 1 -ngl 0 --threads 3" : " -a local -c 16384 -np 2 -ngl 0 --threads 4") +
                " --temp 0 --seed 73 -m \"" + path + "\"", false);
            string origin = "http://127.0.0.1:" + port;
            Stopwatch timer = Stopwatch.StartNew();
            while (Serving && timer.Elapsed.TotalSeconds < 120) {
                if (await Task.Run(() => Healthy(origin)) && Serving) return origin;
                await Task.Delay(300);
            }
            StopModel();
            return "";
        }

        static bool Healthy(string origin) {
            var probe = (HttpWebRequest)WebRequest.Create(origin + "/health");
            probe.AllowAutoRedirect = false;
            probe.Proxy = null;
            probe.Timeout = 1000;
            try {
                using (var result = (HttpWebResponse)probe.GetResponse())
                    return result.StatusCode == HttpStatusCode.OK;
            } catch (WebException err) {
                if (err.Response != null) err.Response.Close();
                return false;
            }
        }

        static void Terminate(Process process) {
            if (process == null) return;
            try {
                if (!process.HasExited) process.Kill();
                process.WaitForExit(1500);
            } catch (InvalidOperationException) { }
            finally { process.Dispose(); }
        }
        void StopModel() {
            var old = server;
            server = null;
            Terminate(old);
        }
        public void Dispose() {
            try {
                if (daemon != null) {
                    daemon.StandardInput.Close();
                    daemon.WaitForExit(2000);
                    daemon.Dispose();
                    daemon = null;
                }
            } finally {
                if (job != IntPtr.Zero) CloseHandle(job);
                job = IntPtr.Zero;
                stopSignal.Dispose();
                if (server != null) server.Dispose();
                server = null;
            }
        }
    }
}
