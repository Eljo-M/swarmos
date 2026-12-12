// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj and Frensis
using System;
using System.IO;
using System.Text;
using System.Globalization;
using System.Linq;
using System.Collections.Generic;
using System.Threading;
using System.Threading.Tasks;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using Microsoft.Win32.SafeHandles;
using Microsoft.VisualBasic.FileIO;

namespace SwarmOS {
    // Paths originate in the system picker. Neither the renderer nor a model can supply them.
    sealed class Handoff {
        internal sealed class Input {
            internal string Path, Hash;
            internal int Length;
            internal bool Csv;
            internal string Name { get { return System.IO.Path.GetFileName(Path); } }
        }

        // Pin each local ancestor against rename and reject junctions, symlinks and cloud placeholders.
        sealed class Pins : IDisposable {
            [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
            static extern SafeFileHandle CreateFile(string path, uint access, uint share, IntPtr attr,
                uint action, uint flags, IntPtr template);
            readonly Dictionary<string,SafeFileHandle> handles = new Dictionary<string,SafeFileHandle>(StringComparer.Ordinal);
            internal void Add(string path) {
                if (handles.ContainsKey(path)) return;
                var parent = Directory.GetParent(path);
                if (parent != null) Add(parent.FullName);
                if (path.StartsWith(@"\\") || new DriveInfo(Path.GetPathRoot(path)).DriveType != DriveType.Fixed)
                    throw new InvalidDataException("Select a local fixed drive.");
                var handle = CreateFile(path, 0, 3, IntPtr.Zero, 3, 0x02200000, IntPtr.Zero);
                handles.Add(path,handle);
                if (handle.IsInvalid || (File.GetAttributes(path) & (FileAttributes.Directory|FileAttributes.ReparsePoint)) != FileAttributes.Directory)
                    throw new InvalidDataException("Select a local folder without links or cloud placeholders.");
            }
            public void Dispose() { foreach (var h in handles.Values) h.Dispose(); }
        }
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern bool CreateDirectory(string path, IntPtr attrs);
        static readonly CultureInfo Invariant = CultureInfo.InvariantCulture;
        static readonly UTF8Encoding Utf8 = new UTF8Encoding(false,true);
        internal readonly Input[] Files;
        internal readonly string Source, Id, Destination;
        internal string Summary { get; private set; }
        string original;
        internal string Digest { get; private set; }
        internal string Hours { get; private set; }
        internal int Rows { get; private set; }
        internal bool Created { get; private set; }
        internal string Report { get { return Path.Combine(Destination, "Summary.txt"); } }
        int used;
        public readonly ManualResetEventSlim Gate = new ManualResetEventSlim(true);
        public readonly CancellationTokenSource Stop = new CancellationTokenSource();
        readonly Action<string,string> progress;
        readonly string[] forbidden = {"CON","AUX","NUL","PRN","CONIN$","CONOUT$","CLOCK$"};

