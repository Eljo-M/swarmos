# Verify a Project Lab run offline

Use Python 3.10 or newer with the repository's receipt verifier dependencies, including `cryptography` and `jsonschema`. Start in the root of a trusted checkout. Keep the evidence stationary on a local disk. Never open the exported project to perform this check.

## Reproduce the published repair

The [packing calculator example](repair32/README.md) has a failed test, a proposed change to `app.js` and a retest with the original eight operations on each viewport. The first calculation produced 10 instead of 21. Both new seats recorded 21 and then 24. The three external pin digests are listed in the example. Compare them with independently retained copies if provenance matters.

```powershell
$f = 'eval/desktop_examples/repair32'
python -B eval/desktop_examples/check_lab.py "$f/fixTest" "$f/fixTestPin.json" --algorithm ES256-TPM-PCP --parent "$f/firstTest" --parent-pin "$f/firstTestPin.json" --generation "$f/fixDraft" --generation-pin "$f/fixDraftPin.json" --require-repair-trace
python -B eval/desktop_examples/test_check_lab.py -v
```

The checker verifies 12 initial test records, three proposal records and 20 retest records. The `receipts` count applies to the main recording only. This example predates per-step replay. The two final screenshots remain independently checkable. Its historical guest policy digest is `12edc7a474083f2dcd9e16fec575168a00964b9ace4be6f3790ddd3199be9a44`. Reconstructing that digest with `--require-guest-policy` needs the original guest files with their original line endings. Git does not preserve the local export's Windows security streams, so the published example omits the export.

## Check your own capture

Save each pin separately from the evidence at the time of review and completion. An adjacent pin copied from the same untrusted source cannot establish trust. Select the signing profile independently. The default is `Ed25519-SW`. Use `--algorithm ES256-TPM-PCP` for P-256 platform receipts. The verifier never retries under a different algorithm.

| Input | Trusted JSON fields | Verified relationship |
|---|---|---|
| Main test directory and pin | `anchor`, `plan_hash`, `draft_hash`, `policy` | The fixed operations, two seats, exact readback hashes, bounded PNGs and final pass or failure |
| `--parent` and `--parent-pin` | Same fields as the main test | Failed predecessor, unchanged goal and checks, matching guest policy and changed source |
| `--generation` and `--generation-pin` | `anchor`, `draft_hash`, `model` | Role ordering and exact equality of generated and tested drafts. A generated repair needs the parent pair and may change only the script |
| `--export` and `--export-pin` | `anchor` | Passing test, exact bytes and readbacks for `index.html`, `style.css` and `app.js`. Windows also requires each original `Zone.Identifier` stream with ZoneId 3 |

For a new two-seat run, replace the example paths with the directories and separate pins. Add the optional pairs above when their evidence is available.

```powershell
python -B eval/desktop_examples/check_lab.py TEST_DIR TEST_PIN.json --require-guest-policy --require-replay
```

Exit 0 indicates two recorded passes. Exit 2 means valid evidence of at least one failed seat. Exit 1 means rejected evidence. Invalid command-line usage also exits 2 through Python's argument parser. Automation should require a parsed JSON result for every accepted recording.

## Read the result

- `guest_policy_checked` compares the guest controller, X11 policy and project worker bytes in the trusted checkout with the signed commitment, including the expected Chrome version, limits and viewports. A matching digest cannot prove historical enforcement.
- `repair_verified` requires a signed text or value mismatch followed by a pass on both views. A fill failure, blocked request or timeout alone cannot establish a repaired assertion.
- `--require-repair-trace` additionally requires the generated repair and reconstructs the exact serialized request from the failed seats, original script, goal, markup, checks and fixed repair instructions. It accepts only a matching signed plain JavaScript reply with or without its final newline. If the model wrapped its answer in Markdown, or another build used different instructions, the strict check can fail even for a valid draft. Without that option, inspect `repair_request_checked` and `repair_reply_checked` separately. Other generation exchanges remain commitments.
- `--require-replay` requires both signed seat files to carry the timeline. A timeline has one sample per recorded operation except when a script, policy, asset or timeout failure requires an empty timeline. Sample times are nondecreasing within one seat. They cannot establish simultaneous execution across seats. `replay_samples` counts records, `replay_frames` counts available bounded pre-action PNGs and `replay_points` counts observed coordinates of successful clicks within the measured boxes. Missing points stay unknown. `screenshots` counts only final seat images.
- Every replay sample is covered by the signed hash of its complete seat. The checker validates framing, positions, clocks and data integrity. It never executes page code or interprets pixels. A valid signature cannot independently establish historical consent, model authorship, hardware attestation, isolation or behavior for untested inputs. Keep potentially sensitive source, screenshots and goals private.
