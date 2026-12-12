"""Finite-domain differential checks of the public C boundary.

The independent models below never link the implementation or inspect its
private state. The C++ probe only decodes inputs and copies ABI outputs.
A counterexample includes the exact operation and input needed for replay.
"""

import argparse
from collections import Counter
from dataclasses import dataclass
from decimal import Decimal, ROUND_CEILING
import hashlib
from itertools import combinations, combinations_with_replacement, permutations, product
import json
import math
from pathlib import Path
import random
import subprocess
import sys


OPERATIONS = {"ifc": 1, "claim_dag": 2, "ast_merge": 3, "conformal": 4}


@dataclass
class Case:
    group: str
    request: dict
    expected: object
    relation: str = "equal"

    def wire(self):
        message = json.dumps(self.request, ensure_ascii=True, separators=(",", ":"), allow_nan=False)
        return f"{OPERATIONS[self.group]} {message}\n"

    def valid(self, reply):
        if self.relation == "reject":
            return reply == {"status": 1}
        if reply.get("status") != 0 or "result" not in reply:
            return False
        value = reply["result"]
        if self.relation == "equal":
            return value == self.expected
        if self.relation == "conflict":
            clashes = value["conflicts"]
            return (
                value["merged"] is None
                and bool(clashes)
                and all(item["reason"] and item["symbol"] for item in clashes)
                and any(set(self.expected) <= set(item["variants"]) for item in clashes)
            )
        if self.relation == "graph":
            expected_dead, pairs = self.expected
            dead = value["invalidated"]
            witness = value["mus"]
            if set(dead) != expected_dead or len(dead) != len(expected_dead):
                return False
            if not pairs:
                return witness == []
            # With only binary incompatibilities, the minimal inconsistent
            # sets are exactly the edges induced by surviving vertices.
            return len(witness) == 2 and frozenset(witness) in pairs
        raise ValueError("Unrecognized relation")


def subsets(values):
    for size in range(len(values) + 1):
        yield from combinations(values, size)


def flow_cases():
    owners = ("actor", "peer")
    domains = ("api.test", "cdn.test")
    grants = list(subsets(domains))
    levels = product(owners, ("trusted", "untrusted"), ("public", "internal", "secret"))
    labels = [dict(principal=p, integrity=i, confidentiality=c) for p, i, c in levels]
    for authority, delegated, target in product(grants, grants, domains):
        effective = set(authority) & set(delegated)
        for first, second in product(labels, repeat=2):
            request = dict(principal="actor", domain=target, allow=authority,
                           delegated=delegated, labels=[first, second])
            reason = "allowed" if target in effective else "domain"
            for label in (first, second):
                if reason != "allowed":
                    break
                checks = (
                    ("principal", label["principal"] == "actor"),
                    ("untrusted", label["integrity"] == "trusted"),
                    ("confidential", label["confidentiality"] == "public"),
                )
                reason = next((key for key, ok in checks if not ok), "allowed")
            yield Case("ifc", request, dict(allowed=reason == "allowed", reason=reason))
    for domain in ("*", "API.test", "api.test.", "api.test:443", "api..test", "-api.test",
                   "api.test\n", "api.test/relative", "x" * 64 + ".test", "api.\x00test"):
        request = dict(principal="actor", domain=domain, allow=domains,
                       delegated=domains, labels=labels[:1])
        yield Case("ifc", request, None, "reject")


def reference_closure(seed, dependencies):
    """Compute the least closed superset by intersection, without graph traversal."""
    universe = {"src"} | set(dependencies)
    answer = set(universe)
    for subset in subsets(sorted(universe)):
        candidate = set(subset)
        if seed <= candidate and all(
            child in candidate or not (parents & candidate)
            for child, parents in dependencies.items()
        ):
            answer &= candidate
    return answer


def claim_cases():
    source = "a\u00e9\U0001f4a1\r\nz"
    proof = dict(id="src", source_url="https://source.test/item",
                 fetch_timestamp="2024-02-29T23:59:59Z", source=source,
                 sha256=hashlib.sha256(source.encode()).hexdigest(),
                 byte_start=1, byte_end=7, quote=source[1:3])
    nodes = ("x", "y", "z")
    possible = list(combinations(nodes, 2))
    seeds = [set(s) for s in subsets(("src", *nodes))]
    for arcs in subsets(possible):
        parents = {node: {a for a, b in arcs if b == node} for node in nodes}
        dependencies = {node: dep or {"src"} for node, dep in parents.items()}
        closures = [reference_closure(seed, dependencies) for seed in seeds]
        for conflicts in subsets(possible):
            claims = [
                {"id": node, "text": "Statement " + node,
                 "evidence": [] if parents[node] else ["src"],
                 "requires": sorted(parents[node]),
                 "contradicts": [v for u, v in conflicts if u == node]}
                for node in nodes
            ]
            for seed, closed in zip(seeds, closures):
                pairs = {frozenset(edge) for edge in conflicts if not set(edge) & closed}
                request = dict(evidence=[proof], claims=claims, invalidated=sorted(seed))
                yield Case("claim_dag", request, (closed, pairs), "graph")
    claim = {"id": "x", "text": "Claim", "evidence": ["src"], "requires": [], "contradicts": []}
    for changes in (
        {"byte_start": 2}, {"byte_end": 6}, {"quote": "e"}, {"sha256": "0" * 64},
        {"source": source.replace("\r\n", "\n")}, {"fetch_timestamp": "2023-02-29T23:59:59Z"},
    ):
        request = dict(evidence=[proof | changes], claims=[claim], invalidated=[])
        yield Case("claim_dag", request, None, "reject")
    cycle = [claim | {"id": name, "requires": [dependency]} for name, dependency in zip(nodes, ("z", "x", "y"))]
    yield Case("claim_dag", dict(evidence=[proof], claims=cycle, invalidated=[]), None, "reject")


