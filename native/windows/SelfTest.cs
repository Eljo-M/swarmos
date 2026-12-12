// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Drawing;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Automation;
using System.Windows.Forms;

namespace SwarmDesktop {
    static class SelfTest {
        static void Check(bool ok) {
            if (!ok) throw new InvalidOperationException("Unexpected self-test result.");
        }

        static Request Parse(string text) {
            return Request.Read(new MemoryStream(Encoding.UTF8.GetBytes(text + "\n")));
        }

        static void Reject(Action bad) {
            try { bad(); }
            catch (InvalidOperationException) { return; }
            catch (InvalidDataException) { return; }
            throw new Exception("Operation should have been denied.");
        }

        internal static int Run() {
            using(var panel=new OperatorPanel()) {
                foreach(Control c in panel.Controls) {
                    if(c is Button || c is Label) {
                        var size=TextRenderer.MeasureText(c.Text,c.Font);
                        Check(size.Width+(c is Button?8:0)<=c.Width && size.Height<=c.Height);
                    }
                }
            }
            const string json = "{\"id\":\"42\",\"agent\":\"rows\",\"color\":\"#99EE66\",\"text\":\"ok\"}";
            var request = Parse(json);
            Reject(() => Parse(json.Replace("ok","\\n")));
            Reject(() => Parse(json.Replace("ok",new string('x',257))));
            Reject(() => Parse(json.Replace("rows","a/b")));
            Reject(() => Parse(json.Replace("#99EE66","green")));
            Reject(() => Parse(json.Replace("\"text\"","\"agent\"")));
            using (var markers = new Overlay()) {
                markers.Mark(request,new Rectangle(0,0,320,240));
                markers.Mark(Parse(json.Replace("rows","columns")),new Rectangle(0,0,320,240));
                Check(markers.Count==2);
                using (var image = new Bitmap(markers.Width,markers.Height))
                    markers.DrawToBitmap(image,markers.ClientRectangle);
                markers.ClearMarkers();
                Check(markers.Count==0);
            }
            try {
                using (var session = new ScratchSession(true)) {
                    var run = Task.Run(() => {
                        var field = AutomationElement.FromHandle(session.Editor);
                        Reject(() => new Target(field, null, true));
                        var target = new Target(field, session, true);
                        target.Arm();
                        Reject(() => target.Append("stopped", () => true));
                        target.Append(request.Text, () => false);
                        var readback = (ValuePattern)field.GetCurrentPattern(ValuePattern.Pattern);
                        Check(readback.Current.Value == "originalok");
                        var second = new Target(field, session, true);
                        second.Arm();
                        second.Append("other", () => false);
                        Reject(() => target.Append("later", () => false));
                        Check(readback.Current.Value == "originalokother");
                    });
                    if (!run.Wait(10000)) throw new TimeoutException();
                }
                Console.WriteLine("PASS: protocol, overlay, cross-process UIA append, cancellation and stale target rejection");
                return 0;
            } catch (Exception err) {
                Console.Error.WriteLine(err);
                return 1;
            }
        }
    }
}
