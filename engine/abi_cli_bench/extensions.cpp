// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "swarmos_abi.h"
#include "merge_claim_dst/conformal_gate.hpp"
#include "sandbox/receipt_crypto.hpp"
#include <openssl/crypto.h>
#include <nlohmann/json.hpp>
#include <algorithm>
#include <array>
#include <cstring>
#include <limits>
#include <mutex>
#include <stdexcept>
#include <string>
#include <vector>

struct swarmos_aci {
    std::mutex mutex;
    swarmos::AdaptiveConformalGate gate;
    swarmos_aci(std::vector<double> scores, double alpha, double gamma, uint64_t n, uint64_t errors)
        : gate(std::move(scores), alpha, gamma, n, errors) {}
};

namespace {
namespace crypto = swarmos::receipt;
using Digest = std::array<uint8_t,32>;

struct Secret {
    crypto::Key bytes;
    explicit Secret(const uint8_t* seed) { std::copy_n(seed, bytes.size(), bytes.begin()); }
    Secret(const Secret&) = delete;
    Secret& operator=(const Secret&) = delete;
    ~Secret() { OPENSSL_cleanse(bytes.data(), bytes.size()); }
};

template<class F>
swarmos_status protect(F&& operation) noexcept {
    try {
        return operation();
    } catch (const std::invalid_argument&) {
        return SWARMOS_INVALID;
    } catch (const std::bad_alloc&) {
        return SWARMOS_LIMIT;
    } catch (const std::length_error&) {
        return SWARMOS_LIMIT;
    } catch (const std::overflow_error&) {
        return SWARMOS_LIMIT;
    } catch (...) {
        return SWARMOS_INTERNAL;
    }
}

constexpr std::string_view alphabet = "0123456789abcdef";

Digest decode(const std::string& hex) {
    Digest raw{};
    if (hex.size() != raw.size() * 2) throw std::runtime_error("Invalid digest length");
    for (size_t i = 0; i < raw.size(); ++i) {
        auto hi = alphabet.find(hex[2*i]);
        auto lo = alphabet.find(hex[2*i+1]);
        if (hi >= 16 || lo >= 16) throw std::runtime_error("Invalid digest encoding");
        raw[i] = static_cast<uint8_t>((hi << 4) | lo);
    }
    return raw;
}

struct Result {
    swarmos_buffer buffer{};
    ~Result() { swarmos_buffer_free(&buffer); }
    void transfer(swarmos_buffer& target) {
        target = buffer;
        buffer = {};
    }
};

bool shape(uint32_t kind, size_t size) {
    if (kind == SWARMOS_CLAIM_DAG) return size > 0 && size <= SWARMOS_MAX_REQUEST_BYTES;
    return size == 32 && (kind == SWARMOS_VERIFIED_EXEC || kind == SWARMOS_REFUTED_EXEC ||
                          kind == SWARMOS_COW_ROOT);
}
} // namespace

extern "C" uint32_t swarmos_extension_version() { return SWARMOS_EXTENSION_VERSION; }

extern "C" swarmos_status swarmos_public_key(const uint8_t* seed, uint8_t* out) {
    if (!out) return SWARMOS_INVALID;
    std::fill_n(out, SWARMOS_PUBLIC_KEY_BYTES, 0);
    if (!seed) return SWARMOS_INVALID;
    return protect([&] {
        const auto key = crypto::public_key(Secret(seed).bytes);
        std::copy(key.begin(), key.end(), out);
        return SWARMOS_OK;
    });
}

extern "C" swarmos_status swarmos_receipt_sign(const uint8_t* seed, uint32_t kind,
    uint64_t timestamp_ms, const uint8_t* data, size_t size, uint8_t* out) {
    if (!out) return SWARMOS_INVALID;
    std::fill_n(out, SWARMOS_SIGNATURE_BYTES, 0);
    if (!seed || !data || !timestamp_ms || !shape(kind, size)) return SWARMOS_INVALID;
    return protect([&] {
        const auto sig = crypto::sign(Secret(seed).bytes, kind, timestamp_ms, {data, size});
        std::copy(sig.begin(), sig.end(), out);
        return SWARMOS_OK;
    });
}

extern "C" swarmos_status swarmos_receipt_verify(const uint8_t* key, uint32_t kind,
    uint64_t timestamp_ms, const uint8_t* data, size_t size, const uint8_t* signature) {
    if (!key || !data || !signature || !timestamp_ms || !shape(kind, size)) return SWARMOS_INVALID;
    crypto::Key pk;
    crypto::Signature sig;
    std::copy_n(key, pk.size(), pk.begin());
    std::copy_n(signature, sig.size(), sig.begin());
    return crypto::verify(pk, kind, timestamp_ms, {data, size}, sig) ? SWARMOS_OK : SWARMOS_DENIED;
}

