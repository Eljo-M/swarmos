import json
import math

import pytest

from hidden_profile_eval import ARMS, Observation, Profile, decide, main, run_benchmark, selective


def test_common_signal_is_counted_once_by_blind_pool():
    case = Profile(-1, (0.6,) * 5, -0.25, (1, 1))
    assert decide(case, False, False).direction == -1
    blind = decide(case, True, False)
    assert blind.direction == 1
    assert blind.score == pytest.approx(1 / (1 + math.exp(-1.75)))
    assert blind.checks == 1


def test_challenge_retrieves_only_after_independent_disagreement():
    case = Profile(1, (0.1,) * 5, -1, (-1, -1))
    assert decide(case, True, False).direction == 1
    red = decide(case, True, True)
    assert red.direction == -1 and red.checks == 3
    agreement = Profile(1, case.private, 1, (-4, -4))
    assert decide(agreement, True, True) == decide(agreement, True, False)


def test_selective_denominators_and_strict_ties():
    rows = [Observation(.8, False, False, 1), Observation(.8, True, False, 1),
            Observation(.6, False, True, 1), Observation(.5, False, True, 1)]
    accepted = selective(rows, .6)
    assert accepted["coverage"] == .5
    assert accepted["selective_risk"] == .5
    assert accepted["false_accept_rate"] == pytest.approx(1 / 3)
    assert selective(rows, .8)["selective_risk"] is None
    assert selective(rows, None)["abstained"] == 4
    assert selective(rows[1:2], 0)["false_accept_rate"] is None


def test_reproducible_and_split_independent():
    base = run_benchmark(3, 150, 250)
    assert base == run_benchmark(3, 150, 250)
    assert len(set(base["split_sha256"].values())) == 3
    assert base["split_sha256"] != run_benchmark(4, 150, 250)["split_sha256"]
    bigger = run_benchmark(3, 150, 500)
    other = run_benchmark(3, 500, 250)
    assert other["split_sha256"]["evaluation"] == base["split_sha256"]["evaluation"]
    for name, arm in base["arms"].items():
        for rule in ("conformal", "rcps"):
            assert arm[rule]["threshold"] == bigger["arms"][name][rule]["threshold"]
        assert arm["correct"] == other["arms"][name]["correct"]


def test_paired_counts_risk_curve_and_certificates():
    profile = run_benchmark()
    assert profile["arms"].keys() == ARMS.keys()
    baseline = profile["arms"]["naive"]
    assert 0 < baseline["hidden_cases"] < profile["cases"]
    for arm in profile["arms"].values():
        assert arm["hidden_cases"] == baseline["hidden_cases"]
        pairs = arm["paired_vs_naive"]
        assert pairs["corrected"] - pairs["regressed"] == arm["correct"] - baseline["correct"]
        assert pairs["corrected"] + pairs["regressed"] + pairs["unchanged"] == profile["cases"]
        assert 1 <= arm["mean_audit_reads"] <= 3
        if not arm["red_team"]:
            assert arm["mean_audit_reads"] == 1
        if arm["rcps"]["threshold"] is not None:
            assert arm["rcps"]["upper_risk_on_validation"] <= profile["risk"]
        curve = arm["risk_coverage"]
        coverage = [r["coverage"] for r in curve]
        assert coverage == sorted(coverage, reverse=True)
        assert coverage[-1] == 0
        for row in [*curve, arm["rcps"], arm["conformal"]]:
            assert row["accepted"] + row["abstained"] == profile["cases"]
            assert 0 <= row["errors"] <= row["accepted"]
            assert (row["selective_risk"] is None) == (row["accepted"] == 0)


def test_tiny_calibration_and_cli(tmp_path):
    path = tmp_path / "runs" / "hidden.json"
    assert main(["--calibration", "1", "--cases", "3", "--output", str(path)]) == 0
    result = json.loads(path.read_text(encoding="utf-8"))
    assert result == run_benchmark(calibration=1, cases=3)
    for arm in result["arms"].values():
        assert arm["conformal"]["accepted"] == 0
        assert arm["rcps"]["accepted"] == 0


@pytest.mark.parametrize("args", [
    {"seed": -1}, {"seed": True}, {"cases": 0}, {"cases": 1.5},
    {"calibration": -5}, {"alpha": 0}, {"risk": 1}, {"delta": float("nan")},
])
def test_invalid_params(args):
    with pytest.raises(ValueError):
        run_benchmark(**args)
