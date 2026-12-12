// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#define _POSIX_C_SOURCE 200809L
#undef NDEBUG
#include <assert.h>

#include "swarmos_abi.h"
#include <math.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

_Static_assert(SWARMOS_ABI_VERSION == 1 && SWARMOS_EXTENSION_VERSION == 2, "Versions");
_Static_assert(sizeof(swarmos_aci_result) == 56, "Decision layout");
_Static_assert(offsetof(swarmos_aci_result, observations) == 24, "Counter offset");
_Static_assert(offsetof(swarmos_aci_result, accepted) == 48, "Boolean offset");

static const double calibration[] = {0.75, 0.25, 0.5};
static const double alpha = 0.25, gamma_step = 0.125;

static swarmos_aci *resume(uint64_t observations, uint64_t errors) {
    swarmos_aci *stream = NULL;
    double local[3];
    memcpy(local, calibration, sizeof local);
    assert(swarmos_aci_open(local, 3, alpha, gamma_step, observations, errors, &stream) == SWARMOS_OK);
    assert(stream);
    // No calibration owner is required to survive the open call.
    return stream;
}

static void invalid_streams(void) {
    swarmos_aci *s = NULL;
    swarmos_aci_close(NULL);
    assert(swarmos_aci_open(NULL, 3, alpha, gamma_step, 0, 0, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 0, alpha, gamma_step, 0, 0, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, SIZE_MAX, alpha, gamma_step, 0, 0, &s) == SWARMOS_LIMIT);
    assert(swarmos_aci_open(calibration, 3, alpha, gamma_step, 0, 0, NULL) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 3, 1, gamma_step, 0, 0, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 3, alpha, NAN, 0, 0, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 3, alpha, 0, 0, 0, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 3, alpha, gamma_step, 3, 4, &s) == SWARMOS_INVALID);
    assert(swarmos_aci_open(calibration, 3, alpha, gamma_step, 96, 0, &s) == SWARMOS_INVALID);
    assert(s == NULL);
    swarmos_aci_result r = {0};
    assert(swarmos_aci_evaluate(NULL, 0, 0, &r) == SWARMOS_INVALID);
    s = resume(0, 0);
    assert(swarmos_aci_evaluate(s, 1, 1, NULL) == SWARMOS_INVALID);
    assert(swarmos_aci_evaluate(s, 1, 2, &r) == SWARMOS_INVALID);
    assert(swarmos_aci_evaluate(s, INFINITY, 1, &r) == SWARMOS_INVALID);
    assert(swarmos_aci_evaluate(s, -0.5, 1, &r) == SWARMOS_INVALID);
    assert(swarmos_aci_evaluate(s, 1, 0, &r) == SWARMOS_OK);
    assert(r.accepted && r.has_threshold && r.threshold == 0.75 && r.rank == 3);
    assert(!r.observations && !r.errors && r.level_before == alpha && r.level_after == alpha);
    assert(swarmos_aci_evaluate(s, r.threshold, 0, &r) == SWARMOS_OK && !r.accepted);
    swarmos_aci_close(s);
    const uint64_t cap = UINT64_C(1) << 53;
    s = resume(cap, cap / 4);
    assert(swarmos_aci_evaluate(s, 1, 1, &r) == SWARMOS_LIMIT);
    assert(!r.observations && !r.errors && !r.accepted && !r.has_threshold);
    assert(swarmos_aci_evaluate(s, 1, 0, &r) == SWARMOS_OK && r.observations == cap);
    swarmos_aci_close(s);
}

enum { threads = 8, steps = 512, total = threads * steps };
struct entry {
    double score;
    swarmos_aci_result decision;
};
struct lane {
    swarmos_aci *shared;
    unsigned index;
    struct entry log[steps];
};

static void *submit(void *arg) {
    struct lane *worker = arg;
    uint64_t previous = 0;
    for (unsigned i = 0; i < steps; ++i) {
        struct entry *item = &worker->log[i];
        item->score = ((worker->index * 23 + i * 11) % 17) / 16.0;
        assert(swarmos_aci_evaluate(worker->shared, item->score, 1, &item->decision) == SWARMOS_OK);
        assert(item->decision.observations > previous);
        previous = item->decision.observations;
    }
    return NULL;
}

