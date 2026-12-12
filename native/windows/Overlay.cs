// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace SwarmDesktop {
    sealed class Overlay : Form {
        sealed class Marker {
            internal string Name;
            internal Color Ink;
            internal long Start;
            internal bool Applied;
        }
        readonly List<Marker> markers = new List<Marker>();
        readonly Stopwatch clock = Stopwatch.StartNew();
        readonly Timer pulse = new Timer { Interval = 16 };
        internal int Count { get { return markers.Count; } }

        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams {
            get {
                var p = base.CreateParams;
                // Layered, transparent to input, tool window, never activate.
                p.ExStyle |= 0x00080000 | 0x00000020 | 0x00000080 | 0x08000000;
                return p;
            }
        }

        readonly float scale;
        internal Overlay() {
            AutoScaleMode=AutoScaleMode.None;
            using(var g=Graphics.FromHwnd(IntPtr.Zero)) scale=g.DpiX/96f;
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            TopMost = true;
            DoubleBuffered = true;
            BackColor = TransparencyKey = Color.Fuchsia;
            Font = new Font("Segoe UI", 9, FontStyle.Bold);
            pulse.Tick += delegate {
                Invalidate();
                long now=clock.ElapsedMilliseconds;
                markers.RemoveAll(x=>now-x.Start>(x.Applied?2400:45000));
                if (markers.Count==0) {pulse.Stop();Hide();}
            };
        }

        internal void Mark(Request request, Rectangle target, bool applied=false) {
            Marker item = markers.Find(x => x.Name == request.Agent);
            if (item == null) {
                if (markers.Count == 6) markers.RemoveAt(0);
                item = new Marker { Name = request.Agent };
                markers.Add(item);
            }
            item.Ink = ColorTranslator.FromHtml(request.Color);
            if (item.Ink == TransparencyKey) item.Ink = Color.FromArgb(254, 1, 255);
            item.Start = clock.ElapsedMilliseconds;
            item.Applied=applied;
            var screen = Screen.FromRectangle(target).WorkingArea;
            Size = new Size(Math.Min((int)(465*scale),Math.Max((int)(158*scale),target.Width)),
                Math.Min((int)(145*scale),Math.Max((int)(72*scale),target.Height)));
            Location = new Point(Math.Max(screen.Left, Math.Min(screen.Right - Width, target.Right - Width)),
                Math.Max(screen.Top, Math.Min(screen.Bottom - Height, target.Top)));
            pulse.Start();
            Invalidate();
        }

        internal void ClearMarkers() {
            Hide();
            pulse.Stop();
            markers.Clear();
        }

        protected override void OnPaint(PaintEventArgs e) {
            var g = e.Graphics;
            g.ScaleTransform(scale,scale);
            int widthUnits=(int)(Width/scale),heightUnits=(int)(Height/scale);
            g.SmoothingMode = SmoothingMode.None;
            for (int i = 0; i < markers.Count; i++) {
                Marker m = markers[i];
                long elapsed = clock.ElapsedMilliseconds - m.Start;
                int cols=Math.Max(1,widthUnits/150);
                int x=17+(i%cols)*150, y=20+(i/cols)*56;
                if(y+35>heightUnits)continue;
                double s=SystemInformation.IsMenuAnimationEnabled?Math.Pow(Math.Max(0,1-elapsed/260.0),3):0;
                x+=(int)((widthUnits/2-60-x)*s);y+=(int)((heightUnits/2-22-y)*s);
                using (var ink = new SolidBrush(m.Ink))
                using (var edge = new Pen(m.Ink, 2)) {
                    if (m.Applied && elapsed < 500) {
                        int r = 3 + (int)(elapsed / 33);
                        g.DrawEllipse(edge, x-r, y-r, r*2, r*2);
                    }
                    Point[] cursor = { new Point(x,y), new Point(x+6,y+21), new Point(x+10,y+13), new Point(x+20,y+11) };
                    using(var white=new Pen(Color.White,3))g.DrawPolygon(white,cursor);
                    g.FillPolygon(ink,cursor);
                    string name = m.Name=="minutes"?"Scout 1":m.Name=="register"?"Scout 2":m.Name=="challenge"?"Critic":
                        m.Name=="rows"?"Coder":m.Name=="decision"?"Reviewer":m.Name=="plan"?"Planner":m.Name;
                    if(m.Applied)name+="  ✓";
                    int width = Math.Min(112, (int)(TextRenderer.MeasureText(name, Font).Width/scale) + 12);
                    var box = new Rectangle(x+13,y+15,width,23);
                    using(var tag=new GraphicsPath()) {
                        tag.AddArc(box.Left,box.Top,5,5,180,90);
                        tag.AddArc(box.Right-10,box.Top,10,10,270,90);
                        tag.AddArc(box.Right-10,box.Bottom-10,10,10,0,90);
                        tag.AddArc(box.Left,box.Bottom-10,10,10,90,90);
                        tag.CloseFigure();g.FillPath(ink,tag);
                    }
                    var pixels=new Rectangle((int)(box.X*scale),(int)(box.Y*scale),(int)(box.Width*scale),(int)(box.Height*scale));
                    g.ResetTransform();
                    TextRenderer.DrawText(g, name, Font, pixels, m.Ink.GetBrightness()>.63?Color.Black:Color.White,
                        TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
                    g.ScaleTransform(scale,scale);
                }
            }
        }
        protected override void Dispose(bool disposing) {
            if (disposing) pulse.Dispose();
            base.Dispose(disposing);
        }
    }
}
