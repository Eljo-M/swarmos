# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Strict boundaries for process output and persisted kernel evidence."""

import hashlib
import json
import math
from statistics import median
import xml.etree.ElementTree as ET


SEEDS = {"storage": 16, "ifc": 64, "merge_mus": 64}
ORACLES = {"ifc", "claim_dag", "ast_merge", "conformal"}
LANGUAGES = {"cpp", "go", "python", "js"}
MODULES = ("core", "storage", "memory", "sandbox", "merge_claim_dst", "abi_cli_bench")


class InvalidEvidence(ValueError):
    """A producer returned malformed, inconsistent or incomplete evidence."""


def require(condition, message):
    if not condition:
        raise InvalidEvidence(message)


def read_object(text):
    def pairs(entries):
        obj = {}
        for key, value in entries:
            require(key not in obj, f"Repeated JSON field {key!r}")
            obj[key] = value
        return obj

    def number(token):
        value = float(token)
        require(math.isfinite(value), "Non-finite JSON number")
        return value

    result = json.loads(text, object_pairs_hook=pairs, parse_float=number, parse_constant=number)
    require(isinstance(result, dict), "Expected one JSON object")
    return result


def field(data, path):
    for part in path.split("."):
        require(isinstance(data, dict) and part in data, f"Missing {path}")
        data = data[part]
    return data


def count(data, path, *, minimum=0, maximum=None):
    value = field(data, path)
    require(type(value) is int and value >= minimum, f"Invalid integer {path}")
    require(maximum is None or value <= maximum, f"Integer out of range {path}")
    return value


def metric(data, path, *, ratio=False, allow_zero=False):
    value = field(data, path)
    require(type(value) in (int, float) and math.isfinite(value), f"Invalid metric {path}")
    if ratio:
        require(0 <= value <= 1, f"Fraction out of range {path}")
    elif allow_zero:
        require(value >= 0, f"Negative measurement {path}")
    else:
        require(value > 0, f"Nonpositive measurement {path}")
    return value


def equal_ratio(data, path, numerator, denominator, fraction=False):
    value = metric(data, path, ratio=fraction)
    require(math.isclose(value, numerator / denominator, rel_tol=1e-8, abs_tol=1e-12),
            f"Ratio disagrees with measured inputs for {path}")


def validate_samples(data, path, repetitions, *, summary=None):
    series = field(data, path)
    samples = field(series, "samples")
    require(isinstance(samples, list) and len(samples) == repetitions,
            f"Wrong trial count for {path}")
    require(all(type(x) in (int, float) and math.isfinite(x) and x > 0 for x in samples),
            f"Invalid raw observations for {path}")
    middle = median(samples)
    expected = {
        "min": min(samples),
        "median": middle,
        "max": max(samples),
        "median_absolute_deviation": median(abs(x - middle) for x in samples),
    }
    for key, expected_value in expected.items():
        value = metric(series, key, allow_zero=(key == "median_absolute_deviation"))
        require(math.isclose(value, expected_value, rel_tol=1e-10, abs_tol=1e-12),
                f"{path}.{key} disagrees with raw trials")
    if summary is not None:
        require(math.isclose(metric(data, summary), middle, rel_tol=1e-10),
                f"{summary} disagrees with the median of {path}")


