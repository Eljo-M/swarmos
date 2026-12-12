import json
import math
from pathlib import Path

import pytest

from conformal_calibrate import calibrate_rcps, evaluate, main, split_conformal


def test_wire_vector():
    file = Path(__file__).resolve().parents[2] / "contracts" / "vectors.json"
    vector = json.loads(file.read_text(encoding="utf-8"))["conformal_gate"]
    assert evaluate(json.dumps(vector["request"]).encode()) == vector["response"]
    for side, pointer, replacement in vector["reject"]:
        if side != "request":
            continue
        request = vector["request"].copy()
        request["calibration"] = request["calibration"].copy()
        field, *index = pointer[1:].split("/")
        if index:
            request[field][int(index[0])] = replacement
        else:
            request[field] = replacement
        with pytest.raises(ValueError):
            evaluate(json.dumps(request).encode())


def test_exact_boundary():
    scores = [i / 10 for i in range(1, 10)]
    result = split_conformal(scores, 0.7, 0.3)
    assert result == dict(rank=3, threshold=0.3, accepted=False)
    assert split_conformal(scores, 0.7, math.nextafter(0.3, 1))["accepted"]
    assert split_conformal(scores, math.nextafter(0.7, 0), 0.3)["rank"] == 4
    assert split_conformal([0], 0.05, 1) == dict(rank=2, threshold=None, accepted=False)
    assert split_conformal([0], 1e-300, 1)["threshold"] is None
    assert split_conformal([0, 1], 0.9999999, 0)["accepted"] is False


@pytest.mark.parametrize("population", [
    [i / 10 for i in range(10)],
    [0, 0.5, 0.5, 0.5, 0.9, 1, 1],
    [1] * 5,
])
def test_exchangeable_positions(population):
    for alpha in (0.05, 0.1, 0.2, 0.5, 0.7, 0.95):
        decisions = [
            split_conformal(population[:i] + population[i + 1:], alpha, x)
            for i, x in enumerate(population)
        ]
        accepted = sum(d["accepted"] for d in decisions)
        assert accepted / len(population) <= alpha
        if len(set(population)) == len(population):
            assert accepted == len(population) - decisions[0]["rank"]


@pytest.mark.parametrize("raw", [
    b'{"alpha":0.1,"alpha":0.2,"score":1,"calibration":[0]}',
    b'{"alpha":0.1,"score":1,"calibration":[true]}',
    b'{"alpha":0.1,"score":1,"calibration":[NaN]}',
    b'{"alpha":0.1,"score":1,"calibration":[1e900]}',
    b'{"alpha":0.1,"score":1,"calibration":[0],"label":true}',
    b'{"alpha":0.1,"score":"1","calibration":[0]}',
    b'[]', b'{} {}', b'\xff',
])
def test_reject_invalid_wire(raw):
    with pytest.raises(ValueError):
        evaluate(raw)


def test_rcps_selects_most_coverage_within_bound():
    scores = [0.95] * 100 + [0.65] * 99 + [0.6] * 50
    labels = [True] * 198 + [False] * 51
    result = calibrate_rcps(scores, labels, [0.0, 0.6, 0.8, 0.95], risk=0.06)
    assert result["threshold"] == 0.6
    assert result["coverage"] == 199 / 249
    empty, perfect, chosen, all_rows = result["certificates"]
    assert empty["accepted"] == 0 and not empty["certified"]
    assert empty["empirical_risk"] is None and empty["upper_risk"] == 1
    assert perfect["upper_risk"] == pytest.approx(1 - (0.05 / 4) ** (1 / 100))
    assert chosen["errors"] == 1
    assert chosen["empirical_risk"] < chosen["upper_risk"] < result["risk"]
    assert not all_rows["certified"]
    duplicate = calibrate_rcps(scores[::-1], labels[::-1], [0.6, 0.8, 0, 0.95, 0.6], risk=0.06)
    assert duplicate == result


def test_rcps_bound_against_exact_binomial_tail():
    # Enumerate all possible error counts without a simulation or seed.
    n = 40
    bounds = [
        calibrate_rcps([1] * n, [False] * k + [True] * (n - k), [0.2])["certificates"][0]["upper_risk"]
        for k in range(n + 1)
    ]
    for p in (0.01, 0.1, 0.3, 0.7, 0.99):
        failure = sum(
            math.comb(n, k) * p ** k * (1 - p) ** (n - k)
            for k, bound in enumerate(bounds) if bound < p
        )
        assert failure <= 0.05


def test_rcps_insufficient_support_and_no_certified_rule():
    for labels in ([True], [False] * 100):
        result = calibrate_rcps([1] * len(labels), labels, [0, 0.5], delta=0.01)
        assert result["threshold"] is None
        assert result["coverage"] == 0.0
        assert result["upper_risk"] is None


@pytest.mark.parametrize("invalid", [
    {"scores": None}, {"supported": [1]}, {"supported": [True, False]},
    {"thresholds": []}, {"thresholds": [True]}, {"risk": 0}, {"delta": 1},
    {"scores": [math.nan]}, {"thresholds": [0.1] * 4097},
])
def test_rcps_rejects_malformed_input(invalid):
    kwargs = dict(scores=[0.9], supported=[True], thresholds=[0])
    with pytest.raises(ValueError):
        calibrate_rcps(**(kwargs | invalid))


def test_cli_atomic_and_deterministic(tmp_path, capsys):
    source = tmp_path / "input.json"
    target = tmp_path / "results" / "gate.json"
    source.write_bytes(b'{"alpha":0.5,"score":1,"calibration":[0]}')
    args = [str(source), "--output", str(target)]
    for _ in range(2):
        assert main(args) == 0
        assert target.read_bytes() == b'{"accepted":true,"rank":1,"threshold":0.0}\n'
    assert main([str(source), "--output", str(source)]) == 2
    source.write_bytes(b"{}")
    assert main(args) == 2
    assert target.read_bytes() == b'{"accepted":true,"rank":1,"threshold":0.0}\n'
    source.write_bytes(b'{"scores":[1],"supported":[false],"thresholds":[0.1]}')
    assert main(["--rcps", str(source)]) == 0
    assert json.loads(capsys.readouterr().out)["threshold"] is None
