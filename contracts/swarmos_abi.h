/* SPDX-License-Identifier: MIT
 * Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
 *
 * Synchronous C11/C++20 interface. All lengths count bytes, excluding any
 * trailing NUL. Inputs are borrowed for the duration of a call only.
 * No callbacks, exceptions, borrowed outputs or retained caller pointers.
 */
#ifndef SWARMOS_ABI_H
#define SWARMOS_ABI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SWARMOS_ABI_VERSION 1u
#define SWARMOS_MAX_REQUEST_BYTES 16777216u

typedef struct swarmos_kernel swarmos_kernel;
typedef struct swarmos_buffer {
    uint8_t *data;
    size_t size;
} swarmos_buffer;

/* Fixed-width parameters and return values even under -fshort-enums. */
typedef int32_t swarmos_status;
enum {
    SWARMOS_OK = 0,
    SWARMOS_INVALID = 1,
    SWARMOS_ABI_MISMATCH = 2,
    SWARMOS_UNSUPPORTED = 3,
    SWARMOS_IO = 4,
    SWARMOS_LIMIT = 5,
    SWARMOS_INTERNAL = 6,
    SWARMOS_DENIED = 7,
    SWARMOS_NOT_FOUND = 8
};

enum {
    SWARMOS_IFC = 1,       /* ifc_policy.schema.json */
    SWARMOS_CLAIMS = 2,    /* claim_dag.schema.json */
    SWARMOS_MERGE = 3,     /* ast_merge.schema.json */
    SWARMOS_CONFORMAL = 4, /* conformal_gate.schema.json */
    SWARMOS_SNAPSHOT = 5,  /* {} -> {"root": lower-case SHA-256 hex} */
    SWARMOS_RESTORE = 6,   /* {"root": lower-case SHA-256 hex} -> {} */
    SWARMOS_EXEC = 7       /* See execution contract below. */
};

uint32_t swarmos_abi_version(void);

/* workspace is a nonempty UTF-8 directory path with no embedded NUL.
 * Caller provides an empty output slot. Failure leaves *out NULL.
 * Use one live handle per workspace. */
swarmos_status swarmos_open(uint32_t abi_version, const uint8_t *workspace,
                            size_t workspace_size, swarmos_kernel **out);

/* Concurrent calls on a live handle are safe. Each caller owns a distinct,
 * zero-initialized output slot. Input is one UTF-8 JSON object, at most
 * SWARMOS_MAX_REQUEST_BYTES. For operations 1..4 see $defs/request and
 * $defs/response in the indicated schemas. Reject duplicate object keys.
 * SWARMOS_OK gives an owned UTF-8 JSON response, not NUL-terminated.
 * Policy rejection, merge conflicts and abstention are successful decisions.
 * Any other status leaves the output empty. Never retry side effects blindly.
 *
 * EXEC request: {"argv":[absolute_executable, ...arguments],"timeout_ms":n}
 * argv contains 1..128 UTF-8 strings without NUL. n is an integer in 1..60000.
 * EXEC response: {"exit_code":integer,"receipt":lower-case SHA-256 hex}
 * A timeout or unavailable confinement must return a non-success status.
 * Invocation is direct, with no implicit shell or inherited network access.
 */
swarmos_status swarmos_call(swarmos_kernel *kernel, uint32_t operation,
                            const uint8_t *request, size_t request_size,
                            swarmos_buffer *out);

/* Free exactly once via the original slot. Clears both fields. Accepts NULL
 * and empty slots. Allocations remain valid across calls and handle closure. */
void swarmos_buffer_free(swarmos_buffer *buffer);

/* Caller must finish all outstanding calls before closing. NULL is safe. */
void swarmos_close(swarmos_kernel *kernel);

/* Additive v2 extension. Existing v1 callers still open and call version 1.
 * No key material is stored on a handle. All pointers are borrowed for the
 * duration of a call. Keep inputs stable, outputs disjoint and seeds private.
 * Verify with a separately provisioned public key. Enforce freshness and
 * replay policy at the application boundary after verification. */