def validate_benchmarks(report, seed, repetitions):
    require(count(report, "schema_version") == 1, "Unsupported benchmark schema")
    require(count(report, "seed") == seed, "Benchmark seed differs from request")
    require(count(report, "repetitions") == repetitions, "Benchmark repetition mismatch")
    require(isinstance(field(report, "clock"), str) and report["clock"], "Missing clock")
    for ring in ("spsc", "mpsc"):
        median = metric(report, f"ipc.{ring}.p50_ns")
        high = metric(report, f"ipc.{ring}.p99_ns")
        require(high >= median, f"Inverted {ring} percentiles")
        group = field(report, f"ipc.{ring}")
        total = count(group, "messages_per_trial", minimum=1) * repetitions
        require(count(group, "messages_measured") == total, f"Inconsistent {ring} message count")
        for name in ("trial_p50_ns", "trial_p99_ns", "messages_per_second"):
            validate_samples(group, name, repetitions)
    for group, name, detail in (
        ("policy_vm", "ns_per_op", "trial_ns_per_op"),
        ("hybrid_index", "qps", "trial_qps"),
        ("mus", "solve_ms", "trial_ms"),
        ("conformal", "fit_us", "trial_fit_us"),
        ("conformal", "decision_ns", "trial_decision_ns"),
        ("speculative_cache", "uncached_ms", "trial_uncached_ms"),
        ("speculative_cache", "demand_only_ms", "trial_demand_only_ms"),
        ("speculative_cache", "inclusive_ms", "trial_inclusive_ms"),
        ("speculative_cache", None, "trial_warmed_demand_ms"),
        ("macro", "operations_per_second", "trial_operations_per_second"),
    ):
        validate_samples(field(report, group), detail, repetitions, summary=name)
    index = field(report, "hybrid_index")
    slots = count(index, "reference_slots", minimum=1)
    hits = count(index, "relevant_hits", maximum=slots)
    equal_ratio(index, "recall_at_10", hits, slots, fraction=True)
    cache = field(report, "speculative_cache")
    demands = count(cache, "demands", minimum=1)
    served = count(cache, "demand_hits", maximum=demands)
    equal_ratio(cache, "hit_rate", served, demands, fraction=True)
    elapsed = metric(cache, "inclusive_ms")
    equal_ratio(cache, "speedup", metric(cache, "uncached_ms"), elapsed)
    equal_ratio(cache, "cache_relative_speedup", metric(cache, "demand_only_ms"), elapsed)


def validate_fault(report, suite, seed, size):
    require(field(report, "suite") in (suite, "dst_" + suite), f"Wrong {suite} suite")
    require(count(report, "seed") == seed, f"{suite} started at the wrong seed")
    require(count(report, "seeds", minimum=1) == size, f"{suite} seed count changed")
    require(count(report, "passed") == size, f"{suite} incomplete or failed")
    if "failed" in report:
        require(count(report, "failed") == 0, f"{suite} reports failures")
    # A successful process exit and a seed counter alone cannot show that
    # the intended faults were injected or that clean controls still worked.
    if suite == "ifc":
        for attempts, successes in (("attacks", "blocked"), ("controls", "accepted")):
            require(count(report, attempts, minimum=size) == count(report, successes),
                    f"Partial IFC coverage for {attempts}")
        for counter in ("label_checks", "mixed_provenance", "implicit_flows",
                        "transfers", "denied_expansions"):
            count(report, counter, minimum=1)
    elif suite == "storage":
        for counter, per_seed in (("torn_writes", 3), ("complete_writes", 1),
                                  ("journal_rollbacks", 4), ("rejected_frames", 3),
                                  ("rejected_restores", 2), ("isolation_checks", 1)):
            require(count(report, counter) == per_seed * size, f"Incomplete storage phase {counter}")
        count(report, "discarded_bytes", minimum=3 * size)
    elif suite == "merge_mus":
        successful = count(report, "successful_merges", minimum=size)
        conflicts = count(report, "conflicts", minimum=size)
        require(successful + conflicts == count(report, "permutations"), "Incomplete merge cases")
        require(count(report, "formulas") == 2 * size, "Missing cycle comparison")
        require(count(report, "minimal_cores") == size, "Missing minimal core")
        count(report, "clause_deletions", minimum=size)
        count(report, "invalidation_checks", minimum=size)
    else:
        raise InvalidEvidence("Unknown simulation suite")


def validate_oracles(report):
    require(field(report, "status") == "PASS", "Independent model check failed")
    checks = field(report, "checks")
    require(isinstance(checks, dict) and set(checks) == ORACLES, "Incomplete model coverage")
    expected = sum(count(checks, name, minimum=1) for name in ORACLES)
    require(expected == count(report, "total"), "Model check total inconsistent")
    require(isinstance(field(report, "scope"), str) and report["scope"].strip(),
            "Missing finite model scope")


