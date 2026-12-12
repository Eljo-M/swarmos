// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <nlohmann/json_fwd.hpp>
#include <cstddef>
#include <map>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

struct Evidence {
    std::string id;
    std::string source_url;
    std::string fetch_timestamp;
    std::string source;
    std::string sha256;
    std::size_t byte_start;
    std::size_t byte_end;
    std::string quote;

    // Digest covers every original UTF-8 byte, including CRLF and NUL.
    [[nodiscard]] static std::string digest(std::string_view source);
    // Throws invalid_argument for malformed provenance or a mismatched quote.
    // No fetch or inference about the truth of the quoted text is performed.
    void verify() const;
};

struct Claim {
    std::string id;
    std::string text;
    std::vector<std::string> evidence;
    std::vector<std::string> dependencies;
    std::vector<std::string> contradicts;
};

struct ClaimEvaluation {
    std::vector<std::string> invalidated;
    std::vector<std::string> mus;
    bool operator==(const ClaimEvaluation&) const = default;
};

// All listed support is required. A tainted input therefore invalidates every
// dependent, even if it also cites a clean source. Contradictions are a separate
// symmetric relation and never propagate taint. One declaration suffices.
// Construction verifies the entire graph before any partial result can escape.
// Read-only evaluations keep their own traversal state and may run concurrently.
class ClaimDag final {
public:
    ClaimDag(std::vector<Evidence> evidence, std::vector<Claim> claims);
    [[nodiscard]] const Evidence& evidence(std::string_view id) const;
    [[nodiscard]] const Claim& claim(std::string_view id) const;

    // Invalidations follow multi-source breadth-first order. Ties are resolved
    // by the order of input seeds, then claim declaration order.
    [[nodiscard]] ClaimEvaluation evaluate(std::span<const std::string> invalidated = {}) const;
    // Explain a single invalidation with a shortest seed-to-target path.
    // An empty result means the target survives.
    [[nodiscard]] std::vector<std::string> explain(
        std::string_view id, std::span<const std::string> invalidated) const;
    // All transitive evidence for a claim, once each, in source declaration order.
    [[nodiscard]] std::vector<std::string> trace(std::string_view claim_id) const;
    // Claims in deterministic dependency-first order.
    [[nodiscard]] std::vector<std::string> topological_order() const;

private:
    using Index = std::size_t;
    struct Closure {
        std::vector<Index> queue;
        std::vector<Index> predecessor;
    };
    std::vector<Evidence> sources_;
    std::vector<Claim> claims_;
    std::map<std::string, Index, std::less<>> ids_;
    std::vector<std::vector<Index>> dependents_;
    std::vector<std::vector<Index>> support_;
    std::vector<std::vector<Index>> conflicts_;
    std::vector<Index> order_;

    [[nodiscard]] Index find(std::string_view id) const;
    [[nodiscard]] const std::string& name(Index index) const;
    [[nodiscard]] Closure propagate(std::span<const std::string> invalidated) const;
};

// Strict wire adapter for the claim_dag request and response schemas.
// Call parse_wire_object before this adapter to reject duplicate JSON keys.
[[nodiscard]] nlohmann::json evaluate_claims(const nlohmann::json& request);

} // namespace swarmos
