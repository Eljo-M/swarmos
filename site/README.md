# SwarmOS project site

Open [index.html](index.html) from an extracted source tree. The page uses relative paths to the [read-only replay](../web/replay.html), paper and raw results. No build, web server or model is required. The repository link opens GitHub and requires access.

The first view shows a knot of miniature cursors between two pointing hands. Choose **Try loop** to switch to the infinity shape. Drag or use the arrow keys to turn the knot. Shift with an arrow key brings nearby cursors into focus. Home resets the angle. Pause freezes the motion, and reduced motion starts still. The contrast button switches to the minimal view. Both styles scroll in normal document flow.

The animated field is an illustration. The comparison controls use measurements from the two JSON reports. To regenerate those values, run `python3 site/extract.py` from the project root. Run `python3 paper/reproduce.py` to check the paired comparisons independently.

## Try the evidence

The Windows preview shows six original PNG captures from one approved offline test of the generated seed tray planner. Two Chrome profiles ran in the same dedicated WSL environment. Each checked a different input and compared the result with an independent count. The times start separately for each browser. The 224 ms overlap measures the intersection of the two test intervals. It describes that example only.

Choose **Inspect the test**, then use the arrow keys or buttons to compare the initial pages, recorded click positions and final results. Escape closes the viewer. Viewing the captures starts no new test. Run `node site/check_preview.cjs` to compare the exact image bytes with their recorded SHA-256 digests and check the offline viewer. Those checks do not establish publisher identity.

The workspace runs entirely in the browser. Select Separate extra copies and edit the second brief. When the contents differ, there is no duplicate to move. Start over, approve the plan and edit a file. Restore refuses to discard those edits. Undo the post-move edits to return to the saved version and restore the folder. The optional JSON log contains sample filenames, destinations and SHA-256 checksums. It is unsigned and separate from the recorded Linux proof.

With CHROMIUM configured as described below, run `node site/check_workspace.cjs` for the keyboard workflow at four viewport widths. Run `node site/check_motion.cjs` to compare scrolled and idle frames at the same animation time. Run `node site/check_capture.cjs` to compare the four outcome cards against the source recording, including the merged file digest, blocked publication and restored root.

Use a browser with Web Crypto Ed25519 support. Choose an arithmetic example, change the recorded answer or alter a digest, then verify again. The lab checks signatures locally against the bundled public key. This checks consistency with that key. Authenticating the publisher separately requires a trusted copy of the key or distribution checksum.

The model comparison replays saved responses from two local Qwen2.5-0.5B-Instruct files. Toggle the scoring rule and inspect the mismatches. The small arithmetic set and differences in conversion make this a pipeline check. Neither model is distributed here.

## Generate a fresh batch

On Linux, build the release kernel first. Set `LIB` to the absolute path of its static archive. Install the kernel development dependencies, nlohmann/json and Python cryptography. Run the following from the repository root in Bash.

```bash
set -euo pipefail
t=$(mktemp -d)
cc -std=c11 -O3 -Wall -Wextra -Werror -static site/examples/check_sum.c -o "$t/check"
g++ -std=c++20 -O2 -Wall -Wextra -Werror -Icontracts site/examples/signed_examples.cpp \
    "$LIB" -lcrypto -lseccomp -pthread -o "$t/generate"
mkdir "$t/workspace"
"$t/generate" "$t/workspace" "$t/check" | python3 -B site/examples/verify_examples.py "$t/datasets"
```

Each run creates a fresh in-memory signing key and timestamps. The verifier expects a direct pipe from the trusted generator. It checks both execution outcomes and exports the verified examples under the temporary directory. Keep these local exports outside the source tree.

The replay opens a recorded demonstration. Playing it does not run a model, start a daemon or change the host workspace. Follow the [project guide](../README.md) to start a local session.

## Inspect a restored file

The checkpoint diagram shows the three signed observations from the Linux snapshot probe. Select a step, use the arrow keys to inspect the other records, and press Escape to return to the triggering button. The page checks the bundled anchor and each Merkle prefix offline. To check publisher provenance, fetch the [anchor](../eval/receipt_verifier/l1-anchor.json) separately from a trusted revision and verify the downloaded JSONL with the [independent verifier](../eval/receipt_verifier/README.md).

The browser checks use Playwright Core and a local Chromium executable. Set the CHROMIUM environment variable to the executable path and run `node site/check_history.cjs` from the repository root. The tests exercise pointer, keyboard and touch input, reduced motion, pause, modal focus, exported records and rejection of a one-bit change.
