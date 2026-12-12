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
        }
        readonly List<Marker> markers = new List<Marker>();
        readonly Stopwatch clock = Stopwatch.StartNew();
        readonly Timer pulse = new Timer { Interval = 33 };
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

        internal Overlay() {
            FormBorderStyle = FormBorderStyle.None;
            ShowInTaskbar = false;
            StartPosition = FormStartPosition.Manual;
            TopMost = true;
            DoubleBuffered = true;
            BackColor = TransparencyKey = Color.Fuchsia;
            Font = new Font("Segoe UI", 10, FontStyle.Bold);
            pulse.Tick += delegate {
                Invalidate();
                if (!markers.Exists(x => clock.ElapsedMilliseconds - x.Start < 700)) pulse.Stop();
            };
        }

        internal void Mark(Request request, Rectangle target) {
            Marker item = markers.Find(x => x.Name == request.Agent);
            if (item == null) {
                if (markers.Count == 6) markers.RemoveAt(0);
                item = new Marker { Name = request.Agent };
                markers.Add(item);
            }
            item.Ink = ColorTranslator.FromHtml(request.Color);
            if (item.Ink == TransparencyKey) item.Ink = Color.FromArgb(254, 1, 255);
            item.Start = clock.ElapsedMilliseconds;
            var screen = Screen.FromRectangle(target).WorkingArea;
            Size = new Size(314, 46 * markers.Count + 16);
            Location = new Point(Math.Max(screen.Left, Math.Min(screen.Right - Width, target.Right - Width)),
                Math.Max(screen.Top, Math.Min(screen.Bottom - Height, target.Top + 12)));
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
            g.SmoothingMode = SmoothingMode.None;
            for (int i = 0; i < markers.Count; i++) {
                Marker m = markers[i];
                int x = 24 + 6 * (i % 3), y = 22 + 46 * i;
                using (var ink = new SolidBrush(m.Ink))
                using (var edge = new Pen(m.Ink, 2)) {
                    long elapsed = clock.ElapsedMilliseconds - m.Start;
                    if (elapsed < 700) {
                        int r = 4 + (int)(elapsed / 40);
                        g.DrawEllipse(edge, x-r, y-r, r*2, r*2);
                    }
                    Point[] cursor = { new Point(x,y), new Point(x+3,y+22), new Point(x+9,y+15),
                        new Point(x+15,y+25), new Point(x+19,y+22), new Point(x+13,y+13), new Point(x+22,y+12) };
                    g.FillPolygon(ink, cursor);
                    g.DrawPolygon(Pens.White, cursor);
                    int width = Math.Min(240, TextRenderer.MeasureText(m.Name, Font).Width + 24);
                    var box = new Rectangle(63, y-6, width, 28);
                    g.FillRectangle(Brushes.Black, box);
                    g.FillRectangle(ink, box.X, box.Y, 6, box.Height);
                    TextRenderer.DrawText(g, m.Name, Font, box, Color.White,
                        TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis);
                }
            }
        }
        protected override void Dispose(bool disposing) {
            if (disposing) pulse.Dispose();
            base.Dispose(disposing);
        }
    }
}
