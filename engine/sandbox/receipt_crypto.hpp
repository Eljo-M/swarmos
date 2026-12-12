// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <array>
#include <cstdint>
#include <span>

namespace swarmos::receipt {

using Key = std::array<std::uint8_t, 32>;
using Signature = std::array<std::uint8_t, 64>;

// The caller supplies an RFC 8032 seed and controls its lifetime. Use a
// dedicated signing key and distribute the trusted public key separately.
[[nodiscard]] Key public_key(const Key& seed);

// Ed25519 over "SwarmOS/receipt/v2" (no terminator), kind (u8), timestamp
// (Unix milliseconds, u64 BE), size in bytes (u64 BE), and payload verbatim.
// Kinds 1 and 2 bind the 32-byte verified and refuted execution digests.
// Kind 3 binds the complete claim request as submitted, without re-encoding.
// Kind 4 binds the 32-byte workspace root. Decode hex before signing digests.
// The caller must establish the claim, outcome or checkpoint before signing.
// Invalid fields throw std::invalid_argument. Provider errors throw std::runtime_error.
[[nodiscard]] Signature sign(const Key& seed, std::uint32_t kind, std::uint64_t timestamp_ms,
                             std::span<const std::uint8_t> payload);

// Authenticate the exact bytes. Enforce freshness and replay policy separately.
[[nodiscard]] bool verify(const Key& trusted_key, std::uint32_t kind, std::uint64_t timestamp_ms,
                          std::span<const std::uint8_t> payload, const Signature& signature) noexcept;

} // namespace swarmos::receipt
