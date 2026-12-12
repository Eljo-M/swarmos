# Offline v1 receipt verifier

Use Python 3.10 or newer with cryptography installed. This verifier has no application or network dependency. It reads a JSONL stream, checks each original signed byte string and recomputes the prefix tree with logarithmic working storage. Its local input limits are 2 MiB per line, 64 MiB total and 65,536 records.

Obtain the anchor through a separately trusted channel. Check its provenance before use. Supply the challenge you issued before execution. The trust decision depends on both inputs. A proof and an anchor from the same untrusted sender cannot establish identity. A repeated valid proof will still verify. Issue a new random challenge for each new operation and consume it once in the calling system.

```sh
python3 verify.py run.jsonl --anchor trusted.json --nonce "$CHALLENGE"
python3 -B test_verify.py
```

Success means the supplied key signed one consistent chain ending at the pinned count and digest. A signed failed operation can pass that check. Inspect `last_status` separately. This verifier does not reproduce tools, attest a machine, evaluate the content of a policy or prove the absence of external side effects.

## Generate a fresh local proof

From this directory on Linux, compile the checkpoint probe against the actual snapshot implementation and OpenSSL. The probe writes only inside a new temporary directory. It records a baseline, edits one file, checks the difference and restores the baseline. The capture process signs the three observations after the probe returns, using an ephemeral software key. No private key is written. Use a fresh directory for every run.

```sh
set -eu
d=$(mktemp -d)
g++ -std=c++20 -O3 -Wall -Wextra -Werror -I../../engine checkpoint.cpp \
    ../../engine/storage/cow_fs.cpp -lcrypto -pthread -o "$d/checkpoint"
challenge=$(openssl rand -hex 32)
python3 capture.py "$d/checkpoint" "$challenge" > "$d/run.jsonl" 2> "$d/anchor.json"
python3 verify.py "$d/run.jsonl" --anchor "$d/anchor.json" --nonce "$challenge"
```

The first published challenge uses `l1-anchor.json`. Its plan digest covers the ordered operation arrays encoded as compact JSON. The policy digest is SHA-256 of the ASCII label `disposable-workspace-only`. The rollback pointer is the original content-addressed root. The private snapshot store itself is temporary. The root identifies a state and does not grant access to restore it.
