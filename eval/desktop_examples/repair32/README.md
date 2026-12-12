# A real local model repairs a packing calculator

On the Windows release built from b8fc69e321107e2f76cbf0434ed9aba3fffedd7e, a QA operator supplied a deliberately faulty static calculator and eight fixed browser operations. The script added the box and item counts. Two disposable Chrome sessions in the dedicated WSL guest each entered 7 and 3, clicked Calculate and read 10 where the test expected 21. The first test stopped at that fourth operation in each view.

The selected local Qwen3.5 4B Q4_K_M model proposed a replacement app.js. The operator reviewed the exact SHA-256 of that proposal. Fresh sessions each repeated the unchanged interactions, reached 21, then entered 4 and 6 and reached 24. Both ran all eight operations. The local export preserved the three reviewed files with Windows ZoneId 3. The harness accepted only the exact native dialogs for this synthetic project in its own process. No external service, user document or unattended approval for ordinary projects was involved.

## Independent review

Run this from the repository root using the Python environment of the receipt verifier.

```powershell
$f = 'eval/desktop_examples/repair32'
python -B eval/desktop_examples/check_lab.py "$f/fixTest" "$f/fixTestPin.json" --algorithm ES256-TPM-PCP --parent "$f/firstTest" --parent-pin "$f/firstTestPin.json" --generation "$f/fixDraft" --generation-pin "$f/fixDraftPin.json"
```

There are 12 first-test signatures, three on the repair proposal and 20 on the second test. The five export signatures and Windows alternate data streams are local evidence only. The repository contains inert JSON records including the source and screenshots. Do not run the embedded script on a host machine. Git does not preserve NTFS alternate streams.

| External pin | SHA-256 |
|---|---|
| firstTestPin.json | 4ec1d32295709de35ace14c7986384f7f8c520bc02343ad318360edf1114850b |
| fixDraftPin.json | 2746d642f2715771bacb6adf9db1ba8342dc61e08b5e2d3dfe5306a13054b997 |
| fixTestPin.json | 9621fa17dc05354d62c15b4e240e1d25f313f1e98aac08eac7b2bf2aa243975c |

Compare against separately stored trusted pins. A folder and its adjacent pins alone can be replaced together. These signatures cover observations under one public key. They cannot independently establish model authorship, hardware attestation, operator identity, the actual sandbox boundary or behavior for other inputs.

This measures repair on one synthetic project. Earlier free-form generation attempts failed on invented control IDs and a truncated stylesheet. Those failures did not produce passing projects. This run gives no estimate of success on arbitrary projects.
