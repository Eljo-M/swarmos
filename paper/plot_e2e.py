"""Rebuild the end-to-end figures from the checked-in measurement record."""
# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
import json
from pathlib import Path

import matplotlib
matplotlib.use("pdf")
import matplotlib.pyplot as plt
from matplotlib.ticker import PercentFormatter

ROOT = Path(__file__).resolve().parent
INK, TEAL, AMBER = "#18334c", "#00786d", "#af4e20"
plt.rcParams.update({
    "pdf.fonttype": 42, "font.size": 9, "text.color": INK,
    "axes.labelcolor": INK, "xtick.color": INK, "ytick.color": INK,
    "axes.spines.top": False, "axes.spines.right": False,
    "axes.spines.left": False, "axes.spines.bottom": False,
    "xtick.major.size": 0, "ytick.major.size": 0,
    "axes.axisbelow": True, "grid.color": "#dce4e9",
})


def save(fig, name):
    out = ROOT / "figures" / ("l2_" + name + ".pdf")
    out.parent.mkdir(exist_ok=True)
    fig.savefig(out, bbox_inches="tight", pad_inches=.04,
                metadata={"CreationDate": None, "ModDate": None})
    plt.close(fig)


def risk_plot(profile):
    fig, ax = plt.subplots(figsize=(6.1, 2.0))
    for key, color, marker, label in [
            ("naive", AMBER, "^", "Naive"),
            ("red_team", INK, "s", "Review"),
            ("blind", "#6b5e97", "D", "Pool"),
            ("combined", TEAL, "o", "Both")]:
        rows = [r for r in profile["arms"][key]["risk_coverage"] if r["accepted"]]
        ax.plot([r["coverage"] for r in rows], [r["selective_risk"] for r in rows],
                color=color, marker=marker, markersize=3.6, label=label, lw=1.35)
    ax.set(xlim=(0, 1.025), ylim=(-.006, .24), xlabel="Fraction of cases answered",
           ylabel="Errors among answers")
    ax.set_yticks([0, .05, .10, .15, .20])
    ax.xaxis.set_major_formatter(PercentFormatter(1, decimals=0))
    ax.yaxis.set_major_formatter(PercentFormatter(1, decimals=0))
    ax.grid(axis="y")
    ax.legend(loc="upper left", frameon=False, ncol=2, handlelength=2)
    save(fig, "risk")


def shift_plot(shift):
    fig, axes = plt.subplots(1, 2, figsize=(6.25, 2.17), sharex=True)
    for ax, (field, title) in zip(axes, [
            ("error_rate", "Unsupported claims accepted"),
            ("supported_accept_rate", "Supported probes accepted")]):
        for key, color, marker, label in [
                ("fixed", AMBER, "^", "Fixed"),
                ("aci", INK, "s", "Adaptive 10%"),
                ("aci_conservative", TEAL, "o", "Adaptive 9%")]:
            bins = [b for b in shift["arms"][key]["series"] if b["start"] >= 0]
            ax.plot([b["end"] for b in bins], [b[field] for b in bins],
                    color=color, marker=marker, markersize=3.3, lw=1.25, label=label)
        ax.set_title(title, loc="left", fontsize=9.5, color=INK, fontweight="bold")
        ax.set(xscale="log", ylim=(0, .91), yticks=[0, .2, .4, .6, .8])
        ax.set_xticks([10, 100, 1000, 12000], ["10", "100", "1,000", "12,000"])
        ax.minorticks_off()
        ax.yaxis.set_major_formatter(PercentFormatter(1, decimals=0))
        ax.grid(axis="y")
    axes[0].axhline(shift["alpha"], color=INK, lw=.7, ls=":", zorder=0)
    fig.supxlabel("Last trial in each interval after the shift (log scale)", y=-.09, fontsize=9)
    fig.legend(*axes[0].get_legend_handles_labels(), loc="upper center",
               bbox_to_anchor=(.5, 1.20), frameon=False, ncol=3)
    save(fig, "shift")


if __name__ == "__main__":
    record = json.loads((ROOT.parent / "results" / "e2e_benchmarks.json").read_text("utf-8"))
    risk_plot(record["hidden_profile"])
    shift_plot(record["aci_shift"])
