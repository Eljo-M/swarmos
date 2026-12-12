// SPDX-License-Identifier: MIT
using System;
using System.IO;
using System.Linq;
using System.Threading;
using System.Threading.Tasks;
namespace SwarmOS {
    static class HandoffTest {
        static void Require(bool ok) { if (!ok) throw new Exception("Handoff invariant failed"); }
        static void Reject<T>(Action run) where T:Exception {
            try { run(); } catch(T) {return;}
            throw new Exception("Did not reject "+typeof(T).Name);
        }
        static Handoff Plan(string[] files) {
            var j=new Handoff(files,delegate {});
            j.Inspect().GetAwaiter().GetResult();
            return j;
        }
        static void Main(string[] args) {
            string root=Path.Combine(Path.GetFullPath(args[0]),Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(root);
            var files=new[]{"Launch.txt","Budget.txt","Review.md","Hours.csv"}.Select(n=>Path.Combine(root,n)).ToArray();
            foreach (var path in files) File.WriteAllText(path,Path.GetFileName(path));
            File.WriteAllText(files[3],"Task,Hours\r\n\"Launch, v2\",2.5\r\nBudget,1.0\r\nReview,3.0\r\n");
            using(var barrier=new Barrier(2)) {
                var j=new Handoff(files,(role,detail)=>{
                    if(detail.StartsWith("Checking note") || detail=="Reading hours")
                        Require(barrier.SignalAndWait(TimeSpan.FromSeconds(10)));
                });
                j.Inspect().GetAwaiter().GetResult();
                Require(!Directory.Exists(j.Destination) && j.Hours=="6.5" && j.Rows==3);
                string baseline=j.Digest;
                Reject<InvalidDataException>(()=>j.Attach("bad\u202e"));
                j.Attach("Line one\nLine two");
                Require(j.Summary.EndsWith("> Line one\r\n> Line two\r\n") && j.Digest!=baseline);
                j.Attach("");Require(j.Digest==baseline);
                j.Attach("Check these inputs");
                j.Commit();
                Reject<InvalidDataException>(()=>j.Attach("late"));
                Require(File.ReadAllText(j.Report)==j.Summary && Directory.GetFiles(Path.Combine(j.Destination,"Notes")).Length==3);
                Reject<InvalidOperationException>(j.Commit);
                File.AppendAllText(j.Report,"changed");Reject<InvalidDataException>(()=>j.Open(false));
            }
            var stale=Plan(files);File.AppendAllText(files[1],"edit");
            Reject<InvalidDataException>(stale.Commit);Require(!Directory.Exists(stale.Destination));
            var collision=Plan(files);Directory.CreateDirectory(collision.Destination);
            Reject<IOException>(collision.Commit);Require(!Directory.EnumerateFileSystemEntries(collision.Destination).Any());
            var paused=Plan(files);paused.Gate.Reset();
            var t=Task.Run(()=>Reject<OperationCanceledException>(paused.Commit));Thread.Sleep(100);
            Require(!Directory.Exists(paused.Destination));paused.Stop.Cancel();Require(t.Wait(2000));
            var csv=Plan(new[]{files[3]});csv.Commit();Require(File.Exists(csv.Report));
            var notes=Plan(files.Take(2).ToArray());notes.Commit();Require(notes.Hours==null);
            Reject<InvalidDataException>(()=>Plan(new[]{files[1],files[1]}));
            Reject<InvalidDataException>(()=>Plan(new[]{Path.Combine(root,"wrong.exe")}));
            foreach(var text in new[]{"Task,Hours\nA,-2","Task,Hours\nA,1.2,B","Task,Hours\n","Task,Hours\nA,=123","bad,head\nA,0"}) {
                File.WriteAllText(files[3],text);
                Reject<InvalidDataException>(()=>Plan(files));
            }
            Console.WriteLine("PASS parallel workers, 6.5 h, copies, replay, tamper, conflict, stale approval, cancellation, single types, malformed inputs");
        }
    }
}
