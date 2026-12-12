# Windows and WSL exchange · Wave 17

Captured on Windows from private candidate fafed52. Model inference used only the bundled Qwen2.5 0.5B Instruct Q4_K_M. The synthetic source is plain text with an intentionally formula-like cell in the first column. Treat its contents as untrusted CSV data. No cloud request, personal documents, screen captures or model weights are included.

The input was the exact source.csv.txt bytes. The user question in this run was “In one sentence tell me how many rows have a blank value in column 2, and report the sum exactly.” The test selected three specialists. These were Analyst, Auditor and Analyst in order. The model proposed the assignments. The app matched them to supported checks of totals, missing values and numeric counts. It kept model drafts separate and used the checked values for the answer and exported files.

The seven directories under chains each contain their original anchor and signed stream. Verify the independently supplied manifest before interpreting them. The manifest hashes the uppercase SHA-256 of each original anchor in ascending directory order with a CRLF after every digest, including the last. The final digest is SHA-256 over those ASCII bytes. Retain every trailing tab and original line ending.

* analysis covers the input bytes through the isolated CSV aggregate.
* chat covers proposed and matched assignments, the three model drafts and checked contributions, and the model answer and local calculation. A computed contribution replaces the corresponding draft for later export. `team.assignments` hashes the accepted roster before execution. Input text, requests and original drafts are not carried in the proof.
* windows covers the four file exports, including Answer.txt. The three agent streams cover concurrent WSL editor work and readback using the checked contributions. The scheduler allows two active jobs at a time.
* desktop covers the native Windows session. Slot zero loaded and sorted the column totals, slot one checked completeness and slot two inserted the checked note. The table, checklist and additional note are under outputs. There are 18 recorded operations on one display. The single Windows parent window hosts three separate controls. This run did not automate external office apps.

Each native event after host.start commits to SHA-256 of compact UTF-8 JSON for `["swarmos.windows.event.v1",mode,display,event]`, preserving object field order from desktop.json. The digest inside the event covers the readback bytes. Times are observations by the desktop host. They do not measure compositor frame rate, hardware input or cloud latency.

Test the generic signatures, Merkle prefixes and native event commitments with `python -B eval/desktop_examples/check_mixed.py <independent-manifest-sha256>`. This local check is separate from Laptop 1's full semantic checker. The chains use Ed25519-SW. They do not attest hardware, establish human consent or prove arbitrary model statements.
