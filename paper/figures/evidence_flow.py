# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Draw the two separate checks in controlplane/internal/router/showcase/demo.go."""

from pathlib import Path

import matplotlib as mpl

mpl.use("Agg")
from matplotlib import pyplot as plt
from matplotlib.patches import Circle, Polygon, Rectangle, RegularPolygon


HERE = Path(__file__).resolve().parent
INK, BODY, RULE = "#18334c", "#334f64", "#b8cbd2"
TEAL, AMBER = "#00695f", "#944305"


def render():
    width, height = 460, 174
    fig = plt.figure(figsize=(width / 72, height / 72))
    ax = fig.add_axes([0, 0, 1, 1], xlim=(0, width), ylim=(height, 0))
    ax.set_axis_off()

    def label(x, y, text, size, color=INK, bold=False):
        ax.text(x, y, text, fontsize=size, weight="bold" if bold else "normal",
                va="center", color=color)

    def line(xs, ys, color=RULE, weight=.75):
        ax.plot(xs, ys, linewidth=weight, color=color, solid_capstyle="round",
                solid_joinstyle="round")

    def arrow(x, y):
        line([x - 11, x + 6], [y, y], BODY, 1.1)
        ax.add_patch(Polygon([(x + 5, y - 3), (x + 11, y), (x + 5, y + 3)],
                             fc=BODY, ec="none", zorder=3))

    def block(x, y, title, first, second):
        label(x, y - 15, title, 9.8, bold=True)
        label(x, y + 2, first, 8.9, BODY)
        label(x, y + 15, second, 8.9, BODY)

    for x, title in [(5, "GO  /  REQUEST"), (165, "C++  /  KERNEL"), (329, "GO  /  DECISION")]:
        label(x, 10, title, 8.3, bold=True)
    line([1, 459], [23, 23], INK, 1.15)
    line([1, 459], [98, 98])
    line([1, 459], [173, 173], INK, 1.15)
    for x in (143, 307):
        for start, end in ((29, 49), (71, 92), (104, 124), (146, 167)):
            line([x, x], [start, end])
        for y in (60, 135):
            arrow(x, y)

    block(5, 60, "Proposed export", "Untrusted instruction", "plus a secret credential")
    block(165, 60, "Information flow", "Target is delegated", "Joined label is untrusted")
    block(5, 135, "Local assertion", "Test 6 × 7 = 42", "Supply seed and time")
    block(165, 135, "Signed execution", "Jail reports exit code 0", "Sign the transcript digest")

    for y, color, tint, title, first, second in [
        (60, AMBER, "#fff4e5", "Export denied", "Integrity check fails", "No network request"),
        (135, TEAL, "#eaf6f3", "Receipt verified", "Check exit code, kind", "and Ed25519 signature"),
    ]:
        ax.add_patch(Rectangle((323, y - 30), 136, 60, fc=tint, ec="none"))
        line([323, 323], [y - 29, y + 29], color, 1.8)
        label(350, y - 15, title, 9.8, color, True)
        label(333, y + 2, first, 8.9, BODY)
        label(333, y + 15, second, 8.9, BODY)
    ax.add_patch(RegularPolygon((339, 45), 8, radius=6.4, orientation=.3927, fc=AMBER))
    line([336.3, 341.7], [45, 45], "white", 1.45)
    ax.add_patch(Circle((339, 120), 6.1, fc=TEAL))
    line([336, 338.3, 342.2], [120, 122.2, 117.8], "white", 1.35)
    meta = {"Title": "Egress and execution checks", "Author": "Eljo Mustafaj"}
    fig.savefig(HERE / "evidence_flow.pdf",
                metadata={**meta, "CreationDate": None, "ModDate": None})
    fig.savefig(HERE / "evidence_flow.png", dpi=360, metadata=meta)
    plt.close(fig)


if __name__ == "__main__":
    with mpl.rc_context({"font.family": "DejaVu Sans", "pdf.fonttype": 42,
                         "pdf.use14corefonts": False, "savefig.facecolor": "white"}):
        render()
