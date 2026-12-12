"""Calibrate two different abstention rules on held-out scores.

The default CLI consumes a conformal_gate.schema.json request and emits just
its response. This upper-tail test controls the marginal probability that an
unsupported test claim outranks the calibration cutoff, under exchangeability.
It says nothing by itself about the fraction of accepted answers in error.

With --rcps the input is a separate JSON object with parallel arrays scores
and supported (boolean ground truth), a predeclared thresholds array and
optional risk and delta. This controls selective risk on IID observations,
simultaneously for the fixed threshold grid. Freeze the scoring rule, grid,
and any source weights before drawing this second validation sample. A null
cutoff in either output means abstain on every claim.
"""

from __future__ import annotations

import argparse
from fractions import Fraction
import json
import math
import os
from pathlib import Path
import sys
import tempfile
from typing import Sequence

MAX_SAMPLES = 1 << 20
MAX_INPUT_BYTES = 1 << 24
MAX_GRID = 4096


def _prob(value: float, field: str, *, interior: bool = False) -> float:
    if type(value) not in (int, float) or not 0 <= value <= 1:
        raise ValueError(f"{field} requires finite numbers in [0,1]")
    if interior and value in (0, 1):
        raise ValueError(f"{field} must lie strictly between zero and one")
    return float(value)


def _array(value: Sequence, field: str, limit: int = MAX_SAMPLES) -> None:
    if not isinstance(value, (list, tuple)) or not 1 <= len(value) <= limit:
        raise ValueError(f"{field} requires an array of length 1 to {limit}")


def split_conformal(
    calibration: Sequence[float], alpha: float, score: float
) -> dict:
    """Compute the ABI v1 rank and strict decision for one test score.

    For n unsupported calibration examples, at most n+1-rank of the n+1
    exchangeable positions can strictly beat the order statistic. Ties
    reduce that number. No randomized tie-breaking is used.
    """
    alpha = _prob(alpha, "alpha", interior=True)
    score = _prob(score, "score")
    _array(calibration, "calibration")
    ordered = sorted(_prob(x, "calibration") for x in calibration)
    # Integer arithmetic avoids ceiling 3.0000000000000004 to 4 for
    # n=9, alpha=0.7. Interpret alpha by its canonical decimal spelling.
    a = Fraction(str(alpha))
    size = len(ordered) + 1
    rank = size - size * a.numerator // a.denominator
    threshold = ordered[rank - 1] if rank < size else None
    return {
        "rank": rank,
        "threshold": threshold,
        "accepted": threshold is not None and score > threshold,
    }


def _upper_risk(errors: int, accepted: int, log_penalty: float) -> float:
    """Invert the binomial lower-tail Chernoff bound on an accepted subset.

    For observed error frequency p and candidate true risk q >= p, the
    lower-tail probability is bounded by exp(-accepted * KL(p || q)).
    Conditional on the count accepted by a fixed rule, its error count
    is binomial. The upper endpoint of the search brackets the root.
    """
    if accepted == 0 or errors == accepted:
        return 1.0
    if errors == 0:
        return math.nextafter(-math.expm1(-log_penalty / accepted), 1.0)
    p = errors / accepted
    lo, hi = p, 1.0
    for _ in range(64):
        q = (lo + hi) / 2
        if q == lo or q == hi:
            break
        divergence = math.fsum((
            p * math.log(p / q),
            (1 - p) * (math.log1p(-p) - math.log1p(-q)),
        ))
        if accepted * divergence < log_penalty:
            lo = q
        else:
            hi = q
    return math.nextafter(hi, 1.0)


