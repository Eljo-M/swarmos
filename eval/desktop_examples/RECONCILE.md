# Check an offline Office reconciliation

Use a trusted checkout, Python 3.11+ and the existing desktop verifier dependencies (`cryptography` and `jsonschema`). Work from stationary local copies. No Office program, email client, guest, model or network is used by the checker.

## Capture

An operator or QA harness must retain the exact reviewed preview separately from the seven-file export. Keep it private. It includes the two basenames, selected amounts, reference IDs and source locations. The export intentionally omits raw sources and their private paths. A source path is never taken from a receipt.

- `view.json` contains the reviewed preview without its `approval` field. The checker also accepts a complete `preview.json` with that field. Preserve the original Rust field order throughout. The synthetic QA fixture writes both forms.
- `pin.json` contains exactly `anchor` from the trusted successful export response, `approval` from the reviewed preview and `view_sha256` from the compact UTF-8 JSON of the separate view. Exclude the trailing newline and preserve Unicode literally. Keep the external pin under a different trust boundary from the files under review.
- A copy of `anchor.json` from an unknown export cannot establish trust. The seven outputs alone are insufficient for this check. An operator who retained only those files needs a fresh review and a new independently captured pin.

## Run

```powershell
python -B eval/desktop_examples/check_reconcile.py <export-folder> <pin.json> <view.json>
python -B eval/desktop_examples/test_check_reconcile.py
```

The signing profile defaults to `Ed25519-SW`. Add `--algorithm ES256-TPM-PCP` only when the separately established policy requires the P-256 profile. Supply both `--statement <statement-file> --ledger <ledger-file>` to verify the original byte lengths and hashes against the sealed inputs. These optional files are read for hashing only. Success returns exit code 0 and aggregate JSON. Errors return 1.

For a synthetic release exercise in the prepared SwarmOS-L2 test environment, set `SWARM_KEEP_RECONCILE_QA=1` for the test process and run `cargo test --locked --offline -- reconcile::tests::guest_all_dispositions --ignored --nocapture` under `desktop`. That opt-in test uses two private WSL readers and synthetic inputs. It prints a new QA directory and the pin digest. The Rust test configuration uses software signing. Keep the printed digest outside that directory. The test bypasses the desktop dialogs and never starts Office, a mail client or a model.

## Scope

The checker verifies the independent anchor, policy, ordered 14-record signature and Merkle chain, two input digests, reviewed rows, operation targets and output inventory. It recomputes totals in integer cents, exact reference grouping, credits, missing matches, duplicates and variances. Duplicate entries count in totals and have no per-reference difference. All numeric and missing cells, source locations, Word paragraphs and the recipient-free unsent MIME message must agree with the review. The accepted Office templates contain only fixed local relationships and typed content. Versions 2 and 3 add example rows to the brief. Version 3 preserves rules across empty cells without assigning any amount.

A valid report establishes consistency between recorded inputs, reviewed projections and current output bytes. It cannot establish that a human approved the task, that a payment occurred, or that the data were accurate. The verifier cannot attest hardware, reproduce PDF extraction, prove a UI rendered the files, or determine what happened after an unsent draft was saved. In particular, [Poppler layout extraction](https://manpages.debian.org/testing/poppler-utils/pdftotext.1.en.html) can diverge from visible pages. Check the original records before using the results. The optional native Office run has a separate approval and receipt chain.
