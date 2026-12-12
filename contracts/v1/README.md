# Integration contract v1

Frozen product protocols supplement the existing kernel ABI. Validate strict UTF-8, unique JSON keys, finite numbers and the matching closed schema before use. Unknown versions or fields fail closed. Pin the contract lock by trusted Git revision. Incompatible changes require a new version and peer fixtures.

## Planning and execution

A plan is immutable after approval. Hash exact UTF-8 bytes with SHA-256. All digests use lowercase hex. Edits increment revision and revoke previous grants, leases and queued commands. Reject duplicate nodes, cycles, missing dependencies, disconnected or unauthorized targets, stale revisions and exhausted budgets. Root, tool and app IDs are opaque local handles resolved by a broker. Arguments and assertions resolve to separately validated immutable blobs. No interpolated shell strings, model-selected endpoints, paths or secrets. Recheck the grant for each action. Critical effects require a fresh user decision bound to run, revision, action and predicted change. Persist an intent before a mutation and an observation after. Unknown outcomes require reconciliation with no blind retry.

## Receipts

Use one compact envelope object per LF-delimited line. Hex-decode body to the exact UTF-8 receipt JSON. The signature input is ASCII SwarmOS/receipt/v1, one zero byte, then those body bytes. No normalization. Decode all other binary fields from lowercase hex. Ed25519-SW uses a raw 32-byte public key and 64-byte Ed25519 signature. ES256-TPM-PCP uses a 65-byte uncompressed SEC1 P-256 point and 64-byte big-endian r || s over the SHA-256 digest. Require separately authenticated provider and hardware evidence for TPM claims. Never trust a key solely because it is in the envelope. Software signing cannot satisfy a hardware-only policy.

Start at sequence zero with previous set to 64 zeros. Each next previous is SHA-256 of the preceding decoded body. Fold every post_state_hash to date into the Merkle tree. A leaf is SHA-256(00 || decoded post_state_hash), a parent is SHA-256(01 || left || right). Prefixes are single bytes. Promote an unmatched node unchanged. Pin algorithm, key, run, nonce, count and final decoded body digest through a separate trusted path. No gaps, substitutions or reordering. The verifying policy decides which terminal state suffices. A hash is a commitment, not proof of state truth. policy_proof commits the policy decision evidence. Resolve rollback_pointer only within the same authorized local run. Use none when absent.

## Transport and rendering

The mesh schema defines authenticated headers. Sign exact header bytes with domain SwarmOS/mesh/v1 plus one NUL, distinct from receipt signatures. Pin both identities and audience. Bind encrypted transport, payload and grant digests, a single-use random 32-byte challenge and bounded expiry. Durably consume challenges before delivery. Duplicate IDs yield the original outcome without re-execution. No implied grant from a peer. Receipt challenge exchange over the private mailbox tests provenance only. Job leasing stays disabled until mutually authenticated transport, cancellation, replay rejection and revocation are tested.

Telemetry bounds are physical surface pixels [x,y,width,height] at the identified frame, including zero-size points. Drop stale frames, foreign seat IDs and invalid bounds. Render only measured events after authenticating the source. Interpolation cannot create an input event. Route selection requires explicit permissions, declared transport and verified model identity. Trajectory references are content digests of quarantined objects. The consent digest binds reviewed fields, recipient, purpose and expiry. A missing or withdrawn grant blocks export.

Run `python contracts/v1/check.py` with jsonschema installed. The schema checks do not substitute for semantic or cryptographic validation.
