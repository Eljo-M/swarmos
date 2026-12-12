# SwarmOS postmortem

The [control-plane measurements](results/e2e_benchmarks.json) and [kernel measurements](results/kernel_benchmarks.json) expose failures that a successful task status, a cache hit or an aggregate accuracy score can hide. The [benchmark guide](BENCHMARKS.md) gives commands and comparison populations.

## Matching totals hid different online decisions

When we compared the portable adaptive gate with the integer reference, the first nominal stream had 1,304 false accepts in both implementations. Yet 23 rounds disagreed on a supported or unsupported decision. The portable run admitted 3,015 supported probes. The corrected result was 3,009. Matching error totals had masked different decisions about individual claims.

The bug was at the rank boundary. With 1,999 calibration scores, an initial level of 0.10, a step size of 0.02 and four observed errors in four rounds, the next level is exactly 0.028. The upper-tail count should be `floor(2000 * 0.028) = 56`. Rounding the level down too soon can lose a position and move the threshold.

Both implementations now preserve decimal rank boundaries through updates and resume. The [regression test](controlplane/internal/kernelbridge/aci_test.go) requires rank 1,944 after streaming those errors and after restoring the same counts. The full `v2.differential` comparison went from 443 mismatched rounds in 260,000 to zero in both the portable and native runs. CI compares the decisions against an independent integer stream.

The static gate has a related edge case. For scores 0.1 through 0.9 and `alpha = 0.7`, floating-point subtraction can produce `3.0000000000000004` before the ceiling. Choosing rank 4 would reject 0.35. The [decimal calculation](eval/research_ablation/conformal_calibrate.py) selects rank 3 and a cutoff of 0.3. Ties still abstain.

## A nominal error target did not hold in every window

After the unsupported scores shifted, the adaptive rule targeting 0.10 admitted 6,001 unsupported claims in the final 60,000 trials. Rounding the headline rate to one decimal percent would hide the excess. Across 60,010 overlapping windows of length 6,000, the nominal rule exceeded the ceiling in 15,005.

The prespecified conservative setting targeted 0.09. Its worst observed long-window rate was 0.091. Short windows still exceeded the ceiling 53 times in 117,510 observations of length 250. Tighter acceptance also reduced supported admissions over the full post-shift interval from 22,190 to 20,347. Report the supported probes and window widths alongside the unsupported errors. The experiment assumes immediate labels for unsupported cases.

## More cache hits took longer

In the [serial experiment](BENCHMARKS.md#serial-controls), prewarming increased the hit rate from 50% to 92.1875%. Including preparation increased elapsed time from 14.509067 ms to 17.216898 ms. Counting only warmed calls omitted the work needed to fill the cache.

The [asynchronous implementation](engine/storage/speculator.hpp) is opt-in. It admits pure predictions when a service-time gate opens and can overlap them with review work. At 10 ms of simulated service delay and 12.5 ms of review, total elapsed speedup was 1.645890x. The much larger p95 foreground ratio measures a different interval. The zero-I/O control scheduled no work and still incurred 1.240% overhead. Measure elapsed time through worker drain before enabling this path for another workload.

## Replay reproduced incorrect answers

The routing benchmark forced an unavailable response after each live completion. All 12 replays matched the original text and usage. Only eight live answers matched the expected integer. An exact recording preserves an incorrect prediction too.

The fixed demo separates the prediction from the confined assertion. The assertion checks a known expression and expected answer. Only that checked example can reach the optional training export. A live review has no replay fallback. The [router](controlplane/internal/router/local_chat.go) rejects incomplete streams and malformed usage even if some readable text has arrived.

## A valid signature still needs a trusted key

A recording can contain both a signed digest and the public key needed to verify it. An editor who replaces both can present a self-consistent recording from a different producer. A successful browser check establishes consistency with the displayed key. It cannot identify the original machine or authenticate every event.

The native demo prints its ephemeral public key separately. The [training exporter](eval/unsloth_bridge/trajectory_exporter.py) requires a trusted key supplied outside the input and verifies a second signature over the exact labeled example and receipt signature. The kernel mutation suite rejected all 17,232 tested changes under its trusted keys. Those tests do not cover a compromised signer, incorrect labels or an application accepting stale receipts.

## Extra evidence sometimes changed a correct answer

Against the naive strategy, blind pooling with adversarial review fixed 327 wrong answers in 2,000 synthetic cases and changed 60 correct answers to wrong ones. The net gain of 267 obscures those regressions. Mean audit reads rose from 1.000 to 1.685. The [paired results](BENCHMARKS.md#hidden-profile-experiment) retain both counts and the cost of retrieval.

The selective-risk gate admitted 90 wrong answers among 1,719 accepted cases. Those 90 also represent more than half of the 177 initial errors. Applications concerned about unsupported claims passing should evaluate the separate false-acceptance gate. It admitted 11 errors while answering 863 cases.

## Independent edits collided at a brace

Replaying `engine/build/dst_merge_mus --seed 11 --seeds 1` exposed a false conflict. One branch removed the first statement in a braced body. Another edited its successor. The parser assigned the opening newline to the following statement, so deleting its neighbor appeared to edit the same bytes.

The enclosing scope now owns the opening line up to the brace token's trailing boundary. The seeded reproducer checks the original failure. The kernel report also retains compiler checks for C++, Go, Python and JavaScript. Structural agreement alone cannot establish that an edit preserves behavior.

## Windows exposed timing and ownership assumptions

- **Lock turnover.** A schema lock could report access denied while the previous writer's file was pending deletion. The [lease broker](controlplane/internal/dag/leases.go) releases partial acquisitions before waiting and bounds permission retries. Persistent denials reach the caller. A crashed owner can still leave a record that needs inspection.
- **Revision consistency.** A search reported a revision inconsistent with the returned records during paired writes. Serializing reads with writes in the affected Windows memory store and index fixed the reproduction. The tradeoff is less read concurrency under contention.
- **Clock resolution.** A portable research scenario could finish within one timer tick. The [driver](controlplane/cmd/bench/main.go) averages a batch of 32 complete scenarios on Windows and rejects a zero duration. Linux measures individual executions. The resulting percentiles describe different units.
- **Uncertain editor writes.** The companion checks the baseline before writing and reads it again afterward. Windows offers no atomic compare-and-append for a general Notepad control. A timeout can leave an applied edit without confirmation. The [companion](native/windows/README.md) disarms on an unconfirmed write. Inspect the document before rearming. Retrying automatically could duplicate the text.