def ctest_summary(xml_file, required):
    """Reject partial suites, skipped tests and unsuccessful process statuses."""
    tree = ET.parse(xml_file).getroot()
    require(tree.tag == "testsuite", "Expected CTest JUnit testsuite")
    for key in ("failures", "errors", "disabled", "skipped"):
        require(int(tree.get(key, "0")) == 0, f"CTest reports {key}")
    tests = {}
    for row in tree.findall("testcase"):
        name = row.get("name")
        require(name and name not in tests, "Missing or duplicate test name")
        require(row.get("status") == "run", f"{name} did not run")
        for tag in ("skipped", "failure", "error"):
            require(row.find(tag) is None, f"{name} has status {tag}")
        elapsed = float(row.attrib["time"])
        require(math.isfinite(elapsed) and elapsed >= 0, f"Invalid duration for {name}")
        tests[name] = elapsed
    require(len(tests) == int(tree.attrib["tests"]) > 0, "Invalid CTest row count")
    require(set(tests) == set(required),
            f"CTest differs from source tree: {sorted(set(tests) ^ set(required))}")
    guard = tree.find("testcase[@name='egress_guard_test']")
    require(guard is not None, "Missing egress controls")
    egress = read_object(guard.findtext("system-out", ""))
    report = {"passed": len(tests), "seconds_by_test": tests, "egress": egress}
    validate_ctest(report, required)
    return report


def validate_ctest(report, required):
    samples = field(report, "seconds_by_test")
    require(isinstance(samples, dict) and set(samples) == set(required), "CTest missing coverage")
    require(count(report, "passed", minimum=1) == len(samples), "CTest pass count inconsistent")
    for name in samples:
        metric(samples, name, allow_zero=True)
    egress = field(report, "egress")
    attacks = count(egress, "attacks", minimum=1)
    count(egress, "indirect", minimum=1, maximum=attacks)
    require(count(egress, "blocked") == attacks, "Egress attack escaped")
    require(count(egress, "accepted") == count(egress, "controls", minimum=1),
            "Clean outbound traffic was blocked")


def unit_tests(root):
    names = [p.stem for module in MODULES for extension in ("*_test.cpp", "*_test.c")
             for p in (root / "engine" / module).glob(extension) if not p.name.startswith("dst_")]
    require(len(names) == len(set(names)) > 0, "Ambiguous or empty set of native tests")
    return sorted(names)


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def source_fingerprint(root):
    """Hash input files with LF normalization so Git checkouts agree across hosts."""
    entries = {}
    for area in ("engine", "contracts", "eval/kernel_formal"):
        for path in (root / area).rglob("*"):
            relative = path.relative_to(root)
            if any(part.startswith(("build-", "cmake-build-")) or part in
                   ("build", "CMakeFiles", "__pycache__", ".pytest_cache", ".venv", ".git")
                   for part in relative.parts[:-1]):
                continue
            if path.name != "CMakeLists.txt" and path.suffix not in (
                ".hpp", ".h", ".cpp", ".c", ".cmake", ".py", ".md", ".json", ".sha256"
            ):
                continue
            if not path.is_file():
                continue
            require(not path.is_symlink(), f"Symlink in source tree {relative}")
            content = path.read_bytes().replace(b"\r\n", b"\n")
            entries[relative.as_posix()] = hashlib.sha256(content).hexdigest()
    require(entries, "Empty kernel source tree")
    manifest = json.dumps(entries, separators=(",", ":"), sort_keys=True).encode("utf-8")
    return {"sha256": hashlib.sha256(manifest).hexdigest(),
            "format": "SHA-256 of compact sorted JSON path-to-SHA-256 map, LF-normalized",
            "files": len(entries)}


def validate_verification(root, verification, seed, sizes):
    contracts = field(verification, "contracts")
    require(count(contracts, "abi_version") == 1 and count(contracts, "schemas") == 5,
            "Contract coverage mismatch")
    require(field(contracts, "headers_compiled") == ["C11", "C++20"], "Header check missing")
    count(contracts, "accepted", minimum=1)
    count(contracts, "rejected", minimum=1)
    manifest = (root / "contracts/v1.sha256").read_bytes().replace(b"\r\n", b"\n")
    require(field(contracts, "manifest_sha256_lf") == hashlib.sha256(manifest).hexdigest(),
            "Contract manifest differs from checkout")
    languages = field(verification, "languages.compiled_and_ran")
    require(isinstance(languages, list) and len(languages) == len(LANGUAGES)
            and set(languages) == LANGUAGES, "Language compiler checks incomplete")
    validate_ctest(field(verification, "ctest"), unit_tests(root))
    validate_oracles(field(verification, "model"))
    matrix = field(verification, "fault_matrix")
    require(isinstance(matrix, dict) and set(matrix) == set(SEEDS), "Incomplete fault matrix")
    for suite, size in sizes.items():
        validate_fault(matrix[suite], suite, seed, size)
