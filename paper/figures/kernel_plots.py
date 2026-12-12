# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Render the kernel paper figures from checked Release measurements.

Run python3 paper/figures/kernel_plots.py with Matplotlib installed.
"""

import json
from pathlib import Path
import subprocess
import sys

import matplotlib as mpl

mpl.use("Agg")
from matplotlib import pyplot as plt
from matplotlib.colors import LinearSegmentedColormap
from matplotlib.ticker import FuncFormatter, NullLocator, PercentFormatter


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
REPORT = ROOT / "results/kernel_benchmarks.json"
INK, BLUE, RUST, TEAL = "#15293b", "#184f89", "#ad480e", "#006c70"
GRAY, GRID = "#42586a", "#d8e1e7"
STYLE = {
    "font.family": "DejaVu Sans", "font.size": 8.5, "text.color": INK,
    "axes.labelcolor": INK, "axes.edgecolor": GRAY, "axes.linewidth": 0.6,
    "axes.spines.top": False, "axes.spines.right": False, "axes.axisbelow": True,
    "axes.titleweight": "bold", "axes.titlesize": 9.5, "axes.titlepad": 8,
    "xtick.color": GRAY, "ytick.color": GRAY, "xtick.major.size": 2.5,
    "ytick.major.size": 2.5, "grid.color": GRID, "grid.linewidth": 0.55,
    "legend.frameon": False, "legend.fontsize": 8, "lines.linewidth": 1.6,
    "pdf.fonttype": 42, "pdf.use14corefonts": False, "savefig.facecolor": "white",
}


def save(fig, name):
    meta = {"Title": name.replace("_", " ").title(), "Author": "Eljo Mustafaj"}
    fig.savefig(HERE / f"{name}.pdf",
                metadata={**meta, "CreationDate": None, "ModDate": None})
    fig.savefig(HERE / f"{name}.png", dpi=400, metadata=meta)
    plt.close(fig)


def latency(data):
    # The log contains nearest ranks on a percentile grid. Do not invent
    # raw samples between knots or interpolate across the sparse last bin.
    fig, (ipc, vm) = plt.subplots(1, 2, figsize=(6.4, 2.76), sharey=True)
    fig.subplots_adjust(left=.125, right=.975, bottom=.32, top=.85, wspace=.14)
    ipc.set_title("(a)  IPC messages", loc="left")
    vm.set_title("(b)  Policy VM", loc="left")
    ipc.set_ylabel("Cumulative share")
    for ax in (ipc, vm):
        ax.set_ylim(0, 101)
        ax.set_yticks([0, 25, 50, 75, 99])
        ax.yaxis.set_major_formatter(PercentFormatter(100, decimals=0))
        ax.grid(axis="y")
    ipc.set_xscale("log")
    maxima = []
    for ring, color, style in [("spsc", BLUE, "-"), ("mpsc", RUST, "--")]:
        q = data["ipc"][ring]["cdf"]["percentile_ns"]
        ipc.plot(q[:-1], range(100), color=color, linestyle=style, label=ring.upper())
        maxima.append(f"{ring.upper()} {q[-1] / 1000:.2f}")
    ipc.legend(loc="upper left")
    ipc.xaxis.set_major_formatter(FuncFormatter(lambda x, _: f"{x:,.0f}"))
    ipc.set_xlabel("Message latency (ns, log scale)")
    q = data["policy_vm"]["cdf"]["percentile_ns"]
    width = data["policy_vm"]["cdf_batch_size"]
    vm.plot(q[:-1], range(100), color=TEAL)
    vm.set_xlabel("Mean latency (ns per request)")
    vm.text(.05, .93, f"{width} requests\nper batch", transform=vm.transAxes,
            color=GRAY, ha="left", va="top", fontsize=8)
    for ax, text in [(ipc, "Max (µs)   " + "   ".join(maxima)), (vm, f"Max   {q[-1]:.2f} ns per request")]:
        ax.text(.5, -.47, text, ha="center", va="center", color=GRAY,
                fontsize=7.5, transform=ax.transAxes)
    save(fig, "latency_cdf")


def speedup(data):
    rows = data["async_prefetch"]["latencies"]
    x = range(len(rows))
    fig, (fg, total) = plt.subplots(1, 2, figsize=(6.4, 2.54))
    fig.subplots_adjust(left=.134, right=.98, bottom=.23, top=.83, wspace=.29)
    fg.set_title("(a)  Foreground requests", loc="left")
    total.set_title("(b)  Whole workload", loc="left")
    for ax in (fg, total):
        ax.set_xticks(x, [r["latency_ms"] for r in rows])
        ax.set_xlim(-.5, len(rows) - .5)
        ax.set_xlabel("Simulated tool delay (ms)")
        ax.grid(axis="y")
    fg.set_yscale("log")
    fg.yaxis.set_minor_locator(NullLocator())
    fg.yaxis.set_major_formatter(FuncFormatter(lambda t, _: f"{t:,.0f}×"))
    fg.set_ylabel("Speedup (log scale)")
    for key, color, marker, style in [("p50", BLUE, "o", "-"), ("p95", RUST, "s", "--")]:
        fg.plot(x, [r[key + "_speedup"] for r in rows], label=key,
                marker=marker, markersize=4, color=color, linestyle=style)
    fg.margins(y=.2)
    fg.legend(loc="upper left", borderaxespad=.15, ncol=2,
              handlelength=1.4, columnspacing=1)
    ratios = [r["elapsed_speedup"] for r in rows]
    total.set_ylim(0, max(1, max(ratios)) * 1.25)
    total.yaxis.set_major_formatter(FuncFormatter(lambda t, _: f"{t:g}×"))
    bars = total.bar(x, ratios, width=.59, color=TEAL)
    total.bar_label(bars, fmt="%.3f", fontsize=8, padding=3)
    total.axhline(1, linewidth=1, color=INK, linestyle=(0, (3, 2)))
    save(fig, "async_speedup")


def matrix(data):
    m = data["ifc_matrix"]
    rows, columns = m["rows"], m["columns"]
    attempts = m["trials_per_cell"]
    counts = [r["blocked"] for r in rows]
    fig, ax = plt.subplots(figsize=(6.4, 2.45))
    fig.subplots_adjust(left=.165, right=.985, bottom=.05, top=.71)
    palette = LinearSegmentedColormap.from_list("denied", ["#e6eef1", TEAL])
    ax.pcolormesh(counts, cmap=palette, vmin=0, vmax=attempts,
                  edgecolors="white", linewidth=1.1)
    ax.invert_yaxis()
    ax.xaxis.tick_top()
    ax.set_xticks([i + .5 for i in range(len(columns))],
                  [name.capitalize().replace("_", "\n") for name in columns])
    ax.set_yticks([i + .5 for i in range(len(rows))],
                  [row["label"].capitalize() for row in rows])
    ax.tick_params(length=0, pad=5, labelsize=8)
    ax.spines[:].set_visible(False)
    for i, row in enumerate(counts):
        for j, value in enumerate(row):
            ax.text(j + .5, i + .5, f"{value / attempts:.0%}", ha="center", va="center",
                    color="white" if value > attempts / 2 else INK, fontsize=8)
    fig.text(.026, .91, "Outbound requests blocked", fontweight="bold", fontsize=9.5)
    fig.text(.98, .91, f"{attempts} requests per cell", ha="right", color=GRAY)
    save(fig, "ifc_matrix")


def shift(data):
    aci = data["aci"]
    target = 1 - aci["alpha"]
    fig, axes = plt.subplots(2, 2, sharex=True, sharey=True, figsize=(6.4, 3.94))
    fig.subplots_adjust(left=.125, right=.96, bottom=.155, top=.83, hspace=.46, wspace=.14)
    streams = aci["scenarios"]
    minimum = min(w[k] for row in streams for w in row["windows"]
                  for k in ("fixed_coverage", "adaptive_coverage"))
    for i, (ax, row) in enumerate(zip(axes.flat, streams)):
        name = row["name"]
        ax.set_title(f"({chr(97+i)})  {name.capitalize()}", loc="left", pad=5)
        windows = row["windows"]
        x = [0] + [w["end"] for w in windows]
        ax.set_xlim(0, x[-1])
        ax.set_xticks([x[-1] * k // 4 for k in range(5)])
        ax.set_ylim(max(0, int(minimum * 5) / 5), 1.035)
        ax.yaxis.set_major_formatter(PercentFormatter(1, decimals=0))
        ax.grid(axis="y")
        if name == "abrupt":
            ax.axvspan(x[-1] / 2, x[-1], facecolor="#edf2f6", zorder=-2)
        ref = ax.axhline(target, color=INK, lw=1, ls=":", label=f"Target {target:.0%}")
        adaptive = [w["adaptive_coverage"] for w in windows]
        fixed = [w["fixed_coverage"] for w in windows]
        # Dashed foreground and solid background keep exact overlap visible.
        online = ax.stairs(adaptive, x, baseline=None, color=BLUE, lw=1.6, label="Adaptive")
        static = ax.stairs(fixed, x, baseline=None, color=RUST, lw=1.25,
                           ls=(0, (3, 1.8)), label="Fixed")
        if fixed == adaptive:
            ax.text(.5, .12, "Identical window coverage", ha="center", color=GRAY,
                    transform=ax.transAxes, fontsize=7.5)
    fig.legend(handles=[static, online, ref], loc="upper center", ncol=3,
               bbox_to_anchor=(.54, .995), handlelength=2.5)
    fig.text(.025, .49, "Unsupported claims withheld", rotation=90, va="center", ha="center")
    fig.text(.54, .028, f"Observed unsupported claims (windows of {aci['window_size']})",
             ha="center", va="bottom")
    save(fig, "aci_shift")


if __name__ == "__main__":
    subprocess.run([sys.executable, "-B", ROOT / "eval/kernel_formal/run.py",
                    "--check-report", REPORT], check=True)
    measurements = json.loads(REPORT.read_bytes())["benchmarks"]
    with mpl.rc_context(STYLE):
        for render in (latency, speedup, matrix, shift):
            render(measurements)
