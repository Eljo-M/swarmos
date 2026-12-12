# Offline v1 receipt verifier

## Commons gallery

Run from the repository root with the challenge and the reviewed plan digest supplied separately. Use a stationary copy of the run directory and an independently trusted anchor. The checker never visits a URL.

```powershell
python -B eval/receipt_verifier/verify.py run/receipts.jsonl --anchor trusted/anchor.json --nonce $challenge --gallery run --plan-sha256 $reviewedPlan
```

For an independent pin on the exact candidate list, add `--candidates-sha256 $reviewedCandidates`. Without it, the signed search event still binds the file. The result distinguishes the two cases with `candidates_pinned`. A local `--consume-in` ledger accepts the challenge only after all file reads and checks pass.

The profile binds compact UTF-8 plan.json, candidates.json, photos.json and numbered JPEGs. It checks candidate attribution, distinct source selections and output digests, worker assignment, the ordered pick, fetch and write transitions per slot, and the final manifest. Other slots can progress between these transitions. Limits are 256 photos, 8,192 candidates, 16 MiB per JPEG and 256 MiB of JPEG data per run.

The default accepts only first-attempt success. Add `--gallery-retries` to allow up to three selections per slot. A failed fetch must preserve its URL hash. A blocked duplicate must preserve the observed input hash. The same worker must then select an unused candidate. Every slot still requires a verified write. The checker reports duplicate decisions as recorded by the producer. It cannot independently reconstruct the perceptual comparison from a rejected input digest.

To inspect a signed failed finish, use the separate audit command with both pins.

```powershell
python -B eval/receipt_verifier/audit_gallery.py run --anchor trusted/anchor.json --nonce $challenge --plan-sha256 $reviewedPlan --candidates-sha256 $reviewedCandidates
```

Exit code 2 means the signed failure was consistent. The report sets `chain_verified=true`, `verified=false` and `gallery_complete=false`. Exit code 1 indicates an invalid or unreadable recording. This audit never consumes a challenge. Only the ordered, possibly empty set of successful slots in photos.json is read back. Unlisted files are outside the audit. A blocked selection alone cannot distinguish a stop request from a timeout. Truncated streams without a signed finish are rejected.

The checker matches file bytes and frame dimensions without decoding pixels. It cannot confirm the remote response, the accuracy of the search, the validity of a license or whether an input produced the reported output. A signed input digest alone cannot establish those facts.

## Two-server mutation check

Build an interactive browser exercise with `python -B eval/receipt_verifier/export_relay.py eval/desktop_examples/mcp21 relay-preview`. The destination must be new. Open `relay-preview/index.html` in a browser with Web Crypto Ed25519 support. Swapping replies preserves the signature bytes and both totals. The ordered assignments fail. Flipping one signature bit independently exercises the signature check.

The exporter checks the exact pinned recording and runs the offline verifier before writing files. The browser recomputes receipt signatures, chain links, response digests and sums with the bundled key. This is a teaching example for that recording. Independent trust and full policy checks belong in the verifier. To embed it, use the section from `relay/relay.html`, the exported stylesheet and both deferred scripts in capture.js then relay.js order.

Run `python -B eval/receipt_verifier/mcp21.py eval/desktop_examples/mcp21` from a checkout containing the synthetic desktop capture. The capture can also be supplied as a separate directory from revision `fc53a08972467a67a90514a0f626d980308f04cc`. No servers, credentials or model are required.

The checker verifies the ten signed observations before testing every signature bit independently. It swaps differing fields between same-named tools, crosses task slots, changes each exported byte and substitutes response fields. These comparisons exercise the recorded commitments offline. The result reports server timing separately. The client signatures establish the order of recorded preparations and responses. The unsigned handler intervals provide evidence of overlap on the test host.

## Desktop team-v2 projects

The default team-v1 reader and the original fixed-role conversation remain available. Select team-v2 explicitly for signed assignments, a bounded answer retry, checked contributions and ordered Windows project events. There is no automatic fallback after a profile mismatch.

Run `python -B mixed17.py` to verify the bundled mixed exchange against its independently supplied anchor checksum. The check reconstructs the three accepted tasks, recomputes the column counts and decimal total, verifies the guest reports including their final LF, and matches the native table, checklist and extra note to the signed events. It checks the answer for this fixture only.

```sh
python -B bundle.py "$chains" --profile team-v2 --manifest-sha256 "$pin" \
  --roles Analyst Auditor Analyst --assignments "$roster" --csv "$source" \
  --expected-answer "$answer" --project "$outputs" --replay "$recording"
python -B table.py "$source" "$outputs"
```