        internal Handoff(string[] paths,Action<string,string> progress) {
            if (paths.Length<1 || paths.Length>64) throw new InvalidDataException("Choose between 1 and 64 files.");
            this.progress=progress;
            Files=paths.Select(p=>{
                var name=Path.GetFileName(p);
                var stem=name.Split('.')[0].TrimEnd().ToUpperInvariant();
                string ext=Path.GetExtension(name).ToLowerInvariant();
                if (p.Length>190 || p.Length<4 || p[1]!=':' || p[2]!='\\' || p!=Path.GetFullPath(p)
                    || p.IndexOf(':',2)>=0 || p.Any(c=>Char.IsControl(c) || Char.GetUnicodeCategory(c)==UnicodeCategory.Format)
                    || forbidden.Contains(stem) || stem.StartsWith("COM") && stem.Length==4 || stem.StartsWith("LPT") && stem.Length==4
                    || !(ext==".txt" || ext==".md" || ext==".csv"))
                    throw new InvalidDataException("Use local .txt, .md or .csv files with short, unambiguous paths.");
                return new Input { Path=p,Csv=ext==".csv" };
            }).OrderBy(f=>f.Name,StringComparer.OrdinalIgnoreCase).ToArray();
            Source=Path.GetDirectoryName(Files[0].Path);
            if (Files.Any(f=>Path.GetDirectoryName(f.Path)!=Source) || Files.Count(f=>f.Csv)>1 ||
                Files.Select(f=>f.Name).Distinct(StringComparer.OrdinalIgnoreCase).Count()!=Files.Length)
                throw new InvalidDataException("Select files from one folder and at most one hours CSV.");
            Id=Guid.NewGuid().ToString("N").Substring(0,10);
            Destination=Path.Combine(Source,"Handoff-"+Id);
        }
        static string Hash(byte[] data) {
            using(var sha=SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","").ToLowerInvariant();
        }
        void Check() { Gate.Wait(Stop.Token); Stop.Token.ThrowIfCancellationRequested(); }
        static byte[] Read(string path) {
            if ((File.GetAttributes(path)&(FileAttributes.Directory|FileAttributes.ReparsePoint|FileAttributes.Offline))!=0)
                throw new InvalidDataException("Only regular local files are supported.");
            using (var s=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read)) {
                if (s.Length>1024*1024) throw new InvalidDataException("Each file must be at most 1 MiB.");
                var b=new byte[(int)s.Length];
                int n=0;
                while(n<b.Length) {
                    int count=s.Read(b,n,b.Length-n);
                    if(count==0) throw new EndOfStreamException();
                    n+=count;
                }
                return b;
            }
        }
        void Analyze(Input file,byte[] bytes) {
            file.Length=bytes.Length; file.Hash=Hash(bytes);
            if (!file.Csv) return;
            decimal total=0;
            using (var reader=new TextFieldParser(new StringReader(Utf8.GetString(bytes).TrimStart('\uFEFF')))) {
                reader.SetDelimiters(",");
                reader.HasFieldsEnclosedInQuotes=true;
                var header=reader.ReadFields();
                if (header==null || header.Length!=2 || !header[0].Equals("task",StringComparison.OrdinalIgnoreCase)
                    || !header[1].Equals("hours",StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("CSV header must be Task,Hours.");
                while (!reader.EndOfData) {
                    Check();
                    var line=reader.ReadFields();
                    decimal hours;
                    if (line.Length!=2 || String.IsNullOrWhiteSpace(line[0]) || ++Rows>10000 ||
                        !System.Text.RegularExpressions.Regex.IsMatch(line[1],@"^[0-9]{1,7}(\.[0-9]{1,4})?$") ||
                        !Decimal.TryParse(line[1],NumberStyles.AllowDecimalPoint,Invariant,out hours))
                        throw new InvalidDataException("Check CSV rows. Use task names and nonnegative decimal hours, up to 10,000 rows.");
                    total+=hours;
                }
                if (Rows==0) throw new InvalidDataException("The CSV needs at least one row.");
            }
            Hours=total.ToString("0.####",Invariant);
        }

        internal async Task Inspect() {
            using (var pins=new Pins()) {
                pins.Add(Source);
                var csv=Files.FirstOrDefault(f=>f.Csv);
                var notes=Task.Run(()=>{
                    progress("Organizer","Checking note files");
                    foreach(var file in Files.Where(f=>!f.Csv)) {Check();Analyze(file,Read(file.Path));}
                    progress("Organizer","Note inventory ready");
                });
                var sums=Task.Run(()=>{
                    progress("Analyst",csv==null?"Checking file types":"Reading hours");
                    Check();
                    if (csv!=null) Analyze(csv,Read(csv.Path));
                    progress("Analyst",csv==null?"No hours sheet":Hours+" hours in "+Rows+" rows");
                });
                await Task.WhenAll(notes,sums).ConfigureAwait(false);
                Check();
                progress("Writer","Preparing report");
                var text=new StringBuilder("PROJECT HANDOFF\r\nRun "+Id+"\r\n\r\n");
                if(csv!=null) text.Append("Hours total: "+Hours+"\r\nRows: "+Rows+"\r\nSource: "+csv.Name+"\r\n\r\n");
                text.Append("Notes copied: "+Files.Count(f=>!f.Csv)+"\r\n\r\nSource files / SHA-256\r\n");
                foreach(var f in Files) text.Append(f.Name+"\r\n"+f.Hash+"\r\n");
                Summary=original=text.ToString();
                Digest=Hash(Utf8.GetBytes(Summary));
                progress("Writer","Ready for review");
            }
        }
        // An optional user-selected draft is inert text. It cannot influence totals or paths.
        internal void Attach(string text) {
            if (original==null || used!=0 || text.Length>2048 || text.Any(c=>
                (Char.IsControl(c) && c!='\n' && c!='\r' && c!='\t') || Char.GetUnicodeCategory(c)==UnicodeCategory.Format))
                throw new InvalidDataException("Choose a shorter plain-text draft without control characters.");
            Summary=original;
            if (!String.IsNullOrWhiteSpace(text)) Summary+="\r\nUnverified local model draft\r\n"+
                String.Join("\r\n",text.Replace("\r\n","\n").Replace('\r','\n').Split('\n').Select(s=>"> "+s))+"\r\n";
            Digest=Hash(Utf8.GetBytes(Summary));
        }
        void NewFolder(string path,Pins pins) {
            Check();
            if (!CreateDirectory(path,IntPtr.Zero)) throw new IOException("Cannot create an exclusive output directory.");
            Created=true;
            pins.Add(path);
        }
        void Write(string path,byte[] data) {
            Check();
            using(var s=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)) {
                s.Write(data,0,data.Length);
                s.Flush(true);
            }
        }
        internal void Commit() {
            if (Summary==null || Interlocked.Exchange(ref used,1)!=0) throw new InvalidOperationException();
            using (var pins=new Pins()) {
                pins.Add(Source);
                progress("Reviewer","Rechecking original files");
                foreach(var f in Files) {
                    Check();
                    if (Hash(Read(f.Path))!=f.Hash) throw new InvalidDataException("An input changed. Select your files again.");
                }
                NewFolder(Destination,pins);
                string notes=Path.Combine(Destination,"Notes");
                if(Files.Any(f=>!f.Csv)) NewFolder(notes,pins);
                foreach(var f in Files.Where(f=>!f.Csv)) {
                    Check();
                    var data=Read(f.Path);
                    if(Hash(data)!=f.Hash) throw new InvalidDataException("A note changed during the run.");
                    Write(Path.Combine(notes,f.Name),data);
                    progress("Organizer","Copied "+f.Name);
                }
                Write(Report,Utf8.GetBytes(Summary));
                progress("Writer","Saved Summary.txt");
                Verify(pins);
                Check();
                progress("Reviewer","Source and output hashes match");
            }
        }
        void Verify(Pins pins) {
            pins.Add(Destination);
            foreach(var f in Files) {
                Check();
                if(Hash(Read(f.Path))!=f.Hash) throw new InvalidDataException("Source verification failed.");
                if(!f.Csv) {
                    string path=Path.Combine(Destination,"Notes");
                    pins.Add(path);
                    if(Hash(Read(Path.Combine(path,f.Name)))!=f.Hash) throw new InvalidDataException("Copy verification failed.");
                }
            }
            if (Hash(Read(Report))!=Digest) throw new InvalidDataException("Report verification failed.");
        }
        internal void Open(bool folder) {
            using(var pins=new Pins()) {
                Verify(pins);
                var exe=folder?Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"explorer.exe")
                    :Path.Combine(Environment.SystemDirectory,"notepad.exe");
                using(var process=System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo {
                    FileName=exe,Arguments="\""+(folder?Destination:Report)+"\"",UseShellExecute=false,
                    WorkingDirectory=Environment.SystemDirectory
                })) {}
            }
        }
    }
}
