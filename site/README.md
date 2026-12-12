# SwarmOS project site

Open [index.html](index.html) from an extracted source tree. The page uses relative paths to the recorded Observatory, paper and raw results. No build, web server or model is required. The repository link opens GitHub and requires access.

The animated field is an illustration. The comparison controls use measurements from the two JSON reports. To regenerate those values, run `python3 site/extract.py` from the project root. Run `python3 paper/reproduce.py` to check the paired comparisons independently.

## Try the evidence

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