def calibrate_rcps(
    scores: Sequence[float],
    supported: Sequence[bool],
    thresholds: Sequence[float],
    risk: float = 0.1,
    delta: float = 0.05,
) -> dict:
    """Maximize validation coverage under a simultaneous selective-risk bound.

    Each fixed candidate receives failure probability delta / grid size.
    The union bound allows selecting among those candidates after scoring.
    Reusing these labels to learn the candidates invalidates the bound.
    """
    risk = _prob(risk, "risk", interior=True)
    delta = _prob(delta, "delta", interior=True)
    _array(scores, "scores")
    _array(supported, "supported")
    _array(thresholds, "thresholds", MAX_GRID)
    if len(scores) != len(supported) or any(type(y) is not bool for y in supported):
        raise ValueError("supported must give one boolean label per score")
    grid = sorted({_prob(t, "thresholds") for t in thresholds}, reverse=True)
    observations = sorted(
        ((_prob(x, "scores"), y) for x, y in zip(scores, supported)),
        reverse=True,
    )
    penalty = math.log(len(grid)) - math.log(delta)
    certificates = []
    accepted = errors = 0
    chosen = None
    for cutoff in grid:
        while accepted < len(scores) and observations[accepted][0] > cutoff:
            errors += int(not observations[accepted][1])
            accepted += 1
        upper = _upper_risk(errors, accepted, penalty)
        row = {
            "threshold": cutoff,
            "accepted": accepted,
            "errors": errors,
            "coverage": accepted / len(scores),
            "empirical_risk": errors / accepted if accepted else None,
            "upper_risk": upper,
            "certified": accepted > 0 and upper <= risk,
        }
        certificates.append(row)
        # Equal observed coverage keeps the stricter threshold.
        if row["certified"] and (chosen is None or accepted > chosen["accepted"]):
            chosen = row
    return {
        "method": "selective-risk-binomial-kl-bonferroni",
        "risk": risk,
        "delta": delta,
        "samples": len(scores),
        "threshold": chosen["threshold"] if chosen else None,
        "coverage": chosen["coverage"] if chosen else 0.0,
        "upper_risk": chosen["upper_risk"] if chosen else None,
        "certificates": certificates,
    }


def _unique(pairs: list) -> dict:
    result = {}
    for field, value in pairs:
        if field in result:
            raise ValueError("duplicate JSON field")
        result[field] = value
    return result


def evaluate(raw: bytes, *, rcps: bool = False) -> dict:
    """Validate one UTF-8 request. Enforce the same byte limit as the ABI."""
    if len(raw) > MAX_INPUT_BYTES:
        raise ValueError("request exceeds 16 MiB")
    request = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique)
    if not isinstance(request, dict):
        raise ValueError("request must be an object")
    if rcps:
        required = {"scores", "supported", "thresholds"}
        if not required <= request.keys() <= required | {"risk", "delta"}:
            raise ValueError("expected scores, supported, thresholds and optional risk, delta")
        return calibrate_rcps(**request)
    if request.keys() != {"score", "alpha", "calibration"}:
        raise ValueError("expected exactly score, alpha and calibration")
    return split_conformal(**request)


def _write(path: Path, content: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    stream = tempfile.NamedTemporaryFile(dir=path.parent, delete=False)
    temp = Path(stream.name)
    try:
        with stream:
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temp, path)
    finally:
        temp.unlink(missing_ok=True)


def main(argv: Sequence[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--output", "-o", type=Path, help="atomically replace this JSON file")
    parser.add_argument("--rcps", action="store_true", help="use a held-out labeled sample")
    args = parser.parse_args(argv)
    try:
        if args.output and args.input.resolve() == args.output.resolve():
            raise ValueError("output would overwrite the calibration input")
        with args.input.open("rb") as stream:
            result = evaluate(stream.read(MAX_INPUT_BYTES + 1), rcps=args.rcps)
        text = json.dumps(result, sort_keys=True, separators=(",", ":"), allow_nan=False)
        if args.output:
            _write(args.output, (text + "\n").encode("utf-8"))
        else:
            print(text)
    except (ValueError, OSError, RecursionError) as exc:
        print(f"Calibration failed: {exc}", file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
