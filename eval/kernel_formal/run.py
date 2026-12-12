# SPDX-License-Identifier: MIT
# Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
"""Verify the native kernel and atomically export measured Release evidence."""

import argparse
import datetime as dt
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

from evidence import (
    SEEDS, InvalidEvidence, count, ctest_summary, field, read_object, require,
    sha256, source_fingerprint, unit_tests, validate_benchmarks, validate_fault,
    validate_verification,
)

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
BENCH = "swarmos-kernel-bench"


def utc_now():
    return dt.datetime.now(dt.timezone.utc).isoformat(timespec="seconds")


def command(argv, timeout=300):
    """Run argv without shell expansion or interactive input."""
    proc = subprocess.run(
        argv, cwd=ROOT, stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8",
        errors="strict", timeout=timeout, check=False,
    )
    if proc.returncode:
        excerpt = (proc.stdout + "\n" + proc.stderr).strip()[-4000:]
        raise InvalidEvidence(f"{Path(argv[0]).name} exited {proc.returncode}\n{excerpt}")
    return proc.stdout


def cmake_details(build):
    entries = {}
    for line in (build / "CMakeCache.txt").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith(("//", "#")):
            continue
        name, sep, value = line.partition("=")
        if sep:
            entries[name.partition(":")[0]] = value
    require(Path(entries["CMAKE_HOME_DIRECTORY"]).resolve() == ROOT / "engine",
            "CMake source and verifier checkout differ")
    require(entries["BUILD_TESTING"].upper() in ("TRUE", "YES", "ON", "1"),
            "Reconfigure with BUILD_TESTING enabled")
    compiler = entries["CMAKE_CXX_COMPILER"]
    return {
        "configuration": entries["CMAKE_BUILD_TYPE"],
        "sanitized": entries["SWARMOS_SANITIZE"].upper() in ("ON", "YES", "TRUE", "1"),
        "compiler": command([compiler, "--version"]).splitlines()[0],
        "cmake": command(["cmake", "--version"]).splitlines()[0],
        "generator": entries["CMAKE_GENERATOR"],
    }


def environment(build):
    cpu = platform.machine()
    info = Path("/proc/cpuinfo")
    if info.is_file():
        for line in info.read_text(encoding="utf-8").splitlines():
            name, _, value = line.partition(":")
            if name.strip().lower() == "model name":
                cpu = value.strip()
                break
    release = platform.freedesktop_os_release() if hasattr(platform, "freedesktop_os_release") else {}
    return {
        "system": platform.system(),
        "distribution": release.get("PRETTY_NAME", platform.system()),
        "kernel": platform.release(),
        "architecture": platform.machine(),
        "cpu": cpu,
        "logical_cpus": os.cpu_count(),
        "available_cpus": len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count(),
        "python": platform.python_version(),
        **cmake_details(build),
    }


def artifacts(build, benchmark):
    files = ["libswarmos_kernel.a", *unit_tests(ROOT), *("dst_" + suite for suite in SEEDS)]
    if benchmark:
        files.append(BENCH)
    result = {}
    for name in sorted(files):
        file = build / name
        require(file.is_file() and file.stat().st_size > 0, f"Build is missing {name}")
        result[name] = sha256(file)
    return result


def ctest(build):
    # Run the simulation binaries separately below with explicit seed intervals.
    with tempfile.TemporaryDirectory(prefix="swarmos-ctest-") as temp:
        report = Path(temp) / "tests.xml"
        command(["ctest", "--test-dir", build, "--no-tests=error", "--output-on-failure",
                 "--output-junit", report, "-LE", "^simulation$"], timeout=900)
        return ctest_summary(report, unit_tests(ROOT))


def fault_matrix(build, seed, sizes):
    result = {}
    for suite, size in sizes.items():
        binary = build / ("dst_" + suite)
        try:
            raw = command([binary, "--seed", str(seed), "--seeds", str(size)], timeout=900)
            result[suite] = read_object(raw)
            validate_fault(result[suite], suite, seed, size)
        except (ValueError, OSError, subprocess.SubprocessError) as exc:
            raise InvalidEvidence(
                f"Reproduce with {binary.name} --seed {seed} --seeds {size}\n{exc}"
            ) from exc
    return result


def verify(build, seed, sizes):
    py = [sys.executable, "-B"]
    result = {
        "contracts": read_object(command([*py, ROOT / "contracts/verify.py"])),
        "ctest": ctest(build),
        "model": read_object(command([*py, HERE / "model_check.py", "--build-dir", build])),
        "languages": read_object(command([*py, ROOT / "engine/abi_cli_bench/check_languages.py", build])),
        "fault_matrix": fault_matrix(build, seed, sizes),
    }
    validate_verification(ROOT, result, seed, sizes)
    return result


def measure(build, seed, repetitions):
    raw = command([build / BENCH, "--seed", str(seed), "--repetitions", str(repetitions)], timeout=900)
    report = read_object(raw)
    validate_benchmarks(report, seed, repetitions)
    return report


