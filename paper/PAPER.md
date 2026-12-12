# SwarmOS: Evidence and authority in a shared agent workspace

**Eljo Mustafaj and Frensis (Frensissss)** · December 2026 · [MIT license](../LICENSE)

[Offline project site](../site/index.html) · [Full paper (PDF)](swarmos_paper.pdf) · [Source](swarmos_paper.tex) · [References](references.bib) · [Benchmark guide](../BENCHMARKS.md)

Two scouts find records supporting a release. Another agent finds a correction. Every task can finish, the release claim can remain `CONTESTED`, and a local audit entry can still commit while policy blocks publication. SwarmOS lets an operator inspect all three outcomes.

The strongest fixed-cost improvement in our synthetic experiment came from **counting shared evidence once**. Under distribution shift, a tighter gate met the long-window error objective, but it declined many supported claims. A separate live routing experiment reproduced four wrong answers exactly on replay. These results illustrate why agreement, verification and authorization need separate checks.

## One desktop, distinct sources of evidence

The shared browser desktop shows labeled cursors for active agents. Choose a local model for a live task. A planner starts two scouts, a critic and a coder work from their drafts, and a reviewer synthesizes the critique and example. Calls use one selected model. The workers can share blind spots, and their text remains untrusted.

The verified demonstration follows a separate path. An operator can replay the merge, conflicting evidence, denied disclosure, signed execution and workspace restore. Moving along the timeline changes what the operator sees. Importing a recording does not prove its origin or reapply its effects.

For native editing, the optional Windows companion displays the acting role in an overlay. It queues UI Automation requests for focus one at a time, asks for approval of each append and rechecks the editor before applying it. Escape stops the session. Already approved edits remain.

## What the system checks

![Separate paths for a denied export and a verified local assertion](figures/evidence_flow.png)

A receipt authenticates bytes under a key. For evidence that a check ran, restrict that key to the validating execution path. A caller with unrestricted access to the signing key could sign an arbitrary well-formed digest.

- **Collection and conflict.** The [blind pool](../controlplane/internal/verifier/blind_pool.go) closes all scout slots before releasing evidence. The verifier checks source hashes and quote bytes. An incompatible pair can witness a minimal conflict in the surviving claim graph. A faithful quotation can still come from an unreliable document.
- **Authority.** The [MCP gateway](../controlplane/internal/mcp/) checks the invocation and the return path. Labels travel with results. A failed external write may require compensation even after a successful local restore.
- **Receipts.** The native kernel signs typed records. A trusted public key is required to verify the signature. The [kernel run](../results/kernel_benchmarks.json) rejected all 17,232 single-bit mutations and accepted 20 controls. Separate timing tests on 1,000 synthetic digests measured median signing at 87.852 microseconds and verification at 122.635 microseconds.
- **Training.** A producer signs the exact training example together with its receipt signature. The exporter rejects untrusted, nonpublic, mismatched or incompletely labeled examples. A signed execution passed export into four dataset formats, and three CPU training loaders completed dry runs. The optional GPU path supports supervised, preference and reward training followed by GGUF conversion. These runs measured neither training quality nor GPU memory.

## End-to-end results

The [workflow record](../results/e2e_benchmarks.json) contains the raw timings, routing samples, paired decisions and shift results. The native driver ran coding first and research second in each pair. Both fixtures used fixed inputs without model calls. With ten retained samples, nearest-rank p95 equals the maximum.

| Workflow | Runs | p50 | p95 |
| --- | ---: | ---: | ---: |
| Merge three edits, compile and test | 10 | 456.474 ms | 487.054 ms |
| Check a contradiction and checkpoint | 10 | 12.896 ms | 23.767 ms |

The separate routing test timed 12 live loopback prompts and forced an unavailable response before each replay. Median latency was 108.248 ms live and 0.473 ms for failure plus replay. All pairs matched in text and usage, while only 8 live answers matched the expected integer. The test measures the fidelity of this route.

### How much does repeated evidence matter?