Supply the exact compact pre-dispatch roster, including empty output strings, and an independently calculated expected answer. Inputs are optional except for the pin and chains. Native replay requires the project directory and original CSV. Supply a stationary copy. The verifier checks host event field order, target coordinates, time ordering, table row and checklist prefixes, note insertions, sorting, saves and host plan linkage. The policy digest is opaque without the companion executable. Recorded actions do not establish physical input, operator consent or display attestation.

## Desktop team-v1 exchange

Run from this directory against a stationary local copy. The existing fixed-role v1 conversation profile is unchanged.

```sh
python -B bundle.py "$exchange" --manifest-sha256 "$pin" --roles Analyst Auditor --csv "$source"
python -B facts.py "$source" "$summary"
python -B facts.py "$source" "$profile" --profile-json
```

Obtain the checksum independently. Sort chain folders by name. For each anchor.json append its uppercase SHA-256 hex digest and CRLF. The SHA-256 of that byte sequence is the pin. Each folder must contain only anchor.json and receipts.jsonl. The profile requires chat and windows, with optional analysis, desktop and a complete set of agent1 through agent4 folders for the team size.

The verifier checks one signer, distinct runs and challenges, zero to four specialists, pairwise dispatch, editor input commitments, note export and readback digests, and per-target action order. Supply --roles to pin ordered export labels, with no labels for solo. Repeated roles are valid. Omit the flag to inspect the signed labels without independently asserting them.

With --csv the original bytes must match the reader input and the independently calculated summary must match its signed digest. The standalone checker compares a UTF-8 LF summary or reader JSON using integer millionths. Neither checker evaluates free-form answers. Without the original plan, assignment text, frame data and saved documents, the exchange cannot establish task quality, application behavior or native file contents. Offline inspection does not authorize actions or establish freshness.

Use Python 3.10 or newer with cryptography installed. This verifier has no application or network dependency. It reads a JSONL stream, checks each original signed byte string and recomputes the prefix tree with logarithmic working storage. Its local input limits are 2 MiB per line, 64 MiB total and 65,536 records.

Obtain the anchor through a separately trusted channel. Check its provenance before use. Supply the challenge you issued before execution. The trust decision depends on both inputs. A proof and an anchor from the same untrusted sender cannot establish identity. A repeated valid proof will still verify. Issue a new random challenge for each new operation and consume it once in the calling system.

```sh
python3 verify.py run.jsonl --anchor trusted.json --nonce "$CHALLENGE"
python3 -B test_verify.py
```

Add `--consume-in /path/to/local.sqlite` for single-use acceptance on one machine. Use a stable caller-owned local directory and keep the database out of sync folders. The verifier commits a unique nonce only after every check succeeds. Deleting or replacing the database loses its replay history. This ledger does not coordinate distributed execution.

## Check what was reviewed

Record the SHA-256 of the exact approved plan bytes before dispatch. A change in spacing, field order or line endings changes this digest. Pass it as 64 lowercase hexadecimal characters. If the workflow uses one policy proof for the entire run, supply its independently reviewed digest as well.

```sh
python3 verify.py run.jsonl --anchor trusted.json --nonce "$CHALLENGE" \
  --plan-sha256 "$REVIEWED_PLAN" --policy-sha256 "$REVIEWED_POLICY" \
  --consume-in "$LEDGER"
```

Each option is independent. The verifier checks the supplied values on every signed record before opening the ledger. It reports the matching values in `reviewed_plan_sha256` and `reviewed_policy_sha256` only for supplied options. For a workflow with distinct policy proofs per action, omit the constant policy option and check each decision using the corresponding workflow rules. A digest match alone does not establish that a tool honored its grant.

For a desktop work plan, use the copy saved at review time. Keep the expected plan digest separately if the plan travels with the receipts.

```sh
python3 verify.py receipts.jsonl --anchor trusted.json --nonce "$CHALLENGE" \
  --work-plan plan.json --plan-sha256 "$REVIEWED_PLAN"
```

The work profile requires v1 nodes in prerequisite order, unique node IDs, bounded integer limits and tool names listed in the grant. It hashes the plan file exactly as read. It hashes the grant separately as UTF-8 JSON with recursively sorted keys, compact separators and original array order. Every record must carry both digests and the reviewed run ID. A separately supplied digest must also agree.

The result covers plan structure and signed commitments. It cannot establish when approval happened, whether a grant was spent exactly once, which server handled an action, whether independent jobs overlapped or what the user was billed. Check those claims against the corresponding execution records.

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

## Mixed workspace and file scopes

