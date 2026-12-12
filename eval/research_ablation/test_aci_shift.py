import json
import math

import pytest

from aci_shift import (
    AFTER, ALPHA, BEFORE, GAMMA, SCALE, SEEDS, _cutoff, _rolling, _run, main, run_benchmark,
)
from conformal_calibrate import split_conformal


def test_strict_split_gate_and_extended_levels():
    calibration = [i / 10 for i in range(1, 10)]
    for level in (1, 1000, 7000, 9999):
        result = split_conformal(calibration, level / SCALE, 0.3)
        cutoff = _cutoff(calibration, level)
        assert cutoff == (result["threshold"] if result["threshold"] is not None else math.inf)
        assert (0.3 > cutoff) == result["accepted"]
    assert _cutoff(calibration, 0) == math.inf
    assert _cutoff(calibration, SCALE) == -math.inf


def test_probe_does_not_update_gate_and_decisions_precede_feedback():
    calibration = [0.1] * 9
    scores = [(0.2, 0.2), (0.2, 1.0), (0.1, 1.0)]
    trace = _run(calibration, scores, ALPHA, GAMMA)
    assert trace.errors == [1, 0, 0]
    assert trace.supported_accepts == trace.errors
    assert trace.states == [1000, 820, 840, 860]
    assert trace.states == _run(calibration, [(u, 0) for u, _ in scores], ALPHA, GAMMA).states
    assert _run(calibration, scores, ALPHA, 0).errors == [1, 1, 0]
    with pytest.raises(ValueError):
        _run(calibration, scores, ALPHA + 1, GAMMA)


def test_unprojected_update_and_telescope_across_both_boundaries():
    scores = [(1, 0)] * 100 + [(0, 1)] * 1000
    gamma = 350  # A 35-point increment overshoots the upper endpoint.
    trace = _run([0.5] * 1999, scores, ALPHA, gamma)
    assert -gamma <= min(trace.states) < 0
    assert SCALE < max(trace.states) <= SCALE + gamma
    for a, b in [(0, 100), (10, 1100), (200, 950)]:
        change = trace.states[b] - trace.states[a]
        assert change * SCALE == gamma * ((b - a) * ALPHA - SCALE * sum(trace.errors[a:b]))


def test_recovery_includes_first_and_last_window_and_late_relapses():
    errors = [1, 1] + [0] * 10 + [1, 1] + [0] * 10
    assert _rolling(errors, 10) == {
        "count": 15, "violations": 10, "worst_error_rate": 0.2, "stable_from_end": 23,
    }
    assert _rolling(errors[:14], 10)["stable_from_end"] is None
    assert _rolling([0] * 9 + [1], 10)["stable_from_end"] == 10
    with pytest.raises(ValueError):
        _rolling(errors, len(errors) + 1)


def test_paired_cli_reproduction_and_finite_window_ceiling(tmp_path):
    output = tmp_path / "shift.json"
    assert main(["--output", str(output)]) == 0
    report = json.loads(output.read_text())
    assert report == run_benchmark()
    assert len(set(report["input_sha256_by_seed"])) == len(SEEDS)
    arms = report["arms"]
    for arm in arms.values():
        series = arm["series"]
        assert series[0]["start"] == -BEFORE and series[-1]["end"] == AFTER
        assert all(a["end"] == b["start"] for a, b in zip(series, series[1:]))
        post = arm["post_shift"]
        assert post["errors"] == sum(arm["by_seed"]["post_shift_errors"])
        assert post["trials"] == AFTER * len(SEEDS)
        assert post["coverage"] + post["error_rate"] == pytest.approx(1)
        for window in arm["windows"]:
            assert window["count"] == (AFTER - window["width"] + 1) * len(SEEDS)
            if arm["gamma"]:
                assert window["worst_error_rate"] <= window["aci_upper_bound"]
    conservative = arms["aci_conservative"]
    short, long = conservative["windows"]
    assert long["violations"] == 0 and long["aci_upper_bound"] <= report["alpha"]
    assert long["all_stable_from_end"] == long["width"]
    assert short["violations"] > 0 and arms["aci"]["windows"][-1]["violations"] > 0
    fixed = arms["fixed"]["post_shift"]
    assert fixed["error_rate"] > report["alpha"] >= conservative["post_shift"]["error_rate"]
    assert 0 < conservative["post_shift"]["supported_accept_rate"] < fixed["supported_accept_rate"]