Five scouts each observe a private vote and the same common vote. Pooling counts the common vote once. Conditional review reads two extra votes when the first audit disagrees with the provisional answer. All rules see the same underlying profiles. The 497 hidden cases have a misleading common vote and a private sum favoring truth.

| Rule | Correct of 2,000 | Accuracy | Hidden cases correct | Mean audit reads |
| --- | ---: | ---: | ---: | ---: |
| Naive | 1,556 | 77.80% | 159 | 1.000 |
| Review | 1,625 | 81.25% | 222 | 1.782 |
| Pool | 1,780 | 89.00% | 449 | 1.000 |
| Both | 1,823 | 91.15% | 452 | 1.685 |

The combined rule corrected 327 naive errors and introduced 60. It read more evidence, so this experiment cannot isolate the benefit of targeting extra reads. These are pre-abstention decisions on generated inputs.

[The risk curve](figures/l2_risk.pdf) shows how withholding answers changes the result. With the combined rule, one gate accepted 11 of 177 wrong answers and 863 answers overall. That gives 6.21% false acceptance and 1.27% error among accepted answers. A separate risk-based cutoff accepted 90 wrong answers among 1,719 accepted. Its 5.24% error among accepted answers coexisted with 50.85% false acceptance.

### What does adaptation cost?

For each of ten seeds, unsupported scores changed from one uniform draw to the maximum of eight. A separate supported probe used the maximum of sixteen. Both decisions preceded immediate feedback from the unsupported case. The [shift figure](figures/l2_shift.pdf) traces acceptance after the change.

| Gate | Unsupported accepted | Supported accepted | Windows above 10% error, width 6,000 |
| --- | ---: | ---: | ---: |
| Fixed 10% | 56.48% | 81.42% | 60,010 of 60,010 |
| Adaptive 10% | 10.036% | 18.49% | 15,005 of 60,010 |
| Adaptive 9% | 9.035% | 16.96% | 0 of 60,010 |

The conservative gate still exceeded 10% error in 53 of 117,510 windows of width 250. These windows overlap. A long-run bound leaves room for short bursts of errors. In differential tests, exact decimal ranks eliminated 443 disagreements in 260,000 rounds against an integer reference. The native and portable implementations both matched that reference on all recorded rounds.

### When does prefetching help?

![Foreground and elapsed speedups under simulated delays](figures/async_speedup.png)

In a learned cycle with simulated service and review delays, asynchronous prefetching yielded 1.63 to 1.65 times elapsed speedup over demand-only caching. A separate zero-I/O trace showed 1.24% overhead. The trace with delays favored predictable overlap. A real build with competing workers and frequent cancellations could behave differently.

## Where pooling loses accuracy

Pooling gained 290 correct answers on the 497 hidden profiles and lost 66 on the other 1,503. Its net gain of 224 depends on that mix. The subset definition uses the correct answer, so it cannot tell an agent when to switch rules. Appendix B shows the sensitivity calculation.

## Reconstruct the comparisons

Run `python3 paper/reproduce.py` from the project root. It reads the two measurement files without rerunning the workloads. The ratio of median times on the serial trace hides variation. Of 40 pairs, 16 exceeded 2% overhead. In the concurrent trace, all 208 background computations at each delay produced useful results. The total count remained 216 in both arms.

The application timing manifest predates two later changes to desktop lifecycle and optional local authorization. The measurements describe that earlier build. See the appendix for the pairing rules and version boundaries.

## Rebuild the manuscript

The checked-in figures are sufficient to compile from this directory with pdfLaTeX and BibTeX.

```sh
pdflatex -halt-on-error swarmos_paper.tex
bibtex swarmos_paper
pdflatex -halt-on-error swarmos_paper.tex
pdflatex -halt-on-error swarmos_paper.tex
```

To regenerate figures from the two measurement files with Python and Matplotlib, run `python3 plot_e2e.py`, `python3 figures/kernel_plots.py` and `python3 figures/evidence_flow.py` here. The [kernel source](sections/01_kernel_formal.tex), [security analysis](sections/02_security_ifc_ed25519.tex) and [adaptive experiments](sections/03_speculator_aci_eval.tex) are included directly in the manuscript.
