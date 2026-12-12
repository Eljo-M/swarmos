"""Paired synthetic hidden-profile experiment with independent calibration.

Five scouts each see the same public signal and one private signal. Public
discussion repeats the common observation in every report. Blind pooling
keeps independent observations and counts the common source once. Every
condition checks a fresh source. The adversarial policy challenges the
provisional answer and retrieves two more independent records if the first
check disagrees. Its extra information has a cost, reported for each arm.

The world is a fair binary draw. A signal has independently sampled, known
reliability, and is correct with that probability. A wrong common signal
is never forced. No method receives the truth or the hidden-case label.
Results measure these aggregation and retrieval rules on synthetic signals.
They do not measure a language model, network retrieval or kernel latency.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
import math
from pathlib import Path
import random
from typing import Sequence

if __package__:
    from .conformal_calibrate import _write, calibrate_rcps, split_conformal
else:
    from conformal_calibrate import _write, calibrate_rcps, split_conformal


ARMS = {
    "naive": (False, False),
    "blind": (True, False),
    "red_team": (False, True),
    "combined": (True, True),
}
GRID = tuple(i / 40 for i in range(20, 41))
SCOUTS = 5
RELIABILITIES = (0.60, 0.65, 0.70, 0.75, 0.80)


@dataclass(frozen=True)
class Profile:
    shared: float
    private: tuple[float, ...]
    probe: float
    reserve: tuple[float, ...]


@dataclass(frozen=True)
class Answer:
    direction: int
    score: float
    checks: int


@dataclass(frozen=True)
class Observation:
    score: float
    correct: bool
    hidden: bool
    checks: int


def _direction(log_odds: float) -> int:
    # Use the same tie rule in all arms, including near-zero cancellation.
    return 1 if log_odds >= -1e-12 else -1


def draw(rng: random.Random) -> tuple[Profile, int]:
    truth = rng.choice((-1, 1))

    def signal() -> float:
        p = rng.choice(RELIABILITIES)
        vote = truth if rng.random() < p else -truth
        return vote * math.log(p / (1.0 - p))

    return Profile(signal(), tuple(signal() for _ in range(SCOUTS)),
                   signal(), (signal(), signal())), truth


def decide(case: Profile, blind: bool, red_team: bool) -> Answer:
    repeats = 1 if blind else len(case.private)
    initial = math.fsum((*case.private, repeats * case.shared))
    challenged = _direction(initial) != _direction(case.probe)
    extras = case.reserve if red_team and challenged else ()
    total = math.fsum((initial, case.probe, *extras))
    score = 1.0 / (1.0 + math.exp(-abs(total)))
    return Answer(_direction(total), score, 1 + len(extras))


def _sample(seed: int, role: str, count: int) -> tuple[dict, str]:
    namespace = f"swarmos/hidden-profile/v1/{seed}/{role}".encode("ascii")
    rng = random.Random(int.from_bytes(hashlib.sha256(namespace).digest(), "big"))
    digest = hashlib.sha256()
    result = {arm: [] for arm in ARMS}
    for _ in range(count):
        case, truth = draw(rng)
        digest.update(bytes((truth + 1,)))
        for signal in (case.shared, *case.private, case.probe, *case.reserve):
            digest.update(signal.hex().encode("ascii") + b"\n")
        hidden = case.shared * truth < 0 and math.fsum(case.private) * truth > 1e-12
        for arm, options in ARMS.items():
            answer = decide(case, *options)
            result[arm].append(Observation(
                answer.score, answer.direction == truth, hidden, answer.checks
            ))
    return result, digest.hexdigest()


def _rate(numerator: int, denominator: int) -> float | None:
    return numerator / denominator if denominator else None


def selective(rows: Sequence[Observation], threshold: float | None) -> dict:
    """Report both conditional error and false acceptance among wrong answers."""
    accepted = errors = wrong = 0
    for row in rows:
        wrong += int(not row.correct)
        if threshold is not None and row.score > threshold:
            accepted += 1
            errors += int(not row.correct)
    return {
        "threshold": threshold,
        "accepted": accepted,
        "abstained": len(rows) - accepted,
        "errors": errors,
        "coverage": _rate(accepted, len(rows)),
        "selective_risk": _rate(errors, accepted),
        "false_accept_rate": _rate(errors, wrong),
    }


def _paired(baseline: Sequence[Observation], rows: Sequence[Observation]) -> dict:
    better = worse = 0
    for a, b in zip(baseline, rows, strict=True):
        better += int(b.correct and not a.correct)
        worse += int(a.correct and not b.correct)
    return {
        "corrected": better,
        "regressed": worse,
        "unchanged": len(rows) - better - worse,
        "accuracy_difference": (better - worse) / len(rows),
    }


def run_benchmark(seed: int = 20261211, calibration: int = 1000, cases: int = 2000,
                  alpha: float = 0.1, risk: float = 0.1, delta: float = 0.05) -> dict:
    """Use separate streams for wrong-answer calibration, risk fitting and test."""
    if type(seed) is not int or not 0 <= seed < 2**64:
        raise ValueError("seed must be an unsigned 64-bit integer")
    for n in (calibration, cases):
        if type(n) is not int or not 1 <= n <= 100000:
            raise ValueError("split sizes must lie within 1..100000")
    for p in (alpha, risk, delta):
        if type(p) not in (int, float) or not 0 < p < 1:
            raise ValueError("alpha, risk and delta must lie between zero and one")
    unsupported, a_hash = _sample(seed, "conformal", calibration)
    validation, b_hash = _sample(seed, "rcps", calibration)
    evaluation, c_hash = _sample(seed, "evaluation", cases)
    results = {}
    for arm, (blind, challenge) in ARMS.items():
        wrong = [r.score for r in unsupported[arm] if not r.correct]
        gate = (split_conformal(wrong, alpha, 0.0) if wrong
                else {"threshold": None, "rank": None})
        # A second Bonferroni allocation across arms makes post-hoc
        # comparisons of their certified thresholds legitimate.
        fit = calibrate_rcps(
            [r.score for r in validation[arm]],
            [r.correct for r in validation[arm]],
            GRID, risk=risk, delta=delta / len(ARMS),
        )
        rows = evaluation[arm]
        hidden = [r for r in rows if r.hidden]
        correct = sum(r.correct for r in rows)
        recovered = sum(r.correct for r in hidden)
        results[arm] = {
            "blind": blind,
            "red_team": challenge,
            "correct": correct,
            "accuracy": correct / cases,
            "hidden_cases": len(hidden),
            "hidden_correct": recovered,
            "hidden_accuracy": _rate(recovered, len(hidden)),
            "mean_audit_reads": sum(r.checks for r in rows) / cases,
            "paired_vs_naive": _paired(evaluation["naive"], rows),
            "conformal": {
                "unsupported_calibration_count": len(wrong),
                "rank": gate["rank"],
                **selective(rows, gate["threshold"]),
            },
            "rcps": {
                "upper_risk_on_validation": fit["upper_risk"],
                "validation_coverage": fit["coverage"],
                **selective(rows, fit["threshold"]),
            },
            "risk_coverage": [selective(rows, t) for t in GRID],
        }
    return {
        "experiment": "synthetic-hidden-profile-v1",
        "seed": seed, "scouts": SCOUTS, "signal_reliabilities": list(RELIABILITIES),
        "cases": cases, "calibration_cases_per_split": calibration,
        "alpha": alpha, "risk": risk, "delta": delta,
        "hidden_definition": "Common signal wrong, private log odds favor the truth.",
        "score_definition": "Logistic of absolute pooled log odds, strict cutoff.",
        "split_sha256": {"conformal": a_hash, "rcps": b_hash, "evaluation": c_hash},
        "arms": results,
    }


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=20261211)
    parser.add_argument("--calibration", type=int, default=1000)
    parser.add_argument("--cases", type=int, default=2000)
    parser.add_argument("--alpha", type=float, default=0.1)
    parser.add_argument("--risk", type=float, default=0.1)
    parser.add_argument("--delta", type=float, default=0.05)
    parser.add_argument("--output", "-o", type=Path)
    args = vars(parser.parse_args(argv))
    destination = args.pop("output")
    try:
        report = run_benchmark(**args)
        text = json.dumps(report, allow_nan=False, indent=2, sort_keys=True)
        if destination:
            _write(destination, (text + "\n").encode("utf-8"))
        else:
            print(text)
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
