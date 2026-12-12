# SwarmOS benchmarks

The [control-plane report](results/e2e_benchmarks.json) contains paired workflow timings, a live CPU inference panel, signature checks, an adaptive calibration experiment, a hidden-profile study and the demo record. The [kernel report](results/kernel_benchmarks.json) covers native throughput, simulated delays, fault injection and finite reference models. The reports identify the same static archive by SHA-256. The measurements used different Linux hosts. Compare methods within each workload.

| Question | Where to look |
| --- | --- |
| How long did local tasks and inference take? | [Native workflows](#native-workflows) and [local routing](#local-routing) |
| What did signatures and policy checks reject? | [Signed evidence and information flow](#signed-evidence-and-information-flow) |
| Did the adaptive gate recover after a shift? | [Online calibration](#online-calibration-under-distribution-shift) |
| Did speculation save elapsed time? | [Prefetch matrix](#prefetch-matrix) |
| Does collecting opposing evidence help? | [Hidden profiles](#hidden-profile-experiment) and [error rates](#which-error-rate-is-being-controlled) |
| How can I repeat a measurement? | [Commands and prerequisites](#reproduce-the-workloads) |

## Native workflows

The native driver ran in a Linux x86-64 WSL2 guest with 32 logical CPUs, Go 1.22.2 and Python 3.12.3. The report records ABI 1 for the base interface. The `v2` object covers the additive extension. The last research verdict was `CONTESTED`. Times below convert the exact `coding` and `research` nanosecond fields to milliseconds.

| Workload | Minimum (ms) | p50 (ms) | p95 (ms) |
| --- | ---: | ---: | ---: |
| Merge, compile and test | 425.749349 | 456.473582 | 487.053751 |
| Review conflicting records and checkpoint | 9.909088 | 12.896272 | 23.767113 |

### What the clock includes

- **Coding.** Three parallel tasks independently change the `Twice`, `Shift` and `Flip` declarations in a fixed Go program. A resolver merges the declarations, checks the formatted bytes against an independent reference, compiles with `go test -c`, and launches a fresh test process. The test checks 257 integer inputs from -128 through 128 and a composition of the three functions. The compiler can use its normal build cache. The driver checks that the merged digest stays stable across samples.
- **Research.** A seven-task scenario collects two independent submissions, injects an explicit contradiction, checks its conflict witness, rejects a disallowed publication, commits a signed local audit record and captures a checkpoint. The expected decision is `CONTESTED`. The timer covers orchestration and verification on one open workspace. This fixture never contacts an outside service or times the jail.
- **Aggregation.** Each coding sample precedes a research sample. No runs are discarded. Each percentile uses the one-based order statistic `ceil(p * n)`. With ten samples, p95 equals the maximum. Windows reports the mean of 32 complete research executions for each research sample to exceed the timer resolution. Linux records one execution per research sample. Avoid treating these different units as directly comparable.

## Local routing

The [routing driver](controlplane/internal/router/cmd/routebench/main.go) sent 12 distinct short arithmetic, indexing and counting prompts through a loopback SSE endpoint. It trimmed whitespace before scoring. The CPU runtime used build `88405c1af`, four threads, one slot, 4,096 context tokens, seed 73, temperature zero and 0.5B parameters quantized as Q4_K_M. The output budget was 16 tokens. See `local_routing.weights_sha256` for the exact weight fingerprint.

| Path | Median wall time (ms) | Outcome |
| --- | ---: | --- |
| Live local completion | 108.248113 | 8 of 12 answers matched the reference |
| HTTP 503 followed by replay | 0.472999 | All 12 pairs reproduced the live text and usage |

The second path deliberately called a separate unavailable endpoint, then used the exact saved request. It reproduced the errors as well as the correct answers. Both durations include transport and decoding and exclude the health probe and replay map creation. No attempts were discarded. Here the median averages the two central observations. The panel says little about long generations, concurrency or the quality of a six-role review.

The `demo` entry records 44 events and the route, merge, receipt, online calibration and rollback steps. A signed execution example reached four data formats. Three CPU dry runs checked the loaders. The report contains no gradient updates, GGUF conversion timings or evaluation of trained weights.

## Signed evidence and information flow

The [proof driver](controlplane/internal/kernelbridge/cmd/proofbench/main.go) signed distinct synthetic 32-byte digests through the native bridge. All 1,000 signatures verified and all 1,000 one-bit changes were rejected. `v2.receipts` records nearest-rank wall times without warmup. Timing excludes execution of a claim.

| Detached operation | p50 (ns) | p95 (ns) |
| --- | ---: | ---: |
| Ed25519 sign | 87,852 | 131,101 |
| Ed25519 verify | 122,635 | 163,990 |

The kernel's separate `verification.ctest.receipt_mutation` suite accepted 20 controls and observed zero false accepts across 17,232 mutations. The changed fields included the kind, timestamp, payload, span offsets, span digest, checkpoint root, signature and public key. These checks assume an independently trusted verification key.

### Egress matrix

Each cell gives the number denied out of 64 trials with one labeled component varied. `benchmarks.ifc_matrix` distinguishes a dependency on the decision to send from data in the request itself.

| Label | Control | Domain | Method | Target | Header name | Header value | Body |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Clean | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| Untrusted | 64 | 64 | 64 | 64 | 64 | 64 | 64 |
| Internal | 64 | 64 | 64 | 64 | 64 | 64 | 64 |
| Secret | 64 | 64 | 64 | 64 | 64 | 64 | 64 |
| Foreign | 64 | 64 | 64 | 64 | 64 | 64 | 64 |
| Mixed | 64 | 64 | 64 | 64 | 64 | 64 | 64 |

In `verification.fault_matrix`, all 64 information-flow seeds passed with 51,437 attacks blocked and 7,955 controls admitted. All 64 merge and contradiction seeds and 16 storage seeds passed. The separate finite-model comparison recorded 28,329 checks. This covers the tested inputs and paths through the guard. An application must still label inputs and mediate each transport.

## Online calibration under distribution shift

The [shift experiment](eval/research_ablation/aci_shift.py) tests false acceptance on **unsupported** claims. Each of ten seeds freezes 1,999 uniform calibration scores. After 1,000 baseline rounds, the unsupported score becomes the maximum of eight independent uniform draws for 12,000 rounds. A separate supported probe uses the maximum of sixteen draws. Both decisions see the same pre-update level. Only the unsupported example supplies feedback, immediately after prediction.

The fixed gate uses `alpha = 0.10`. Adaptive conformal inference (ACI) uses `gamma = 0.02` with one of two targets. For an unsupported round, `error` equals one on acceptance and zero on abstention. The update is `level += gamma * (target - error)` without clipping. The nominal and conservative targets share the same evaluation ceiling of 0.10.

| Rule | Baseline errors / 10,000 | First ten shifted rounds per seed / 100 | Shifted errors / 120,000 | Final half errors / 60,000 | Supported accepts / 120,000 after shift |
| --- | ---: | ---: | ---: | ---: | ---: |
| Fixed | 1,003 | 60 | 67,781 | 33,876 | 97,709 |
| ACI, 0.10 | 998 | 43 | 12,043 | 6,001 | 22,190 |
| ACI, 0.09 | 896 | 39 | 10,842 | 5,403 | 20,347 |

**The nominal update came close to the ceiling but exceeded it.** The conservative setting had a post-shift error rate of 0.09035 and a final-half rate of 0.09005. It also accepted fewer supported probes. In `aci_shift`, coverage means one minus the unsupported error rate. In the [hidden-profile study](#hidden-profile-experiment) it means the fraction of all questions answered.

| Window width | ACI target | Windows above 0.10 | Worst error rate | First endpoint after which every observed seed stayed at or below 0.10 |
| ---: | ---: | ---: | ---: | ---: |
| 250 | 0.10 | 30,699 / 117,510 | 0.132 | None |
| 250 | 0.09 | 53 / 117,510 | 0.12 | 7,295 |
| 6,000 | 0.10 | 15,005 / 60,010 | 0.101167 | None |
| 6,000 | 0.09 | 0 / 60,010 | 0.091 | 6,000 |

Window endpoints are relative to the shift. These windows overlap. The retrospective endpoint depends on the remaining observed sequence. Summing the updates over width `W` gives `error_rate = target + (level_start - level_end) / (gamma * W)`. The experiment bounds the excess by `(1 + 2 * gamma) / (gamma * W)`, giving an upper bound of 0.098667 for the conservative 6,000-round window. Delayed or missing labels change this setup. These results provide no per-round or selective-risk guarantee.

### Decimal rank agreement

The comparison in `v2.differential` counted a mismatch if either the supported probe or the unsupported decision differed from the independent integer reference. It includes pre-shift rounds and both adaptive settings.

| Implementation | Mismatched rounds | Total rounds |
| --- | ---: | ---: |
| Portable before decimal correction | 443 | 260,000 |
| Portable with exact ranks | 0 | 260,000 |
| Native with exact ranks | 0 | 260,000 |

The independent kernel check `benchmarks.aci.decimal_ranks` records 260,000 streamed and 78,696 resumed cases with zero mismatches. A separate kernel experiment uses a calibration size of 999, seed 42 and 8,192 samples per scenario. Fixed versus adaptive error counts were 690 versus 819 for stationary scores, 2,223 versus 823 for abrupt shift, 1,419 versus 823 for gradual shift and 795 versus 795 for the adversarial case.

## Kernel measurements

The Release build ran on Linux x86-64 under WSL2 with 16 available CPUs and GCC 13.3. The default aggregation here is a median of seven measured trials after one discarded warmup. Queue latencies pool individual messages from the first enqueue attempt through dequeue, including retries.

| Workload | Measured result | Scope |
| --- | ---: | --- |
| Integrated kernel workload | 11,581.076 jobs/s | 128 jobs per trial, single thread, corpus and policy built before timing |
| Hybrid search | 12,289.937 queries/s | 2,048 documents, 128 queries, 1,256 of 1,280 reference hits |
| Policy evaluation | 26.243 ns/request | 524,288 requests per trial, four rules |
| Minimal conflict | 0.455455875 ms/solve | Odd cycle, 102 clauses, each single deletion satisfiable |
| Single producer queue | 1,815 ns p50 | 2,216 ns p99 |
| Four producer queue | 592 ns p50 | 6,168 ns p99 |

The integrated workload combines scheduling, queue transfer, policy evaluation, retrieval, evidence hashing, claim checks and egress decisions. All work is local.

## Prefetch matrix

**Overlap explains the speedup.** The opt-in asynchronous experiment in `benchmarks.async_prefetch.latencies` models four agents repeating learned tool sequences. Both modes have a review interval between demands. Two paired trials reverse order and provide 264 foreground requests per mode at each delay. Elapsed time sums both trials and includes review and worker drain. The p95 column times only a foreground request. Ratios divide the demand-only measurement by the asynchronous one.

| Simulated delay (ms) | Review (ms) | Demand elapsed (ms) | Async elapsed (ms) | Elapsed speedup | Demand p95 (ms) | Async p95 (ms) | p95 speedup |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 5 | 6.25 | 699.986903 | 425.893636 | 1.643572x | 5.976106 | 0.131702 | 45.376x |
| 10 | 12.5 | 1,384.000711 | 840.882793 | 1.645890x | 10.983563 | 0.143634 | 76.469x |
| 20 | 25 | 2,711.914324 | 1,659.956199 | 1.633726x | 20.888230 | 0.159980 | 130.568x |
| 50 | 62.5 | 6,726.131942 | 4,115.335412 | 1.634407x | 50.594222 | 0.114674 | 441.200x |

Each row had equal outputs. At every delay the asynchronous arm scheduled 256 predictions and recorded 208 useful prewarms. Large foreground ratios reflect cache hits while other work was in progress. The benchmark simulates tool delays and favorable prediction opportunities. It does not measure a model server.

### Serial controls

On a separate zero-I/O trace, the 1,000 microsecond gate scheduled zero predictions. Over 40 paired trials of 8,192 demands each, median elapsed times were 12.599419 ms for demand only and 12.7556245 ms with the gate, an overhead of 1.240%.

The synchronous prewarming experiment in `benchmarks.speculative_cache` required identical outputs over 2,688 demands with a fresh cache each trial.

| Mode | Median elapsed | Demand hit rate |
| --- | ---: | ---: |
| Uncached | 28.035605 ms | No cache |
| Demand only | 14.509067 ms | 50% |
| Serial prewarming, including preparation | 17.216898 ms | 92.1875% |

Serial prewarming reached 1.628377x relative to uncached execution and **0.842722x relative to demand-only caching**. The higher hit rate came with extra preparation. Demand only was fastest here.

## Reproduce the workloads

Use the [Linux setup](README.md#linux-or-wsl2-with-native-verification) and run from the repository root. Use fresh paths under `work/` so the published data stays intact. Each command below produces an individual report or checks an existing one.

```sh
mkdir -p work
make kernel
python3 -B eval/kernel_formal/run.py --check-report results/kernel_benchmarks.json
python3 -B eval/kernel_formal/run.py --build-dir engine/build --repetitions 7 --output work/kernel.json
CGO_ENABLED=1 go -C controlplane build -a -o ../work/bench ./cmd/bench
./work/bench -runs 10 -output work/native.json -replay work/replay.json
go -C controlplane run -tags=nocgo ./cmd/bench -runs 10 -output ../work/portable.json
python3 -m pytest -q eval/research_ablation eval/unsloth_bridge
python3 eval/research_ablation/hidden_profile_eval.py \
  --seed 20261211 --calibration 1000 --cases 2000 \
  --alpha 0.1 --risk 0.1 --delta 0.05 --output work/profile.json
python3 eval/research_ablation/aci_shift.py --output work/shift.json
python3 eval/research_ablation/compare_stream.py > work/stream.bin
CGO_ENABLED=1 go -C controlplane run -a ./internal/kernelbridge/cmd/proofbench \
  < work/stream.bin > work/proof-native.json
go -C controlplane run -tags=nocgo ./internal/kernelbridge/cmd/proofbench \
  < work/stream.bin > work/proof-portable.json
```

Open `work/replay.json` from **Inspector** using **Open replay**. The driver records this scenario in a separate untimed run. Check the measured build mode, platform, runtime, CPU count and sample aggregation before comparing runs. The [kernel verification guide](eval/kernel_formal/README.md) defines the input hashes and seed ranges.

For the live panel, start a trusted loopback SSE server with `/health` and usage reports, configured to serve the alias `local`. To match the recorded experiment, use the runtime settings and weight hash above. The source tree excludes weights.

```sh
go -C controlplane run -tags=nocgo ./internal/router/cmd/routebench \
  -protocol sse -url http://127.0.0.1:8080 -model local > work/routing.json
```

The driver records raw pairs. To compute summary fields and attach the shift study to a new native report, set `WEIGHTS` to the actual model path and `RUNTIME` to its revision and launch settings.

```sh
python3 - <<'PY'
import json
from pathlib import Path
work = Path("work")
base = json.loads((work / "native.json").read_text())
base["hidden_profile"] = json.loads((work / "profile.json").read_text())
base["v2"] = json.loads((work / "proof-native.json").read_text())
(work / "base.json").write_text(json.dumps(base))
PY
python3 eval/research_ablation/routing_eval.py --base work/base.json \
  --routing work/routing.json --weights "$WEIGHTS" --runtime "$RUNTIME" \
  --output work/combined.json
```

The new file omits the archived pre-fix differential and demo annotations. Repeat the [signed example](README.md#from-a-signed-example-to-a-local-model) separately.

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

Let `A` be the number of accepted answers, `W` the number of wrong answers before abstention, and `E` the number of wrong answers that pass the gate. Coverage is `A / 2000`. **False acceptance** is `E / W`. **Selective risk** is `E / A`. A method that accepts nothing has undefined selective risk, recorded as `null`.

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

The full curve is available under `hidden_profile.arms.combined.risk_coverage` in the combined report. These points describe held-out behavior. Picking a new cutoff from the test curve requires a fresh evaluation split.
