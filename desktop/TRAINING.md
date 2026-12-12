# Reviewed planner examples for Unsloth

SwarmOS can turn the structure of completed local Work runs into text examples for supervised fine-tuning (SFT). The export is optional and local. It never loads a model, starts Studio, uploads files, trains weights or promotes an adapter.

## Review and export

1. Finish a local Work plan with two to six verified outputs in the current conversation. A planned action, partial result or failed readback cannot supply an example. The supported actions are inspection of selected text, an edit to a copy, reviewed table totals, a report, a checklist, a static page and an unsent mail draft. Each job can depend on one earlier job. Network grants (including local API servers), billed runs, connectors and critical actions are excluded.
2. Select up to 32 examples, including at least one for training. Reserve independent workflows as a holdout. The app rejects duplicate runs, repeated normalized prompts or targets, and a matching set of tool types on opposite sides of one split. Review for paraphrases, shared documents and near duplicates across different exports yourself.
3. Read both messages of every example. The sequence, action types and dependencies come from the signed plan and completed actions. Generic role labels and descriptions are generated locally. They are synthetic descriptions of the execution. No original goal, arbitrary agent name, filename, document text, model response, screenshot, argument or account is copied into the messages.
4. Edit public task descriptions or the request as needed. You own the edits. The app records whether a row changed and fixes tool types and dependencies. Filters reject many secret, path, URL and identifier patterns. Names, distinctive phrases or misleading summaries can still pass. Remove private material and confirm reuse rights. Discard unsuitable examples.
5. Review the exact messages and match the review fingerprint in the one-time Windows confirmation. The fingerprint is the SHA-256 of the proposed compact manifest. A preview expires in ten minutes. A replaced, cancelled or consumed preview requires another review. Export checks the receipts and local output bytes again. Use only a completed, verified `training-<run>` folder.
6. Keep the files private. **They are plaintext.** A crash or interruption can leave an incomplete `export-pending-*` folder. Never train on it. New Chat clears in-memory candidate, review and verification state and the associated folder shortcuts. It leaves existing local files in place.

## What the trainer sees

Only `sft.jsonl` is training input. Keep `holdout.jsonl` separate if present. Each UTF-8 line contains a single `messages` array with a user message and an assistant message. The assistant content is a JSON **string**. The following one-line example came from a synthetic inspect-and-edit run through the real local Work scheduler.

```json
{"messages":[{"content":"Step 1. Inspect the selected text file. Step 2. Wait for step 1. Apply the approved replacement to a new copy.","role":"user"},{"content":"{\"jobs\":[{\"after\":null,\"role\":\"Analyst\",\"task\":\"Inspect the selected text file\",\"tool\":\"inspect\"},{\"after\":0,\"role\":\"Editor\",\"task\":\"Apply the approved replacement to a new copy\",\"tool\":\"edit\"}]}","role":"assistant"}]}
```

The target is checked with the desktop planner parser before export. There are two shapes.

| Profile | Applies to | Job keys | Dependency |
|---|---|---|---|
| Constrained | Includes inspect, edit or table | `role`, `tool`, `task`, `after` | `null` for none, otherwise an earlier zero-based index |
| Editorial | Only reports, checklists, pages and mail | `role`, `tool`, `headline`, `uses` | `0` for none, otherwise an earlier one-based position |

These examples teach a specific planning format. They omit runtime system instructions, capability grants and file selections. Evaluate the target model using the actual application prompts and sampler. The text export is separate from the screenshot/UI Automation trajectory schema and the attestation requirements of `eval/unsloth_bridge/trajectory_exporter.py`.

Unsloth documents conversational role/content datasets in the [dataset guide](https://unsloth.ai/docs/get-started/fine-tuning-llms-guide/datasets-guide). The upstream [Studio dataset conversion code](https://github.com/unslothai/unsloth/blob/main/studio/backend/utils/datasets/format_conversion.py) and [local training worker](https://github.com/unslothai/unsloth/blob/main/studio/backend/core/training/worker.py) are useful compatibility references. For a separate authorized Studio trial, import only `sft.jsonl` as conversational messages. Inspect the formatted sample, assistant loss mask and token length with the target tokenizer before any training. A dry run here checks file compatibility only. Actual import depends on the installed Studio version.

## Independent offline check

Use a trusted checkout with Python, `cryptography` and `jsonschema`. Keep a separate trusted copy of the complete `training_export` result outside the evidence folders. Use that result as `review-pin.json`. Its exact fields are `run`, `folder`, `hash` (SHA-256 of `sft.jsonl`), `holdout_hash` (nullable), `train`, `holdout` and `anchor`. The anchor contains `v`, `run`, `nonce`, `public_key`, `final_hash` and `count`. Never reconstruct trust from the directory being checked. Preserve the review fingerprint separately when matching the original consent.

From the repository root, verify stationary local copies and repeat `--source` for each original Work directory. Source folders can contain private documents. Keep them local and separate from training input.

```powershell
python -B eval/desktop_examples/check_training.py C:\Evidence\training-RUN C:\Pins\review-pin.json --source C:\Evidence\work-SOURCE
```

- The default signing policy is `Ed25519-SW`. Add `--algorithm ES256-TPM-PCP` only for an independently expected P-256 profile. A valid signature alone cannot prove hardware attestation.
- With all source folders supplied, the checker compares source anchors, signed plans, grants, action sequence, dependencies and readback hashes against the current output files. Supplying only some sources fails. Omitting all source folders checks export integrity and signed commitments only. Check `source_chains_checked` in the output.
- The export inventory contains `anchor.json`, `receipts.jsonl`, `manifest.json`, `sft.jsonl` and optionally `holdout.jsonl`. The manifest commits to each line including its LF terminator, its split, schema, edit status, tool family and the source plan, anchor and final hashes. Protect these sidecars because the hashes can link runs. Receipts cover approval, one readback per dataset and the final ordered dataset hashes.
- A successful check establishes consistency with the supplied trust pin. It cannot establish human approval independently, recover hidden source arguments, validate the truth of descriptions or answers, establish data rights, or measure model quality.

## Synthetic reproduction

Use the Windows desktop build prerequisites and the reviewed native companion digest for `SWARM_HOST_SHA256`. The explicit ignored fixture creates a fresh directory under the repository's `work` directory, runs the inspect and edit tools on synthetic data and saves a pin beside the result. It substitutes a test approval callback. Its co-generated pin exercises interoperability only.

```powershell
New-Item -ItemType Directory -Force -Path work | Out-Null
cargo test --offline --locked --manifest-path desktop/Cargo.toml training::tests::synthetic_training_fixture -- --ignored --exact --nocapture --test-threads=1
python -B -m unittest eval.desktop_examples.test_check_training
```

Use the printed training folder, its sibling `work-*` source and sibling `review-pin.json` in the verification command above. The existing trainer can also run a weight-free format check.

```powershell
python -B eval/unsloth_bridge/train_unsloth_swarmos.py --data C:\Evidence\training-RUN --out C:\Evidence\unused --mode sft --dry-run
```

## Before any specialist promotion

A single successful example is a format test. Collect varied, rights-cleared examples and freeze a separate, unseen evaluation set. Compare base and candidate using the same schema, temperature, resource ceiling and test tasks. Record parse rate, exact tool and dependency accuracy, end-to-end verified completion, refusal of unauthorized requests, leakage checks, memory and latency. Reject regressions and measure uncertainty before drawing conclusions from small samples. Preserve immutable base and adapter hashes, require separate approval for activation, and verify rollback to the previous adapter. Training, promotion and rollback remain external evaluation steps.
