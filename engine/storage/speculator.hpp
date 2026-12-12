// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "storage/tool_cache.hpp"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <span>
#include <string>
#include <vector>

namespace swarmos {

// One ordered demand stream per instance. A host scheduler serializes access
// to the model. Other models and ordinary callers may share the same cache.
// Store only tool identifiers and outstanding content digests. Argument bytes
// come from an independently authorized host catalog at each prediction.
class Speculator final {
public:
    struct Config {
        std::size_t order = 4;
        std::size_t contexts = 1024;
        std::size_t successors = 16;
        double half_life = 64.0;     // Observations, independent of wall time.
        double min_support = 2.5;    // Decayed count in a suffix row.
        double min_confidence = 0.55;
        std::size_t max_attempts = 2;
    };

    struct Prediction {
        std::string tool_id;
        double confidence;           // Frequency discounted by recent waste.
        double support;              // Decayed observations of this successor.
        std::size_t order;
        bool operator==(const Prediction&) const = default;
    };

    struct Candidate {
        ToolCall call;
        std::uint64_t cost;           // Positive reservation in host work units.
        ToolCache::Compute execute;
    };

    struct Report {
        std::size_t attempted{};
        std::size_t warmed{};
        std::size_t resident{};
        std::size_t failed{};
        std::size_t skipped{};
        std::uint64_t spent{};
    };

    struct Stats {
        std::uint64_t observations{};
        std::uint64_t attempted{};
        std::uint64_t warmed{};
        std::uint64_t failed{};
        std::uint64_t useful{};
        std::uint64_t wasted{};
        std::uint64_t useful_cost{};
        std::uint64_t wasted_cost{};
        std::size_t contexts{};
        std::size_t pending{};
    };

    Speculator(std::string principal, std::string workspace, std::string environment);
    Speculator(std::string principal, std::string workspace, std::string environment, Config config);
    ~Speculator();
    Speculator(const Speculator&) = delete;
    Speculator& operator=(const Speculator&) = delete;

    // Observe actual demand only. True means the exact call hit the cache.
    // Ineligible calls break the history and cannot train a transition.
    void observe(const ToolCall& demand, bool cache_hit = false);
    [[nodiscard]] std::vector<Prediction> predict() const;

    // At most one synchronous planning pass per observation. Invoke on a
    // scheduling lane with spare capacity. The host supplies at most one
    // authorized invocation per tool, and remains responsible for enforcing
    // actual CPU or time limits inside each callback. A failed callback still
    // consumes the reservation. No prediction grants permission to run a tool.
    [[nodiscard]] Report prewarm(ToolCache& cache, std::span<const Candidate> catalog,
                                 std::uint64_t cost_budget);

    // Close the current sequence and account for unused predictions. Retain
    // the learned model so the next independent sequence can reuse patterns.
    void finish();
    [[nodiscard]] Stats stats() const;

private:
    class Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace swarmos