static void concurrent_feedback(void) {
    swarmos_aci *s = resume(0, 0);
    struct lane *workers = calloc(threads, sizeof *workers);
    assert(workers);
    pthread_t ids[threads];
    for (unsigned i = 0; i < threads; ++i) {
        workers[i].shared = s;
        workers[i].index = i;
        assert(pthread_create(&ids[i], NULL, submit, &workers[i]) == 0);
    }
    struct entry *history[total] = {0};
    for (unsigned i = 0; i < threads; ++i) {
        assert(pthread_join(ids[i], NULL) == 0);
        for (unsigned j = 0; j < steps; ++j) {
            struct entry *item = &workers[i].log[j];
            uint64_t n = item->decision.observations;
            assert(n && n <= total && history[n - 1] == NULL);
            history[n - 1] = item;
        }
    }
    swarmos_aci_close(s);
    // Reconstruct the serialization from the counters. Dyadic parameters
    // permit an independent integer oracle with no floating-point tolerance.
    int level = 8;
    uint64_t errors = 0;
    swarmos_aci *replay = NULL;
    for (unsigned i = 0; i < total; ++i) {
        assert(history[i]);
        const swarmos_aci_result d = history[i]->decision;
        const double score = history[i]->score;
        const unsigned rank = level <= 0 ? 4 : level >= 32 ? 0 : 4 - level / 8;
        const unsigned finite = rank > 0 && rank <= 3;
        const unsigned error = rank == 0 || (finite && score > rank / 4.0);
        assert(d.rank == rank && d.has_threshold == finite && d.accepted == error);
        assert(d.threshold == (finite ? rank / 4.0 : 0));
        assert(d.level_before == level / 32.0);
        if (i % 127 == 0) {
            swarmos_aci_close(replay);
            replay = resume(i, errors);
        }
        swarmos_aci_result preview, step;
        assert(swarmos_aci_evaluate(replay, score, 0, &preview) == SWARMOS_OK);
        assert(preview.observations == i && preview.errors == errors && preview.accepted == error);
        assert(preview.level_before == d.level_before && preview.level_after == d.level_before);
        assert(swarmos_aci_evaluate(replay, score, 1, &step) == SWARMOS_OK);
        assert(step.accepted == d.accepted && step.rank == d.rank && step.level_after == d.level_after);
        level += error ? -3 : 1;
        errors += error;
        assert(d.errors == errors && d.level_after == level / 32.0);
        assert(fabs((double)errors - (i + 1) * alpha) <= (1 - alpha + gamma_step) / gamma_step);
    }
    swarmos_aci_close(replay);
    free(workers);
}

static void receipts(void) {
    uint8_t seed[32], key[32], sig[64], other[64];
    const uint8_t root[32] = {11, 19};
    const uint8_t zero[64] = {0};
    for (unsigned i = 0; i < sizeof seed; ++i) seed[i] = (uint8_t)i;
    const uint64_t stamp = UINT64_C(0x123456781234);
    const uint32_t type = SWARMOS_COW_ROOT;
    assert(swarmos_public_key(NULL, key) == SWARMOS_INVALID && !memcmp(key, zero, sizeof key));
    assert(swarmos_public_key(seed, NULL) == SWARMOS_INVALID);
    assert(swarmos_public_key(seed, key) == SWARMOS_OK);
    assert(swarmos_receipt_sign(seed, type, stamp, root, 32, sig) == SWARMOS_OK);
    assert(swarmos_receipt_sign(seed, type, stamp, root, 32, other) == SWARMOS_OK);
    assert(!memcmp(sig, other, 64));
    assert(swarmos_receipt_verify(key, type, stamp, root, 32, sig) == SWARMOS_OK);
    assert(swarmos_receipt_verify(NULL, type, stamp, root, 32, sig) == SWARMOS_INVALID);
    assert(swarmos_receipt_verify(key, type, stamp, NULL, 32, sig) == SWARMOS_INVALID);
    assert(swarmos_receipt_verify(key, type, stamp, root, 32, NULL) == SWARMOS_INVALID);
    assert(swarmos_receipt_sign(seed, type, stamp, root, 31, other) == SWARMOS_INVALID);
    assert(!memcmp(other, zero, 64));
    assert(swarmos_receipt_sign(seed, type, stamp, root, 32, NULL) == SWARMOS_INVALID);
    assert(swarmos_receipt_sign(seed, SWARMOS_CLAIM_DAG, stamp, root, SIZE_MAX, other) == SWARMOS_INVALID);
    assert(swarmos_receipt_sign(seed, type, 0, root, 32, other) == SWARMOS_INVALID);
    assert(swarmos_receipt_sign(seed, 260, stamp, root, 32, other) == SWARMOS_INVALID);
    char dir[] = "/tmp/swarmos-c11-XXXXXX";
    assert(mkdtemp(dir));
    swarmos_kernel *kernel = NULL;
    assert(swarmos_open(1, (uint8_t *)dir, strlen(dir), &kernel) == SWARMOS_OK);
    swarmos_buffer out = {NULL, 0};
    uint32_t kind = UINT32_MAX;
    const uint8_t input[] = "{}";
    assert(swarmos_call_signed(kernel, SWARMOS_IFC, input, 2, seed, stamp, &out, &kind, sig)
           == SWARMOS_UNSUPPORTED);
    assert(!kind && !memcmp(sig, zero, 64) && !out.data && !out.size);
    assert(swarmos_call_signed(kernel, SWARMOS_EXEC, input, 2, NULL, stamp, &out, &kind, sig)
           == SWARMOS_INVALID);
    assert(swarmos_restore_verified(kernel, NULL, key, stamp, sig) == SWARMOS_INVALID);
    swarmos_close(kernel);
    assert(rmdir(dir) == 0);
}

int main(void) {
    assert(swarmos_abi_version() == 1 && swarmos_extension_version() == 2);
    invalid_streams();
    concurrent_feedback();
    receipts();
    return 0;
}
