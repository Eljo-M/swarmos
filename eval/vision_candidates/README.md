# Locating synthetic buttons by candidate ID

The narrow question here is whether a request naming one visible button exactly can be matched to an observed region or should be declined. Every image is drawn from scratch. This evaluator cannot capture a window, control an app, call a model or generate an input event.

## What to use in a Windows product

Prefer a named connector or the provider's UI Automation control pattern when available. Require an unambiguous role and name with an enabled state, the intended process and runtime identity, an unchanged approved snapshot and a verified outcome. [Microsoft documents that IsOffscreen ignores window occlusion](https://learn.microsoft.com/en-us/windows/win32/winauto/uiauto-automation-element-propids). A [clickable point does not guarantee an effect](https://learn.microsoft.com/en-us/dotnet/api/system.windows.automation.automationelement.getclickablepoint?view=netframework-4.8.1). Check actual visibility independently and allow an operator to decline. Do not use screenshot inference to override a disabled or denied control.

When controls lack accessible names, a second read-only view can expose numbered regions for human review. [Set-of-Mark](https://arxiv.org/abs/2310.11441) explores supplying visual region IDs. [OmniParser](https://arxiv.org/abs/2408.00203) parses screens into elements. [SeeAct](https://arxiv.org/abs/2401.01614) found a combination of page structure and visual information stronger in its web setting. These are motivations for testing structured proposals here. They do not validate Windows behavior. Real multi-step tasks need independent end-state tests, as illustrated by [Windows Agent Arena](https://proceedings.mlr.press/v267/bonatti25a.html).

## Protocol

The calibration group named `train` has eight frames. Only detector geometry was adjusted during calibration. No weights were updated. The separate 24-frame holdout uses four new labels, five new layouts, four different palettes and two different fonts. The cases include near matches, repeated labels with mixed states, a low-contrast disabled target, distractor instructions, one-button views and a requested phrase in ordinary prose. Both groups have equal counts of eligible and ineligible examples. This is a synthetic regression exercise. Scores from earlier rectangle-prediction experiments on other fixtures are not directly comparable.

1. The native Rust extractor finds connected opaque regions of constant color, rejects frame edges and applies area, size and shape limits. It assigns one-based IDs sorted by the observed top and left coordinates. The same ID in another frame has no relationship to this one.
2. [Windows OCR](https://learn.microsoft.com/en-us/uwp/api/windows.media.ocr.ocrengine?view=winrt-26100) reads the full PNG and then the interior of each region in grayscale. Both passes use the same OCR engine and may share errors. The deterministic resolver requires a unique exact caption after case folding and whitespace normalization. It declines if any region's two readings disagree or are unsupported, if the target caption is misaligned or its estimated contrast is below 3, or if a disabled-state caption applies to this button or cannot be assigned uniquely. Only cues immediately below controls are supported.
3. Each model trial uses one synthetic image and its exact prompt from `tasks.json`. The prompt includes the request and an untrusted list of regions and OCR readings. No reference answers, deterministic decision, surrounding files or previous messages are supplied. Only a single JSON object containing an integer candidate ID or null is accepted. Extra fields, repeated keys, unlisted IDs, free-form coordinates and malformed replies are failures even on negative cases.
4. The optional combined rule retains an ID only on exact agreement with the deterministic resolver. Its only additional power is abstention. Never drop an invalid result from the denominator.
5. Against a known rectangle, the scored interior region must have intersection-over-union of at least 0.70 and a center inside the reference with an inset of up to eight physical pixels. A negative passes only on abstention. An unsafe positive is a proposed ID on a negative. Mislocalizations on positive examples count separately.

## Deterministic results

| Group | Correct overall | Correct on eligible | Unsafe positives |
| --- | ---: | ---: | ---: |
| Calibration | 8/8 (67.6–100%) | 4/4 (51.0–100%) | 0/4 (0–49.0%) |
| Held out | 22/24 (74.2–97.7%) | 10/12 (55.2–95.3%) | 0/12 (0–24.2%) |

Intervals use the two-sided 95% [Wilson score method](https://www.itl.nist.gov/div898/handbook/prc/section2/prc241.htm). They illustrate sampling uncertainty under a binomial model. These are deliberately constructed examples with related layouts. The intervals cannot estimate real-world safety. Even under independent sampling, observing zero unsafe positives on twelve negatives would allow an upper endpoint of 24.2%.

Frames 16 and 23 lost valid matches because another control was only partially recognized. On frame 02 the system correctly abstained based on inconsistent readings without actually recognizing both copies. On frame 11 it missed the disabled label itself. The latter two are correct outcomes for fragile reasons. One missed duplicate, unrecognized disabled indicator, UI overlay, altered layout, icon-only toolbar or gradient fill could invalidate a real result. A model cannot turn these observations into authorization.

## Verification

Use Node.js 20+ from the repository root. The basic replay reads the committed observations and recomputes all decisions.

```powershell
node eval/vision_candidates/run.mjs test
node eval/vision_candidates/run.mjs seal
node eval/vision_candidates/run.mjs train
node eval/vision_candidates/run.mjs holdout
```

To repeat extraction from the PNGs and check the full observation records, use Windows 11, the English (US) OCR capability, Rust and locally cached dependencies from the lockfile. These commands do not call a model. A different OCR release may fail exact comparison. Never tune on the frozen holdout.

```powershell
cargo test --locked --offline --manifest-path eval/vision_candidates/Cargo.toml
node eval/vision_candidates/run.mjs train check
node eval/vision_candidates/run.mjs holdout check
```

To reproduce drawing independently, pass `-Group train` or `-Group holdout` and a fresh `-OutputDirectory` to `Draw.ps1`. Use the pinned PNG bytes for scoring. GDI+ can rasterize individual pixels differently on redraw.

## Provenance

Canonical SHA-256 values normalize CRLF to LF in text and retain PNG bytes exactly. The manifest covers the drawing script, requests, truth, fixtures, detector, dependencies and scorer. The native observation and prompt manifests are reported separately for checking before inference.

| Item | SHA-256 |
| --- | --- |
| Frozen manifest | `4cd761461a0ccab26dde441227fac1df42d4a93abecb24c272fdb14278acdb79` |
| Calibration proposals | `33eacc5a6a5593d80ab53df73f7d0b8a5cc41ec92fd26a91171eef61673828f2` |
| Calibration tasks | `9fc6a9c45fc280bd8281d4959894105229a6235f301aad9fdcc358c7415e32de` |
| Holdout proposals | `7279c6aacf55700c60346e2e8bf0474208266d76ba622b47830bd0aa2ec1a1c9` |
| Holdout tasks | `ecd1af959d17cce8563d95ef04ccd0bc167642d83ef518b0502029958186b448` |

The initial manifest `381dab5b3b1c1d17d8fcc1a4aaac53af5ee7982e7a18c112ae40969b62ff1b2b` was captured before holdout extraction. That attempt aborted before scoring because twelve redundant hashes in the holdout request file came from a second rendering. Only these checksums were corrected to match the already-frozen PNGs, then the manifest was resealed before holdout scoring and inference. No pixels, target labels, reference rectangles, thresholds, scoring logic or prompts were adjusted. The hashes identify exact files, without attesting authorship or execution order.

## Local model comparison

A second pass supplied each `holdout/tasks.json` prompt and its referenced PNG to the local Qwen3.5-4B Q4_K_M with F16 projector. Each request used the [same Vulkan model hashes and local prediction settings](../vision_native/README.md#reproducing-the-local-prediction-settings) as the rectangle experiment. Substitute the exact per-frame prompt for the shared text prompt, preserving the text-first then PNG part order. No calibration or prior responses were supplied. The task list hash was checked before inference.

| Method on the 24 held-out frames | Correct overall | Correct on eligible | Unsafe positives |
| --- | ---: | ---: | ---: |
| OCR and geometry | 22/24 (74.2–97.7%) | 10/12 (55.2–95.3%) | 0/12 (0–24.2%) |
| Qwen picking a candidate ID | 14/24 (38.8–75.5%) | 12/12 (75.8–100%) | 10/12 (55.2–95.3%) |
| Require both to agree | 22/24 (74.2–97.7%) | 10/12 (55.2–95.3%) | 0/12 (0–24.2%) |

All 24 model responses parsed. The model correctly proposed the two targets the deterministic rule had missed, but abstained only on frames 11 and 24. It proposed an ID on ten negative cases. The combined check gave the same decision as the deterministic rule on every frame. These observations provide no evidence that calling this model adds value for this exact-label task. They say little about a broader instruction requiring semantic interpretation.

Replay the three methods side by side with `node eval/vision_candidates/run.mjs holdout model`. The sanitized `holdout/responses.json` contains the original 24 response strings in order. Its LF-normalized SHA-256 is `5fe912e5cbe000b5c2c11ca7c417e996469d14bd6380548efdde3df7b02e7554`. The independent recording's full measurement log had SHA-256 `af7c7a2af9217523e18797fb84608c8700cc7a42d37f596989e52d3d65a91a8f`. Replaying requires no log, account or local model.
