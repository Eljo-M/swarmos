// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "sandbox/receipt_crypto.hpp"

#include <algorithm>
#include <memory>
#include <openssl/evp.h>
#include <stdexcept>
#include <string_view>
#include <vector>

namespace swarmos::receipt {
namespace {

using Pkey = std::unique_ptr<EVP_PKEY, decltype(&EVP_PKEY_free)>;
using Context = std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)>;
using Bytes = std::span<const std::uint8_t>;

Pkey import_seed(const Key& seed) {
    Pkey key(EVP_PKEY_new_raw_private_key(EVP_PKEY_ED25519, nullptr, seed.data(), seed.size()),
             EVP_PKEY_free);
    if (!key) throw std::runtime_error("Ed25519 seed import failed");
    return key;
}

bool valid_fields(std::uint32_t kind, std::uint64_t timestamp_ms, Bytes payload) noexcept {
    if (!timestamp_ms || !payload.data() || payload.empty()) return false;
    if (kind == 3) return payload.size() <= 16U * 1024 * 1024;
    return (kind == 1 || kind == 2 || kind == 4) && payload.size() == 32;
}

// Pure Ed25519 accepts a single contiguous message. Allocate only after
// checking the length bound, and encode independently of native endianness.
std::vector<std::uint8_t> transcript(std::uint32_t kind, std::uint64_t timestamp_ms, Bytes payload) {
    constexpr std::string_view domain = "SwarmOS/receipt/v2";
    std::vector<std::uint8_t> message(domain.size() + 17 + payload.size());
    auto out = std::copy(domain.begin(), domain.end(), message.begin());
    *out++ = static_cast<std::uint8_t>(kind);
    for (const auto value : {timestamp_ms, static_cast<std::uint64_t>(payload.size())}) {
        for (int shift = 56; shift >= 0; shift -= 8)
            *out++ = static_cast<std::uint8_t>(value >> shift);
    }
    std::copy(payload.begin(), payload.end(), out);
    return message;
}

// Some providers decode low-order keys successfully. Exclude these points
// for both the trust anchor and R before the provider's equation check.
// After removing the x sign bit the canonical Edwards y must be < 2^255-19.
bool allowed_point(Key y) noexcept {
    y.back() &= 0x7f;
    static constexpr Key minus_one = [] {
        Key bytes{};
        bytes.fill(0xff);
        bytes.front() = 0xec;
        bytes.back() = 0x7f;
        return bytes;
    }();
    if (!std::lexicographical_compare(y.rbegin(), y.rend(), minus_one.rbegin(), minus_one.rend()))
        return false;
    if (y == Key{} || y == Key{1}) return false;
    // The remaining order-eight y coordinates are the two field roots
    // of d*y^4 + 2*y^2 - 1 = 0, obtained by doubling to y = 0.
    static constexpr Key positive{
        0x26,0xe8,0x95,0x8f,0xc2,0xb2,0x27,0xb0,0x45,0xc3,0xf4,0x89,0xf2,0xef,0x98,0xf0,
        0xd5,0xdf,0xac,0x05,0xd3,0xc6,0x33,0x39,0xb1,0x38,0x02,0x88,0x6d,0x53,0xfc,0x05};
    static constexpr Key negative{
        0xc7,0x17,0x6a,0x70,0x3d,0x4d,0xd8,0x4f,0xba,0x3c,0x0b,0x76,0x0d,0x10,0x67,0x0f,
        0x2a,0x20,0x53,0xfa,0x2c,0x39,0xcc,0xc6,0x4e,0xc7,0xfd,0x77,0x92,0xac,0x03,0x7a};
    return y != positive && y != negative;
}

} // namespace

Key public_key(const Key& seed) {
    const auto key = import_seed(seed);
    Key result{};
    std::size_t size = result.size();
    if (EVP_PKEY_get_raw_public_key(key.get(), result.data(), &size) != 1 || size != result.size())
        throw std::runtime_error("Ed25519 public key derivation failed");
    return result;
}

Signature sign(const Key& seed, std::uint32_t kind, std::uint64_t timestamp_ms, Bytes payload) {
    if (!valid_fields(kind, timestamp_ms, payload))
        throw std::invalid_argument("Invalid receipt fields");
    const auto message = transcript(kind, timestamp_ms, payload);
    const auto key = import_seed(seed);
    Context context(EVP_MD_CTX_new(), EVP_MD_CTX_free);
    Signature signature{};
    std::size_t size = signature.size();
    if (!context || EVP_DigestSignInit(context.get(), nullptr, nullptr, nullptr, key.get()) != 1 ||
        EVP_DigestSign(context.get(), signature.data(), &size, message.data(), message.size()) != 1 ||
        size != signature.size())
        throw std::runtime_error("Ed25519 signature failed");
    return signature;
}

bool verify(const Key& trusted_key, std::uint32_t kind, std::uint64_t timestamp_ms,
            Bytes payload, const Signature& signature) noexcept {
    if (!valid_fields(kind, timestamp_ms, payload)) return false;
    Key r{};
    std::copy_n(signature.begin(), r.size(), r.begin());
    if (!allowed_point(trusted_key) || !allowed_point(r)) return false;
    try {
        Pkey key(EVP_PKEY_new_raw_public_key(EVP_PKEY_ED25519, nullptr, trusted_key.data(),
                                             trusted_key.size()), EVP_PKEY_free);
        Context context(EVP_MD_CTX_new(), EVP_MD_CTX_free);
        if (!key || !context ||
            EVP_DigestVerifyInit(context.get(), nullptr, nullptr, nullptr, key.get()) != 1)
            return false;
        const auto message = transcript(kind, timestamp_ms, payload);
        return EVP_DigestVerify(context.get(), signature.data(), signature.size(),
                                message.data(), message.size()) == 1;
    } catch (...) {
        return false;
    }
}

} // namespace swarmos::receipt
