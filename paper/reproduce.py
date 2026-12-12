# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Recompute the manuscript's paired and post-shift comparisons without a build."""
from pathlib import Path
from statistics import median
import json
import math

ROOT = Path(__file__).resolve().parents[1]


def report(name):
    return json.loads((ROOT / "results" / (name + "_benchmarks.json")).read_bytes())


def analyze(kernel, application):
    bench = kernel["benchmarks"]
    experiment = bench["async_prefetch"]
    s = experiment["serial"]
    demand, gated = s["demand_only_samples_ms"], s["async_samples_ms"]
    if not s["outputs_equal"] or len(gated) != s["paired_trials"] or s["scheduled"]:
        raise ValueError("Invalid serial control")
    paired = [100 * (a / b - 1) for a, b in zip(gated, demand, strict=True)]
    ratio = 100 * (median(gated) / median(demand) - 1)
    if not math.isclose(ratio, s["overhead_pct"]):
        raise ValueError("Serial summary disagrees with retained samples")
    timings = []
    for row in experiment["latencies"]:
        a, b = row["async"], row["demand_only"]
        if not row["outputs_equal"] or a["computed"] + a["warmed"] != b["computed"]:
            raise ValueError("The equal-work comparison no longer holds")
        if a["warmed"] != a["useful"] or a["cancelled"]:
            raise ValueError("The measured trace now includes wasted work")
        speedup = sum(b["elapsed_samples_ms"]) / sum(a["elapsed_samples_ms"])
        if not math.isclose(speedup, row["elapsed_speedup"]):
            raise ValueError("Elapsed ratio disagrees with retained samples")
        timings.append(dict(delay_ms=row["latency_ms"], elapsed_ratio=speedup,
                            demand=b["computed"], foreground=a["computed"],
                            useful_background=a["useful"]))
    shift = next(r for r in bench["aci"]["scenarios"] if r["name"] == "abrupt")
    halfway = shift["samples"] // 2
    windows = [w for w in shift["windows"] if w["end"] > halfway]
    width = bench["aci"]["window_size"]
    if [w["end"] for w in windows] != list(range(halfway + width, 2 * halfway + 1, width)):
        raise ValueError("Post-shift windows do not partition the second half")
    errors = {}
    for rule in ("fixed", "adaptive"):
        key = rule + "_errors"
        if sum(w[key] for w in shift["windows"]) != shift[key]:
            raise ValueError("Inconsistent error counts")
        errors[rule] = dict(first=windows[0][key], post=sum(w[key] for w in windows),
                            full=shift[key])
    arms = application["hidden_profile"]["arms"]
    pairs = arms["blind"]["paired_vs_naive"]
    n = sum(pairs[k] for k in ("corrected", "regressed", "unchanged"))
    diff = pairs["corrected"] - pairs["regressed"]
    if diff != arms["blind"]["correct"] - arms["naive"]["correct"]:
        raise ValueError("Paired differences do not reconcile")
    hidden = arms["blind"]["hidden_cases"]
    if hidden != arms["naive"]["hidden_cases"] or not 0 < hidden < n:
        raise ValueError("Inconsistent case mix")
    gain = arms["blind"]["hidden_correct"] - arms["naive"]["hidden_correct"]
    other = diff - gain
    if not gain > 0 > other:
        raise ValueError("Observed subgroup effects no longer have opposite signs")
    threshold = (-other / (n - hidden)) / (gain / hidden - other / (n - hidden))
    return dict(mix=dict(hidden=hidden, gain=gain, other=n-hidden,
                         other_gain=other, break_even=threshold),
                serial=dict(pairs=len(paired), ratio_pct=ratio,
                            median_pair_pct=median(paired), above_two=sum(v > 2 for v in paired)),
                timing=timings, abrupt=dict(first_n=width, post_n=halfway, errors=errors),
                pooling=dict(cases=n, net_correct=diff, percentage_points=100 * diff / n, **pairs))


if __name__ == "__main__":
    print(json.dumps(analyze(report("kernel"), report("e2e")), indent=2))
