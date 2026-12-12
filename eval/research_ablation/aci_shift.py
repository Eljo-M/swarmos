"""Paired online stress test for the unsupported-claim upper-tail gate.

Each round submits one unsupported claim. The adversary starts selecting
the maximum of eight independent candidate scores at a fixed change point.
An independent supported probe goes through the same gate to measure the
cost of abstention. Only the unsupported outcome updates the next gate.

Gibbs and Candes (2021), Eq. 2 and Prop. 4.1, https://arxiv.org/abs/2106.00170
give the unprojected ACI recursion. For any consecutive W rounds, summing
the update gives error_rate = target + (state_start - state_end)/(gamma W).
Forced abstention below zero and forced acceptance above one keep the
state in [-gamma,1+gamma]. Hence the conservative arm budgets an extra
(1+2 gamma)/(gamma W) above its target for finite-window fluctuations.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import random
import struct

if __package__:
    from .conformal_calibrate import _write
else:
    from conformal_calibrate import _write


# Integer basis points make state updates and strict quantile ranks exact.
SCALE = 10_000
ALPHA = 1000
GAMMA = 200
ARMS = {"fixed": (ALPHA, 0), "aci": (ALPHA, GAMMA), "aci_conservative": (900, GAMMA)}
SEEDS = tuple(range(10))
CALIBRATION = 1999
BEFORE, AFTER = 1000, 12000
WINDOWS = (250, 6000)
EDGES = (-BEFORE, -250, 0, 10, 50, 100, 250, 500, *range(1000, AFTER + 1, 1000))


def _sample(seed: int) -> tuple[list[float], list[tuple[float, float]], str]:
    rng = random.Random(seed)
    calibration = sorted(rng.random() for _ in range(CALIBRATION))
    digest = hashlib.sha256(struct.pack(f">{CALIBRATION}d", *calibration))
    scores = []
    for t in range(-BEFORE, AFTER):
        unsupported = max(rng.random() for _ in range(1 if t < 0 else 8))
        supported = max(rng.random() for _ in range(16))
        scores.append((unsupported, supported))
        digest.update(struct.pack(">dd", unsupported, supported))
    return calibration, scores, digest.hexdigest()


def _cutoff(calibration: list[float], state: int) -> float:
    """Strict split-conformal threshold extended to both ACI boundaries."""
    if state >= SCALE:
        return -float("inf")
    size = len(calibration) + 1
    rank = size - size * state // SCALE
    return calibration[rank - 1] if rank < size else float("inf")


@dataclass
class Trace:
    errors: list[int]
    supported_accepts: list[int]
    states: list[int]


def _run(calibration: list[float], scores: list[tuple[float, float]],
         target: int, gamma: int) -> Trace:
    """Freeze calibration and predict before seeing each round's feedback."""
    step, remainder = divmod(gamma * target, SCALE)
    if remainder:
        raise ValueError("ACI increment must be an exact number of basis points")
    state = target
    trace = Trace([], [], [state])
    for unsupported, supported in scores:
        cutoff = _cutoff(calibration, state)
        error = int(unsupported > cutoff)
        trace.errors.append(error)
        trace.supported_accepts.append(int(supported > cutoff))
        state += step - gamma * error
        trace.states.append(state)
    return trace


def _phase(traces: list[Trace], start: int, end: int) -> dict:
    segment = slice(BEFORE + start, BEFORE + end)
    n = len(traces) * (end - start)
    errors = sum(sum(t.errors[segment]) for t in traces)
    accepted = sum(sum(t.supported_accepts[segment]) for t in traces)
    return {
        "start": start, "end": end, "trials": n, "errors": errors,
        "error_rate": errors / n, "coverage": (n - errors) / n,
        "supported_accepts": accepted, "supported_accept_rate": accepted / n,
    }


