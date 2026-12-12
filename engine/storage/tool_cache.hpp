// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "memory/ifc_lattice.hpp"

#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>

namespace swarmos {

// The trusted dispatcher supplies the versioned tool ID, input and control
// label, immutable workspace root, environment digest and purity declaration.
// Recheck grants on every invocation, including speculative lookups. Only
// mark a tool pure when these inputs describe all its observable dependencies.
struct ToolCall {
    std::string tool_id;
    std::string args_json;
    std::string workspace_merkle_root;
    std::string env_hash;
    Label label;
    bool pure = false;
};

struct ToolOutput {
    int exit_code;
    Labeled<std::string> payload;
    bool operator==(const ToolOutput&) const = default;
};

enum class CacheSource { hit, computed, joined, bypass };

struct CacheReply {
    ToolOutput output;
    CacheSource source;
};

class ToolCache final {
public:
    using Compute = std::function<ToolOutput()>;
    struct Stats {
        std::uint64_t hits{};
        std::uint64_t misses{};
        std::uint64_t joins{};
        std::uint64_t bypasses{};
        std::uint64_t evictions{};
        std::uint64_t errors{};
        std::uint64_t rejected{};
        std::size_t entries{};
        std::size_t bytes{};
        std::size_t flights{};
    };

    // Bytes bound retained payloads and key material. Counts bound metadata.
    // Outstanding caller-owned results and running computations are external.
    explicit ToolCache(std::size_t max_entries = 1024,
                       std::size_t max_bytes = 64 * 1024 * 1024,
                       std::size_t max_flights = 64);
    ~ToolCache();
    ToolCache(const ToolCache&) = delete;
    ToolCache& operator=(const ToolCache&) = delete;

    // Content digest excludes the security namespace. Never use this digest
    // alone as authorization. Each lookup independently binds the input label.
    [[nodiscard]] static std::string digest(const ToolCall& call);
    // Probe touches LRU order, without changing execute counters.
    [[nodiscard]] std::optional<ToolOutput> lookup(const ToolCall& call);
    // Concurrent identical misses share one computation. No user callback
    // executes under the cache lock. Nested dispatch cannot wait on a flight.
    // The caller must keep the call and cache alive through completion.
    [[nodiscard]] CacheReply execute(const ToolCall& call, const Compute& compute);
    [[nodiscard]] Stats stats() const;
    // Clear revokes admission of all previously started computations.
    // Preexisting callers still receive the outcome of their own flight.
    void clear();

private:
    class Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace swarmos