def validate_report(report):
    """Validate a saved report against its source checkout without running executables."""
    require(count(report, "schema_version") == 1, "Unsupported evidence version")
    require(field(report, "status") == "PASS", "Unsuccessful verification")
    require(field(report, "source") == source_fingerprint(ROOT), "Source fingerprint changed")
    mode = field(report, "mode")
    require(mode in ("measurement", "verification"), "Unknown run mode")
    seed = count(report, "parameters.seed", maximum=2**32 - 1)
    sizes = field(report, "parameters.seeds")
    require(isinstance(sizes, dict) and set(sizes) == set(SEEDS), "Missing seed ranges")
    for name in sizes:
        size = count(sizes, name, minimum=1, maximum=10000)
        require(seed + size <= 2**32, "Seed range exceeds 32 bits")
    validate_verification(ROOT, field(report, "verification"), seed, sizes)
    digests = field(report, "artifact_sha256")
    for name in ("libswarmos_kernel.a", *unit_tests(ROOT), *("dst_" + s for s in SEEDS)):
        require(name in digests, f"Missing artifact hash for {name}")
    for digest in digests.values():
        require(isinstance(digest, str) and len(digest) == 64
                and all(c in "0123456789abcdef" for c in digest), "Malformed artifact digest")
    if mode == "measurement":
        require(BENCH in digests, "Missing benchmark digest")
        require(field(report, "environment.configuration") == "Release" and
                field(report, "environment.sanitized") is False, "Expected unsanitized Release")
        repetitions = count(report, "parameters.repetitions", minimum=1, maximum=25)
        validate_benchmarks(field(report, "benchmarks"), seed, repetitions)
    else:
        require("benchmarks" not in report, "Verification-only report contains benchmarks")


def collect(build, seed, sizes, repetitions, benchmark):
    started = time.monotonic_ns()
    build = build.resolve(strict=True)
    host = environment(build)
    if benchmark:
        require(host["configuration"] == "Release" and not host["sanitized"],
                "Benchmarks require unsanitized Release. Use --verify-only for other builds")
    report = {
        "schema_version": 1,
        "mode": "measurement" if benchmark else "verification",
        "started_utc": utc_now(),
        "environment": host,
        "source": source_fingerprint(ROOT),
        "parameters": {"seed": seed, "seeds": sizes},
        "artifact_sha256": artifacts(build, benchmark),
    }
    report["verification"] = verify(build, seed, sizes)
    if benchmark:
        report["parameters"]["repetitions"] = repetitions
        report["benchmarks"] = measure(build, seed, repetitions)
    require(report["artifact_sha256"] == artifacts(build, benchmark), "Build changed during verification")
    report["elapsed_ns"] = time.monotonic_ns() - started
    report["completed_utc"] = utc_now()
    report["status"] = "PASS"
    validate_report(report)
    return report


def atomic_json(destination, data):
    text = json.dumps(data, allow_nan=False, sort_keys=True, indent=2) + "\n"
    destination.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", newline="\n",
                                         dir=destination.parent, prefix=".kernel-",
                                         suffix=".tmp", delete=False) as f:
            temporary = Path(f.name)
            f.write(text)
            f.flush()
            os.fsync(f.fileno())
        os.replace(temporary, destination)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def arguments():
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_mutually_exclusive_group(required=True)
    modes.add_argument("--build-dir", type=Path, help="Existing CMake build directory")
    modes.add_argument("--check-report", type=Path, help="Check saved evidence without running tests")
    parser.add_argument("--output", type=Path, help="Atomic JSON output, otherwise stdout")
    parser.add_argument("--verify-only", action="store_true", help="Skip benchmarking")
    parser.add_argument("--seed", type=int, default=42, help="First seed of each interval")
    parser.add_argument("--seeds", type=int, help="Override all three simulation counts")
    parser.add_argument("--repetitions", type=int, default=5, help="Native benchmark trials")
    args = parser.parse_args()
    if args.check_report:
        if args.output or args.verify_only:
            parser.error("--check-report cannot write results")
        return args
    if args.seeds is not None and not 1 <= args.seeds <= 10000:
        parser.error("--seeds must be in 1..10000")
    if not 1 <= args.repetitions <= 25:
        parser.error("--repetitions must be in 1..25")
    args.sizes = {suite: args.seeds or size for suite, size in SEEDS.items()}
    if args.seed < 0 or args.seed + max(args.sizes.values()) > 2**32:
        parser.error("Requested interval falls outside unsigned 32-bit seeds")
    if args.output:
        if args.output.suffix.lower() != ".json":
            parser.error("Choose a .json report path")
        if args.verify_only and args.output.name == "kernel_benchmarks.json":
            parser.error("Use a separate file for verification-only reports")
        for source in ("engine", "contracts", "eval/kernel_formal"):
            if args.output.resolve().is_relative_to(ROOT / source):
                parser.error("Save evidence outside the fingerprinted source tree")
    return args


def main():
    args = arguments()
    try:
        if args.check_report:
            report = read_object(args.check_report.read_bytes())
            validate_report(report)
            print(json.dumps({"validated": report["mode"], "source_sha256": report["source"]["sha256"]}))
            return 0
        report = collect(args.build_dir, args.seed, args.sizes, args.repetitions,
                         not args.verify_only)
        if args.output:
            atomic_json(args.output, report)
            print(json.dumps({"mode": report["mode"], "sha256": sha256(args.output),
                              "status": report["status"], "seeds": sum(args.sizes.values())}))
        else:
            print(json.dumps(report, sort_keys=True, indent=2, allow_nan=False))
        return 0
    except (OSError, ValueError, OverflowError, TypeError, KeyError, ET.ParseError,
            subprocess.SubprocessError) as exc:
        print(f"Kernel evidence rejected: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