#define SWARMOS_EXTENSION_VERSION 2u
#define SWARMOS_SEED_BYTES 32u
#define SWARMOS_PUBLIC_KEY_BYTES 32u
#define SWARMOS_SIGNATURE_BYTES 64u
enum {
    SWARMOS_VERIFIED_EXEC = 1,
    SWARMOS_REFUTED_EXEC = 2,
    SWARMOS_CLAIM_DAG = 3,
    SWARMOS_COW_ROOT = 4
};

uint32_t swarmos_extension_version(void);
swarmos_status swarmos_public_key(const uint8_t seed[32], uint8_t public_key[32]);

/* Pure Ed25519 on ASCII SwarmOS/receipt/v2 without NUL, uint8 kind,
 * uint64 big-endian positive Unix milliseconds, uint64 big-endian length,
 * then exactly length bytes. Execution and snapshot payloads are 32 raw
 * digest bytes. Claims use the complete original UTF-8 request including
 * all evidence and byte spans, up to SWARMOS_MAX_REQUEST_BYTES.
 * Low-level signing authenticates bytes without executing or validating
 * their semantics. For kernel-produced results use swarmos_call_signed.
 * A signature mismatch returns SWARMOS_DENIED. */
swarmos_status swarmos_receipt_sign(const uint8_t seed[32], uint32_t kind,
    uint64_t timestamp_ms, const uint8_t *payload, size_t size, uint8_t signature[64]);
swarmos_status swarmos_receipt_verify(const uint8_t public_key[32], uint32_t kind,
    uint64_t timestamp_ms, const uint8_t *payload, size_t size, const uint8_t signature[64]);

/* Returns the v1 JSON result plus a detached signature. EXEC signs only
 * exit 0 (verified) or 42 (refuted). Other exits return SWARMOS_DENIED.
 * CLAIMS signs the validated input bundle. SNAPSHOT signs the resulting
 * checkpoint root. All other operations return SWARMOS_UNSUPPORTED.
 * On failure the result, kind and signature are cleared. */
swarmos_status swarmos_call_signed(swarmos_kernel *kernel, uint32_t operation,
    const uint8_t *request, size_t request_size, const uint8_t seed[32],
    uint64_t timestamp_ms, swarmos_buffer *out, uint32_t *kind, uint8_t signature[64]);
swarmos_status swarmos_restore_verified(swarmos_kernel *kernel, const uint8_t root[32],
    const uint8_t public_key[32], uint64_t timestamp_ms, const uint8_t signature[64]);

/* One serialized online stream per handle. Higher score means stronger
 * support. Fit on unsupported cases. Use observe=0 for a read-only decision
 * or observe=1 for a newly labeled unsupported score. In the latter case
 * accepted is the pre-update error. Update level by gamma*(alpha-error).
 * The decision uses level_before. Counters and level_after include this
 * observation. No threshold exists for always-accept or always-abstain.
 * Resume from trusted counts with the identical calibration, alpha, gamma.
 * Use observations=errors=0 to start. Drain calls before freeing. */
typedef struct swarmos_aci swarmos_aci;
typedef struct swarmos_aci_result {
    double level_before;
    double level_after;
    double threshold;
    uint64_t observations;
    uint64_t errors;
    uint64_t rank;
    uint32_t accepted;
    uint32_t has_threshold;
} swarmos_aci_result;
swarmos_status swarmos_aci_open(const double *calibration, size_t size,
    double alpha, double gamma, uint64_t observations, uint64_t errors, swarmos_aci **out);
swarmos_status swarmos_aci_evaluate(swarmos_aci *stream, double score,
    uint32_t observe, swarmos_aci_result *out);
void swarmos_aci_close(swarmos_aci *stream);

#ifdef __cplusplus
}
#endif
#endif
