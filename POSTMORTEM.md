# SwarmOS postmortem

## Removing one statement blocked an independent edit

The deterministic merge simulation reproduced a false conflict twice with `engine/build/dst_merge_mus --seed 11 --seeds 1`. One branch removed the first statement in a braced body. Another edited its successor. The parser assigned the opening newline to the following statement, so deleting its neighbor appeared to edit the same bytes.

The enclosing scope now owns the opening line up to the brace token's trailing boundary. Replaying seed 11 checks the original failure. The wider fault matrix exercises other edit combinations, and four compiler checks verify examples in C++, Go, Python and JavaScript. Structural agreement alone cannot establish that an edit preserves behavior.

## One writer failed during lock turnover

In the first combined race run on Windows, 11 of 12 writers completed `TestLeaseParallelWriters`. Opening a schema lock returned access denied. Windows can return this error while the previous writer's lock is pending deletion.

The broker now releases partial acquisitions before waiting and allows up to two consecutive retries for permission errors on Windows. A persistent denial still reaches the caller. Nonblocking acquisition still returns immediately. The contention test passed 20 consecutive runs with race detection enabled. Crashed owners can still leave records that require inspection.

## A search observed an inconsistent revision

The kernel team reproduced a Windows search reporting revision 3 alongside ten results during paired writes. Serializing reads with writes in the affected memory store and index fixed the reproduction across 50 runs. Linux retains concurrent reads. The Windows mitigation can reduce read throughput under contention.

## Rounding changed a decision

For nine calibration scores from 0.1 to 0.9 in steps of 0.1 and `alpha = 0.7`, binary arithmetic can produce `3.0000000000000004` for `10 * (1 - alpha)`. Rounding up selects rank 4. That changes the threshold from 0.3 to 0.4 and makes a score of 0.35 abstain.

The shared rule uses the shortest round-trip decimal representation of alpha. The portable bridge and calibration code use exact arithmetic for the rank. The regression requires rank 3, threshold 0.3 and acceptance at 0.35. Ties still abstain.

## Extra evidence sometimes changed a correct answer

Against the naive strategy, blind pooling with adversarial review fixed 327 wrong answers in 2,000 synthetic cases and changed 60 correct answers to wrong ones. The net improvement of 267 obscures those regressions. The evaluation retains both counts and reports audit reads, so the cost of seeking extra evidence stays visible.

The selective-risk gate reduced the combined rule's observed error rate from 177 of 2,000 to 90 of 1,719 answered cases. It still admitted 90 of the 177 initial errors. Applications that need to limit how often unsupported claims pass should evaluate the separate false-acceptance gate and its lower coverage.

## A timer reported zero elapsed time

One of five portable Windows research samples measured zero nanoseconds. A short run can finish within one clock tick. The benchmark now times 32 complete scenarios per Windows research sample, divides by 32 and fails if the result is still zero. Windows percentiles describe batch means. Linux percentiles describe individual runs. These measure different kinds of variation and should be reported separately.

## The graph hid a completed task

The Observatory showed seven completed tasks but drew six on some short screens. Its layout allocated equal space to rows with different node counts. A fixed minimum canvas width also pushed the inspector beyond the mobile viewport.

The graph now allocates space by row demand and switches to a vertical layout on narrow screens. A browser check at 19 widths from 320 to 1920 pixels found all seven nodes visible and the inspector within the viewport. The replay and live stream checks covered the same 26-event scenario. Larger traces can still require selecting a node to bring it into view.
