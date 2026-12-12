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

#ifdef __cplusplus
}
#endif
#endif
