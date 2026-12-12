# SwarmOS benchmarks

Three experiments answer different questions. The Go driver times fixed coding and research workflows. The hidden-profile experiment measures how counting shared evidence and seeking counter-evidence change decisions. Calibration measures the tradeoff between answering and abstaining. The synthetic results below describe the specified data generator and scoring rules. They do not estimate live model accuracy or external retrieval performance.

## Native end-to-end timings

The [raw report](results/e2e_benchmarks.json) contains ten paired samples from a Linux x86-64 WSL2 guest with 32 logical CPUs, Go 1.22.2, Python 3.12.3 and the Release build of ABI v1. It records source hashes, the merged program digest and the last research outcome. The control plane was built from `ea6d237` and linked against kernel `ee51b86`.

| Workload | Minimum (ms) | Median (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Merge, compile and test | 236.173 | 255.904 | 314.811 |
| Review conflicting records and checkpoint | 6.768 | 10.517 | 12.471 |

Every coding run produced the same merged program. The research case returned `CONTESTED` as expected. With only ten observations, p95 is the slowest recorded run. These figures describe a local fixture with a warmable compiler cache. They exclude network retrieval and inference.

## Kernel measurements

The [kernel report](results/kernel_benchmarks.json) was measured on a separate Linux x86-64 WSL2 workstation with 16 available CPUs. The Release build used GCC 13.3. Each benchmark discarded one warmup and took the median of 7 measured trials, except for pooled queue latencies. The end-to-end and kernel timings use different machines and workloads.

| Workload | Measured result | Scope |
| --- | ---: | --- |
| Integrated kernel workload | 11,295.3 jobs/s | 128 jobs per trial, one thread, corpus and policy built before timing |
| Hybrid search | 12,469.6 queries/s | 2,048 documents, 128 queries, recall@10 of 98.125% against exhaustive scoring |
| Policy evaluation | 28.46 ns/request | 524,288 requests per trial, four rules |
| Minimal conflict | 0.458 ms/solve | 102 clauses, checked each deletion |
| Single producer queue | 1,745 ns median | 2,266 ns p99, pooled messages |
| Multiple producer queue | 581 ns median | 9,463 ns p99, pooled messages |

Queue latency includes waiting and retries from the first enqueue attempt to dequeue. The integrated workload combines scheduling, queue transfer, policy evaluation, retrieval, evidence hashing, claim checks and egress decisions. It does not invoke an external service.

### Is speculative caching worthwhile?

| Mode | Median time | Demand hit rate |
| --- | ---: | ---: |
| Uncached | 26.428 ms | No cache |
| Demand only | 13.875 ms | 50.00% |
| With prewarming | 15.986 ms | 92.19% |

Each mode processed the same 2,688 demands and had to return identical outputs. Prewarming was 1.653 times as fast as uncached execution and 0.868 times as fast as demand-only caching. Including speculative work made it take 15.2% longer than demand-only caching despite the higher hit rate. For this serial workload, demand-only caching was the fastest option.

Use [the kernel verification guide](eval/kernel_formal/README.md) to reproduce the workloads. To check the published data against the source fingerprint, run `python3 -B eval/kernel_formal/run.py --check-report results/kernel_benchmarks.json`. Use `--repetitions 7` when timing a fresh run and write the output to a separate path.

## Reproduce the workloads

Run from the repository root. The Go driver uses a temporary workspace, requires Go 1.22 or later, and emits nanosecond samples and an optional replay. The Python runner uses the standard library. Its tests use pytest.

```sh
go -C controlplane run -tags=nocgo ./cmd/bench -runs 10 -output ../portable.json -replay ../replay.json
python3 -m pytest -q eval/research_ablation
python3 eval/research_ablation/hidden_profile_eval.py \
  --seed 20261211 --calibration 1000 --cases 2000 \
  --alpha 0.1 --risk 0.1 --delta 0.05 --output profile.json
```

For the native run, use a Linux filesystem and a Release build of the matching kernel archive. A forced rebuild ensures the Go executable links against the current archive. The timed samples exclude compilation of the driver itself.

```sh
make kernel
CGO_ENABLED=1 go -C controlplane build -a -o ../swarmos-bin ./cmd/bench
./swarmos-bin -runs 10 -output native.json -replay native-replay.json
```

Check the emitted `mode`, platform, Go version, CPU count, `gomaxprocs` and methodology before comparing two runs. Open the replay file with the Observatory's **Open replay** button. Replay comes from a separate untimed execution.

### What the clock includes

- **Coding.** Three parallel tasks independently change the `Twice`, `Shift` and `Flip` declarations in a fixed Go program. A resolver merges the declarations, checks the formatted bytes against an independent reference, compiles with `go test -c`, and launches a fresh test process. The test checks 257 integer inputs from -128 through 128 and a composition of the three functions. The compiler can use its normal build cache. The driver checks that the merged digest stays stable across samples.
- **Research.** A seven-task scenario collects two independent submissions, injects an explicit contradiction, checks its conflict witness, rejects a disallowed publication, commits a signed local audit record and captures a checkpoint. The expected decision is `CONTESTED`. The timer covers orchestration and verification on one open workspace. This fixture never contacts an outside service or times the jail.
- **Aggregation.** Each coding sample precedes a research sample. No runs are discarded. Each percentile uses the one-based order statistic `ceil(p * n)`. With ten samples, p95 equals the maximum. Windows reports the mean of 32 complete research executions for each research sample to exceed the timer resolution. Linux records one execution per research sample. Avoid treating these different units as directly comparable.

## Hidden-profile experiment

**Blind pooling plus adversarial review answered 1,823 of 2,000 cases correctly (91.15%).** The naive rule answered 1,556 correctly (77.80%). On the same profiles, the combined rule corrected 327 errors and introduced 60, for a net gain of 267 correct answers or 13.35 percentage points. It also made 68.5% more audit reads. Blind pooling alone accounted for an 11.20-point gain at the baseline read count.

| Rule | Correct / 2,000 | Accuracy | Correct on 497 hidden cases | Mean audit reads |
| --- | ---: | ---: | ---: | ---: |
| Naive | 1,556 | 77.80% | 159 (31.99%) | 1.000 |
| Adversarial review | 1,625 | 81.25% | 222 (44.67%) | 1.782 |
| Blind pooling | 1,780 | 89.00% | 449 (90.34%) | 1.000 |
| Combined | 1,823 | 91.15% | 452 (90.95%) | 1.685 |

These are pre-abstention results. Each row uses identical held-out profiles. A hidden case has a misleading shared signal while the sum of the five private log odds favors the truth. The evaluation code identifies these cases after generation. The decision rules never receive the label. This subset intentionally concentrates cases where counting a shared source multiple times can hurt.

### How the cases are generated

The [generator](eval/research_ablation/hidden_profile_eval.py) draws a fair binary truth. Each independent signal receives a reliability sampled uniformly from 0.60, 0.65, 0.70, 0.75 and 0.80. The signal agrees with the truth with that probability. A vote `v` of +1 or -1 contributes `v * log(p / (1 - p))` to the pooled log odds.

Each scout sees one private signal and the same shared signal. The naive rule counts the shared signal five times. Blind pooling counts it once. Every rule adds one independent audit signal. The adversarial rules add two more independent signals if the first audit disagrees with the provisional answer. The final sign gives the answer. The score is `1 / (1 + exp(-abs(total_log_odds)))`. The score is a ranking statistic and may be overconfident when evidence repeats.

All four rules share the same underlying observations, including the two reserve signals. A mean of 1.685 audit reads therefore means that the combined rule consulted the two reserve records in 34.25% of cases. Treat the extra information as part of the treatment. An equal-budget experiment would be needed to separate the effect of targeting from the effect of reading more records.

The seed identifies three independently derived pseudorandom streams. One supplies 1,000 cases for conformal calibration, a second supplies 1,000 for selective-risk calibration and a third supplies 2,000 for evaluation. The report stores a SHA-256 digest of each stream under `split_sha256`. For this run the evaluation digest was `4ecb223ecb8d9fcd79bdb45afd5f40e2c4cef386be46097df398046b6c6de38e`.

## Which error rate is being controlled?

Let `A` be the number of accepted answers, `W` the number of wrong answers before abstention, and `E` the number of wrong answers that pass the gate. Coverage is `A / 2000`. **False acceptance** is `E / W`. **Selective risk** is `E / A`. The JSON output uses `null` when a denominator is zero.

### Split-conformal upper-tail test

For each rule, retain scores for its wrong answers in the first calibration stream. These model unsupported claims. For `n` such scores sorted in ascending order, use the one-based rank `ceil((n + 1) * (1 - alpha))`. A score must strictly exceed the cutoff. Ties abstain. A rank above `n` produces a null threshold and no acceptances. The benchmark also abstains if it has no wrong calibration answers.

Under exchangeability of the unsupported calibration scores and a new unsupported score, at most `n + 1 - rank` exchangeable positions strictly pass. This gives a marginal false-acceptance bound of `alpha` for a fixed scoring rule. The bound permits finite test samples to fluctuate. It does not control the fraction of accepted answers that are wrong.

| Rule | Wrong calibration scores | Rank | Accepted | Coverage | False acceptance | Selective risk |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Naive | 220 | 199 | 945 | 47.25% | 37 / 444 (8.33%) | 3.92% |
| Adversarial review | 196 | 178 | 899 | 44.95% | 31 / 375 (8.27%) | 3.45% |
| Blind pooling | 133 | 121 | 983 | 49.15% | 19 / 220 (8.64%) | 1.93% |
| Combined | 106 | 97 | 863 | 43.15% | 11 / 177 (6.21%) | 1.27% |

The [calibrator](eval/research_ablation/conformal_calibrate.py) interprets `alpha` using its canonical decimal representation. With nine scores from 0.1 through 0.9 and `alpha = 0.7`, the rank is exactly 3. Binary floating-point subtraction followed by a ceiling can incorrectly select rank 4. This command should return a threshold of 0.3 and accept 0.35.

```sh
printf '%s\n' '{"alpha":0.7,"calibration":[0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9],"score":0.35}' > gate.json
python3 eval/research_ablation/conformal_calibrate.py gate.json
```

### Selective-risk calibration

The second labeled calibration sample evaluates 21 predeclared thresholds from 0.50 to 1.00 in steps of 0.025. Each threshold accepts scores strictly above it. Conditional on an accepted count `m` under a fixed rule with independent, identically distributed cases, the error count is binomial. Given observed error rate `p`, the calibrator inverts the one-sided Chernoff bound using binary relative entropy. The upper endpoint `q` satisfies `m * KL(p || q) = log(4 * 21 / delta)` for the four-rule experiment. The factor of 84 allocates the failure probability across all methods and cutoffs.

With target risk 10% and total failure probability 5%, select the certified threshold with greatest validation coverage. Ties favor the stricter threshold. An empty candidate set means abstain on every case. This guarantee assumes a fixed scoring rule, a fixed grid and independent validation labels drawn from the intended population. Training the rule on these labels or changing the population can invalidate the certificate.

| Rule | Chosen cutoff | Validation upper risk | Test coverage | Wrong / accepted | Test selective risk |
| --- | ---: | ---: | ---: | ---: | ---: |
| Naive | None | Uncertified | 0% | 0 / 0 | Undefined |
| Adversarial review | None | Uncertified | 0% | 0 / 0 | Undefined |
| Blind pooling | 0.800 | 9.05% | 77.75% | 81 / 1,555 | 5.21% |
| Combined | 0.775 | 9.36% | 85.95% | 90 / 1,719 | 5.24% |

For the combined rule, the selective-risk gate accepted 90 of the 177 wrong answers. That is 50.85% false acceptance even though only 5.24% of the accepted answers were wrong. Choose the calibration objective before evaluation.

### Combined rule at other operating points

| Strict cutoff | Answered | Coverage | Wrong among answers | Selective risk |
| --- | ---: | ---: | ---: | ---: |
| 0.500 | 2,000 | 100.00% | 177 | 8.85% |
| 0.700 | 1,838 | 91.90% | 117 | 6.37% |
| 0.775 | 1,719 | 85.95% | 90 | 5.24% |
| 0.850 | 1,540 | 77.00% | 60 | 3.90% |
| 0.950 | 1,072 | 53.60% | 15 | 1.40% |
| 0.975 | 817 | 40.85% | 10 | 1.22% |

The full curve is available under `arms.combined.risk_coverage` in the Python report. These points describe held-out behavior. Picking a new cutoff from the test curve requires a fresh evaluation split.