def _rolling(errors: list[int], width: int) -> dict:
    """Scan every complete post-shift window. Endpoints count shifted rounds."""
    if not 1 <= width <= len(errors):
        raise ValueError("require a complete window")
    count = sum(errors[:width])
    worst = violations = last_bad = 0
    for end in range(width, len(errors) + 1):
        if end > width:
            count += errors[end - 1] - errors[end - width - 1]
        worst = max(worst, count)
        if count * SCALE > ALPHA * width:
            violations += 1
            last_bad = end
    return {
        "count": len(errors) - width + 1, "violations": violations,
        "worst_error_rate": worst / width,
        "stable_from_end": None if last_bad == len(errors) else max(width, last_bad + 1),
    }


def _windows(traces: list[Trace], target: int, gamma: int, width: int) -> dict:
    rows = [_rolling(t.errors[BEFORE:], width) for t in traces]
    endpoints = [r["stable_from_end"] for r in rows]
    return {
        "width": width,
        "count": sum(r["count"] for r in rows),
        "violations": sum(r["violations"] for r in rows),
        "worst_error_rate": max(r["worst_error_rate"] for r in rows),
        "stable_from_end_by_seed": endpoints,
        "all_stable_from_end": None if None in endpoints else max(endpoints),
        "aci_upper_bound": (target / SCALE + (SCALE + 2 * gamma) / (gamma * width)
                            if gamma else None),
    }


def run_benchmark() -> dict:
    inputs = [_sample(seed) for seed in SEEDS]
    arms = {}
    for name, (target, gamma) in ARMS.items():
        traces = [_run(cal, scores, target, gamma) for cal, scores, _ in inputs]
        series = [_phase(traces, a, b) for a, b in zip(EDGES, EDGES[1:])]
        arms[name] = {
            "target": target / SCALE, "gamma": gamma / SCALE,
            "pre_shift": _phase(traces, -BEFORE, 0),
            "first_10": _phase(traces, 0, 10),
            "post_shift": _phase(traces, 0, AFTER),
            "tail": _phase(traces, AFTER - WINDOWS[-1], AFTER),
            "series": [{k: row[k] for k in ("start", "end", "error_rate", "supported_accept_rate")}
                       for row in series],
            "windows": [_windows(traces, target, gamma, width) for width in WINDOWS],
            "by_seed": {
                "shift_state": [t.states[BEFORE] / SCALE for t in traces],
                "final_state": [t.states[-1] / SCALE for t in traces],
                "post_shift_errors": [sum(t.errors[BEFORE:]) for t in traces],
                "post_shift_supported_accepts": [sum(t.supported_accepts[BEFORE:]) for t in traces],
                "tail_errors": [sum(t.errors[-WINDOWS[-1]:]) for t in traces],
            },
        }
    return {
        "experiment": "synthetic-unsupported-claim-shift-v1",
        "implementation": "Python reference, unprojected ACI, exact basis points",
        "source": "https://arxiv.org/abs/2106.00170",
        "seeds": list(SEEDS), "input_sha256_by_seed": [h for _, _, h in inputs],
        "alpha": ALPHA / SCALE, "calibration_per_seed": CALIBRATION,
        "pre_shift_per_seed": BEFORE, "post_shift_per_seed": AFTER,
        "protocol": "Frozen uniform calibration. Unsupported scores switch from one "
                    "uniform draw to the largest of eight. Independent supported probes "
                    "use the largest of sixteen. Predict both before immediate feedback "
                    "from the unsupported score only. Paired inputs across arms.",
        "metrics": "Error is false acceptance per unsupported trial. Coverage is one "
                   "minus error rate. Supported acceptance counts a separate probe per "
                   "trial. Series use [start,end) relative to the shift. Stable from end "
                   "is the first complete post-shift window endpoint from which all "
                   "observed windows meet alpha. Null means the final window failed.",
        "limitations": "Synthetic scores and immediate labels. No selective-risk, "
                       "model-quality or per-round guarantee. Overlapping windows "
                       "are dependent. The finite bound assumes unprojected updates.",
        "arms": arms,
    }


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", "-o", type=Path)
    args = parser.parse_args(argv)
    text = json.dumps(run_benchmark(), allow_nan=False, indent=2, sort_keys=True)
    if args.output:
        _write(args.output, (text + "\n").encode("utf-8"))
    else:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