extern "C" swarmos_status swarmos_call_signed(swarmos_kernel* kernel, uint32_t op,
    const uint8_t* input, size_t size, const uint8_t* seed, uint64_t timestamp_ms,
    swarmos_buffer* out, uint32_t* kind, uint8_t* signature) {
    if (out) *out = {};
    if (kind) *kind = 0;
    if (signature) std::fill_n(signature, SWARMOS_SIGNATURE_BYTES, 0);
    if (!kernel || !seed || !timestamp_ms || !input || !size || !out || !kind || !signature)
        return SWARMOS_INVALID;
    if (size > SWARMOS_MAX_REQUEST_BYTES) return SWARMOS_LIMIT;
    if (op != SWARMOS_EXEC && op != SWARMOS_SNAPSHOT && op != SWARMOS_CLAIMS)
        return SWARMOS_UNSUPPORTED;
    return protect([&]() -> swarmos_status {
        // Validate and sign the same private copy of the entire evidence bundle.
        std::vector<uint8_t> claim;
        if (op == SWARMOS_CLAIMS) {
            claim.assign(input, input + size);
            input = claim.data();
        }
        Result result;
        auto& output = result.buffer;
        const auto status = swarmos_call(kernel, op, input, size, &output);
        if (status != SWARMOS_OK) return status;
        uint32_t category = SWARMOS_CLAIM_DAG;
        Digest digest{};
        std::span<const uint8_t> payload = claim;
        if (op != SWARMOS_CLAIMS) {
            const auto response = nlohmann::json::parse(output.data, output.data + output.size);
            if (op == SWARMOS_EXEC) {
                const int code = response.at("exit_code").get<int>();
                if (code != 0 && code != 42) return SWARMOS_DENIED;
                category = code == 0 ? SWARMOS_VERIFIED_EXEC : SWARMOS_REFUTED_EXEC;
                digest = decode(response.at("receipt").get_ref<const std::string&>());
            } else {
                category = SWARMOS_COW_ROOT;
                digest = decode(response.at("root").get_ref<const std::string&>());
            }
            payload = digest;
        }
        const auto signed_status = swarmos_receipt_sign(seed, category, timestamp_ms,
                                                        payload.data(), payload.size(), signature);
        if (signed_status != SWARMOS_OK) return signed_status;
        *kind = category;
        result.transfer(*out);
        return SWARMOS_OK;
    });
}

extern "C" swarmos_status swarmos_restore_verified(swarmos_kernel* kernel, const uint8_t* root,
    const uint8_t* key, uint64_t timestamp_ms, const uint8_t* signature) {
    if (!kernel || !root) return SWARMOS_INVALID;
    Digest snapshot;
    std::copy_n(root, snapshot.size(), snapshot.begin());
    auto status = swarmos_receipt_verify(key, SWARMOS_COW_ROOT, timestamp_ms,
                                         snapshot.data(), snapshot.size(), signature);
    if (status != SWARMOS_OK) return status;
    return protect([&] {
        std::string hex;
        hex.reserve(64);
        for (const auto b : snapshot) {
            hex.push_back(alphabet[b >> 4]);
            hex.push_back(alphabet[b & 15]);
        }
        const auto input = nlohmann::json{{"root", hex}}.dump();
        Result result;
        return swarmos_call(kernel, SWARMOS_RESTORE,
                            reinterpret_cast<const uint8_t*>(input.data()), input.size(), &result.buffer);
    });
}

extern "C" swarmos_status swarmos_aci_open(const double* calibration, size_t size, double alpha,
    double gamma, uint64_t observations, uint64_t errors, swarmos_aci** out) {
    if (!out) return SWARMOS_INVALID;
    *out = nullptr;
    if (!calibration || !size || errors > observations) return SWARMOS_INVALID;
    if (size > swarmos::ConformalGate::max_calibration) return SWARMOS_LIMIT;
    return protect([&] {
        *out = new swarmos_aci(std::vector<double>(calibration, calibration+size),
                               alpha, gamma, observations, errors);
        return SWARMOS_OK;
    });
}

extern "C" swarmos_status swarmos_aci_evaluate(swarmos_aci* stream, double score,
    uint32_t observe, swarmos_aci_result* out) {
    if (!out) return SWARMOS_INVALID;
    *out = {};
    if (!stream || observe > 1) return SWARMOS_INVALID;
    return protect([&] {
        std::lock_guard lock(stream->mutex);
        auto& gate = stream->gate;
        const double before = gate.level();
        const auto decision = observe ? gate.step(score) : gate.evaluate(score);
        *out = {before, gate.level(), decision.threshold.value_or(0), gate.observations(),
                gate.errors(), decision.rank, static_cast<uint32_t>(decision.accepted),
                static_cast<uint32_t>(decision.threshold.has_value())};
        return SWARMOS_OK;
    });
}

extern "C" void swarmos_aci_close(swarmos_aci* stream) { delete stream; }
