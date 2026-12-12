// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#define _POSIX_C_SOURCE 200809L
#undef NDEBUG
#include <assert.h>

#include "swarmos_abi.h"
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

_Static_assert(sizeof(swarmos_status) == 4, "Status width");
_Static_assert(offsetof(swarmos_buffer, data) == 0, "Buffer begins with data pointer");
_Static_assert(offsetof(swarmos_buffer, size) == sizeof(void*), "Length follows pointer");

static swarmos_status call(swarmos_kernel* kernel, uint32_t operation, const char* input,
                           swarmos_buffer* out) {
    return swarmos_call(kernel, operation, (const uint8_t*)input, strlen(input), out);
}

static void check_empty(const swarmos_buffer* out) {
    assert(out->data == NULL);
    assert(out->size == 0);
}

int main(void) {
    assert(swarmos_abi_version() == SWARMOS_ABI_VERSION);
    swarmos_buffer_free(NULL);
    swarmos_close(NULL);
    swarmos_kernel* handle = NULL;
    swarmos_buffer out = {NULL, 0};
    assert(swarmos_open(1, NULL, 0, &handle) == SWARMOS_INVALID);
    assert(!handle);
    char scratch[] = "/tmp/swarmos-abi-XXXXXX";
    assert(mkdtemp(scratch) != NULL);
    const size_t n = strlen(scratch);
    uint8_t* bytes = malloc(n);
    assert(bytes);
    // Supply exactly the declared byte count. There is no trailing NUL.
    memcpy(bytes, scratch, n);
    assert(swarmos_open(0, bytes, n, &handle) == SWARMOS_ABI_MISMATCH);
    assert(!handle);
    assert(swarmos_open(1, bytes, n, NULL) == SWARMOS_INVALID);
    assert(swarmos_open(1, bytes, n, &handle) == SWARMOS_OK);
    assert(handle);
    free(bytes);
    assert(call(NULL, SWARMOS_SNAPSHOT, "{}", &out) == SWARMOS_INVALID);
    check_empty(&out);
    assert(call(handle, UINT32_MAX, "{}", &out) == SWARMOS_UNSUPPORTED);
    check_empty(&out);
    assert(swarmos_call(handle, SWARMOS_IFC, NULL, 1, &out) == SWARMOS_INVALID);
    check_empty(&out);
    assert(call(handle, SWARMOS_IFC, "{}", NULL) == SWARMOS_INVALID);
    const char valid[] = "{\"alpha\":0.25,\"calibration\":[0.1,0.2,0.3],\"score\":0.5}";
    uint8_t* raw = malloc(sizeof(valid)-1);
    assert(raw);
    memcpy(raw, valid, sizeof(valid)-1);
    assert(swarmos_call(handle, SWARMOS_CONFORMAL, raw, sizeof(valid)-1, &out) == SWARMOS_OK);
    free(raw);
    assert(out.size > 2 && out.data && out.data[0] == '{' && out.data[out.size-1] == '}');
    uint8_t* copy = malloc(out.size);
    assert(copy);
    memcpy(copy, out.data, out.size);
    const size_t size = out.size;
    swarmos_buffer another = {NULL, 0};
    assert(call(handle, SWARMOS_CONFORMAL, valid, &another) == SWARMOS_OK);
    assert(another.data != out.data && another.size == size);
    assert(memcmp(another.data, copy, size) == 0);
    swarmos_buffer_free(&another);
    check_empty(&another);
    swarmos_close(handle);
    assert(out.size == size && memcmp(out.data, copy, size) == 0);
    free(copy);
    swarmos_buffer_free(&out);
    check_empty(&out);
    swarmos_buffer_free(&out);
    check_empty(&out);
    assert(rmdir(scratch) == 0);
    return 0;
}