def merge_cases():
    forms = {
        "cpp": "int {name}() {{ return {number}; }}\n",
        "go": "func {name}() int {{ return {number} }}\n",
        "python": "def {name}():\n    return {number}\n",
        "js": "function {name}() {{ return {number}; }}\n",
    }
    for language, template in forms.items():
        def render(values):
            return "".join(template.format(name=k, number=v) for k, v in zip("abc", values))

        base = render([0, 0, 0])
        # Each declaration may be left alone or assigned to any one writer.
        # All six writer permutations must yield the same byte sequence.
        for assignment in product(range(4), repeat=3):
            branches = [
                {"id": f"writer{i}", "source": render([i if v == i else 0 for v in assignment])}
                for i in range(1, 4)
            ]
            for order in permutations(branches):
                request = dict(language=language, base=base, variants=order)
                yield Case("ast_merge", request, {"merged": render(assignment), "conflicts": []})
        for position in range(3):
            variants = []
            for index in range(3):
                values = [0, 0, 0]
                values[position if index < 2 else (position + 1) % 3] = index + 1
                variants.append({"id": f"writer{index}", "source": render(values)})
            for order in permutations(variants):
                request = dict(language=language, base=base, variants=order)
                yield Case("ast_merge", request, {"writer0", "writer1"}, "conflict")


def calibrated(sample, alpha, score):
    rank = int(((len(sample) + 1) * (1 - Decimal(str(alpha)))).to_integral_value(rounding=ROUND_CEILING))
    threshold = sorted(sample)[rank - 1] if rank <= len(sample) else None
    expected = dict(rank=rank, threshold=threshold, accepted=threshold is not None and score > threshold)
    return Case("conformal", dict(alpha=alpha, calibration=sample, score=score), expected)


def conformal_cases():
    rng = random.Random(42)
    for n in range(1, 101):
        for j in range(1, n + 1):
            boundary = j / (n + 1)
            sample = [rng.randrange(101) / 100 for _ in range(n)]
            for alpha in (boundary, math.nextafter(boundary, 0.0), math.nextafter(boundary, 1.0)):
                yield calibrated(sample, alpha, rng.randrange(101) / 100)

    # Exact random-index experiment. For each fixed multiset all possible
    # held-out indices are equally probable, even when scores are tied.
    for size in range(2, 9):
        for scores in combinations_with_replacement((0, 0.5, 1), size):
            for alpha in (0.01, 0.1, 0.25, 0.5, 0.7, 0.9):
                accepted = 0
                for i, score in enumerate(scores):
                    case = calibrated(scores[:i] + scores[i + 1:], alpha, score)
                    accepted += int(case.expected["accepted"])
                    yield case
                if accepted > Decimal(str(alpha)) * size:
                    raise ArithmeticError("Independent reference violated the rank bound")


def run_batch(executable, pending, counts):
    proc = subprocess.run(
        [executable, "--probe"], input="".join(case.wire() for case in pending),
        capture_output=True, text=True, timeout=90, check=True,
    )
    lines = proc.stdout.splitlines()
    if len(lines) != len(pending):
        raise ValueError(f"Received {len(lines)} results for {len(pending)} requests")
    for case, raw in zip(pending, lines):
        reply = json.loads(raw)
        if not case.valid(reply):
            raise ValueError(f"Reproduce with {case.wire()}Expected {case.expected!r}, received {reply!r}")
        counts[case.group] += 1


def check(build_dir):
    binary = (build_dir / "abi_vectors_test").resolve(strict=True)
    totals = Counter()
    for generate in (flow_cases, claim_cases, merge_cases, conformal_cases):
        pending = []
        for case in generate():
            pending.append(case)
            if len(pending) == 1024:
                run_batch(binary, pending, totals)
                pending.clear()
        if pending:
            run_batch(binary, pending, totals)
    if set(totals) != set(OPERATIONS):
        raise RuntimeError("An entire model produced no cases")
    return {
        "status": "PASS", "total": sum(totals.values()), "checks": dict(totals),
        "scope": "Finite domains for labels, directed support, structural edits and score ranks. "
                 "Exhaustive over the declared small domains plus seeded decimal boundary checks.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--build-dir", type=Path, required=True)
    args = parser.parse_args()
    try:
        report = check(args.build_dir)
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as exc:
        print(str(exc), file=sys.stderr)
        return 1
    print(json.dumps(report, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main())