By default, every pre-state must match the preceding post-state. For a completed workspace import, organization and rollback audit, pass the original plan with the --audit-plan option. Its exact SHA-256 must match every signed plan digest. The audit checks consecutive paired imports, the signed snapshot boundaries, each indexed file readback against its plan assertions, paired moves, reverse restores and removal of the recorded empty folders. Only the readbacks inside that snapshot group use file scope. The final workspace must equal the post-import checkpoint. These checks cover signed observations, not independent reads from a remote disk.

Run all tests with Python unittest discovery from this directory using python3 -B -m unittest discover.

### Approval binding

The workspace profile is specific to the desktop v1 copy organizer. It checks the grant, goal, ordered dependencies, roles, per-item arguments and paired assertions for up to 32 selected files. It recomputes the approved decision digest over the grant and plan hash, using sorted compact JSON, and checks it against every signed policy proof. This rejects a substituted decision even if it stays constant throughout a valid chain. It does not establish that a person clicked approval. The receipts do not contain a trusted execution clock or original input sizes. The expiry and byte limit can only be checked for valid bounds here. Live enforcement belongs to the producer.

### A refused restore

The audit profile numbers selected files from zero without gaps. It requires one policy digest across the run and the Snapshot rollback pointer from snapshot preparation onwards. A blocked observation is permitted only after workspace verification and before preparing the first restore. It must have identical before and after hashes, different from the committed root for that scope. Use rollback.check for a workspace conflict and rollback.snapshot.check for a snapshot conflict. These readings never replace either committed root.

After one or more refusals, the producer must verify the original snapshot in rollback.snapshot.recheck and then the organized workspace in rollback.recheck. Each reading is a verified, read-only observation of its own committed root. The next record must prepare the first reverse move. A valid completed audit reports the number of blocked observations. Neither the identity of the outside editor nor the intermediate edits are proven. The plain chain profile still rejects any discontinuity.

## Conversation and note export

Pass `--conversation commitments.json` for a single completed desktop turn or its saved notes. Use a separately trusted file containing exactly five fields. Each digest is lowercase SHA-256 hex. Generate commitments from the original requests and outputs independently of the receipt stream. A self-supplied transcript and key cannot prove who answered.

| Field | Turn | Saved notes |
| --- | --- | --- |
| kind | turn | notes |
| plan_hash | Hash of the compact array containing model ID, prompt, swarm boolean and read-only-conversation | Trusted final body hash of the source turn |
| policy_proof | Hash of the compact array containing no-tools, provider and model ID | Hash of the UTF-8 string user-approved-new-text-files |
| requests | Object mapping each role to the hash of its exact serialized request body | Empty object |
| outputs | Object mapping each role to the hash of its exact returned UTF-8 text | Same object verified against the source turn and saved file bytes |

Use the exact role key `lead` for a solo response. Include both `Writer` and `Reviewer` for a swarm. The desktop producer uses compact UTF-8 JSON with sorted object keys for model requests. Supply every role commitment independently, including the lead request with the relevant history and role outputs. For the two peer roles only, either answer may arrive first. Each must match its own prepared request. The lead follows both. A note export pairs each prepared write with its verified readback in Answer.txt, Writer.txt, Reviewer.txt order, omitting peer files for a solo response.

The signature chain, Merkle prefixes, plan, decision digest, count and terminal pin still cover every event in recorded order. This scope checks commitments. It cannot prove model identity, response quality, human consent or a remote file read.

## Windows platform signing

Use Windows with TPM 2.0 for this local measurement. The producer asks the Microsoft Platform Crypto Provider for an unnamed ECDSA P-256 key, checks the hardware provider flag and zero export policy, and signs a readback of verify.py. It releases the handle when done. Missing hardware or a denied request ends the operation. The command has no software retry.

```powershell
$challenge = python -c "import secrets; print(secrets.token_hex(32))"
python -B platform_key.py observation --nonce $challenge
python -B verify.py observation/receipt.jsonl --anchor observation/anchor.json --nonce $challenge --algorithm ES256-TPM-PCP
```

The verifier defaults to Ed25519-SW. Set the expected profile independently. The P-256 profile uses an uncompressed SEC1 public point, SHA-256 over the v1 domain and original body bytes, and fixed-width unsigned big-endian r and s, 32 bytes each. The signed policy digest covers the sorted compact JSON provider report without its trailing newline.

The vectors directory contains a recorded observation for offline regression. Its challenge is spent. The producer reports local checks only. A remote verifier cannot infer key residency from the signature or the provider report. It returns hardware_attested=false even for a valid signature. If independent device attestation is required, deny authorization until a separate trusted attestation binds the key and challenge. The desktop software key and this measurement key are separate identities.
