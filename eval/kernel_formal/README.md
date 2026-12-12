# Kernel verification and measurements

Run from the repository root on a Linux filesystem. Use Python 3.10 or newer with jsonschema 4, CMake 3.22 or newer, Ninja, C11 and C++20 compilers, pkg-config, the OpenSSL and libseccomp development packages, nlohmann_json 3.10+, Go, Node.js and the system Python interpreter. The process tests require Landlock ABI 3 and seccomp. Use the same checkout for the build and the runner.

## Produce a report

```sh
cmake -S engine -B engine/build/release -G Ninja -DCMAKE_BUILD_TYPE=Release
cmake --build engine/build/release --parallel 4
python3 -B eval/kernel_formal/run.py --build-dir engine/build/release --output results/kernel_benchmarks.json
python3 -B eval/kernel_formal/run.py --check-report results/kernel_benchmarks.json
```

Build all targets again after a source change. The runner checks the configured source root and hashes the archive, test binaries, simulations and benchmark before and after the run. Those hashes identify the inputs that were present. They cannot prove that a stale binary was rebuilt from the current sources. For independent verification, use a clean build directory.

The default run starts each simulation at seed 42. It visits 16 storage seeds, 64 information-flow seeds and 64 merge and contradiction seeds. The counts are separate because the storage test does real filesystem work. All intervals include the first seed. Every invocation must report the requested suite, starting seed, seed count and an equal pass count. To replay one seed across all three suites, run the following command.

```sh
python3 -B eval/kernel_formal/run.py --build-dir engine/build/release --verify-only --seed 42 --seeds 1
```

For a single simulation, call its executable directly. For example, run `engine/build/release/dst_storage --seed 42 --seeds 1`. Record the suite, seed and source fingerprint alongside any failure.

## Verify with diagnostics

```sh
cmake -S engine -B engine/build/asan-ubsan -G Ninja -DCMAKE_BUILD_TYPE=Debug -DSWARMOS_SANITIZE=ON
cmake --build engine/build/asan-ubsan --parallel 4
ASAN_OPTIONS=halt_on_error=1:detect_leaks=1 UBSAN_OPTIONS=halt_on_error=1:print_stacktrace=1 \
  python3 -B eval/kernel_formal/run.py --build-dir engine/build/asan-ubsan --verify-only
```

Verification runs the ABI lock check, the non-simulation CTest suite, the finite-domain reference models, compiler checks of fixed merge programs and the fault matrix. The explicit seed runs replace the simulation label in CTest. The reference models compare public responses with independent calculations for the domains enumerated in `model_check.py`. This is bounded evidence. Inputs outside those domains, new execution environments and different workloads require separate checks.

## Read evidence

- `verification.ctest` records individual durations in seconds and outbound attack and control counts. Its `receipt_mutation` section partitions one-bit changes by signed field and records positive controls. The `chaos` section reconciles concurrent jobs with delivered, denied and rolled back operations. The runner rejects skipped, missing and failing tests.
- `verification.model` records counts for information flow, claim invalidation, merge and conformal decisions. `verification.languages` lists the four compiled and executed examples.
- `verification.fault_matrix` retains each simulation's JSON counters. `artifact_sha256` identifies the actual native inputs.
- `benchmarks` contains the unmodified benchmark JSON. The default is five trials after warmup. Select 1 to 25 trials with `--repetitions`. The validator recomputes medians, ranges, median absolute deviations, hit rate, recall and both speedup ratios. IPC percentiles pool message samples and can differ from the median of per-trial percentiles.
- Cache speedup divides uncached duration by total duration including speculative work. Cache-relative speedup uses demand-only caching as the baseline. Values below one mean the measured run took longer. Review CPU affinity, system load and the trial spread before comparing machines.
- `benchmarks.async_prefetch` retains paired serial observations and the concurrent simulated latency sweep. The serial overhead is the percentage change in median elapsed time. Concurrent p50 and p95 use nearest ranks over measured foreground requests. Total elapsed time includes review delays and draining worker tasks. The validator recomputes ratios and checks result equality without a hardware-dependent performance cutoff.
- `benchmarks.aci` measures abstention among labeled unsupported cases. The validator checks fixed and adaptive coverage in each window, reconstructs the adaptive level from cumulative errors and checks the full-stream error bound. Short windows can fall below the target even when the stream passes.
- Each `cdf.percentile_ns` contains the minimum followed by nearest-rank percentiles 1 through 100. IPC uses individual message latencies. Policy samples divide elapsed batch time by `cdf_batch_size`. The `ifc_matrix` entries count denied requests for each label and request field, including the clean control row.
- The source fingerprint covers kernel, contract and verification files with normalized line endings. It excludes build products and private coordination state. Keep the exported JSON outside those source directories.

A failed command or inconsistent measurement stops publication. A successful run writes a temporary file, flushes it and atomically replaces the destination. A failed run can leave an older report in place. Check the exit status and report timestamp. `--check-report` checks internal consistency and the current source fingerprint without executing binaries. It does not authenticate the author or independently repeat the measurements.

## Exercise evidence validation

```sh
ctest --test-dir engine/build/release -LE '^simulation$' --output-junit /tmp/swarmos-units.xml
KERNEL_JUNIT=/tmp/swarmos-units.xml \
KERNEL_BENCH_EXECUTABLE=engine/build/release/swarmos-kernel-bench \
KERNEL_REPORT=results/kernel_benchmarks.json \
python3 -B eval/kernel_formal/test_evidence.py -v
```

The three environment variables select integration tests that mutate copies of real measurements in memory. Without them, the standalone checks still cover strict decoding, incomplete evidence, line endings and output replacement.
