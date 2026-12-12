// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "storage/tool_cache.hpp"

#include <atomic>
#include <chrono>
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
    friend class AsyncSpeculator;
    class Impl;
    std::unique_ptr<Impl> impl_;
};

// Share a pool between ordered streams. Every worker has its own bounded MPSC
// ring. Submission never waits for a queue slot, a worker, or a cache flight.
// Only the queues are lock-free. Cache accesses and the tools may block.
class PrefetchPool final {
public:
    explicit PrefetchPool(std::size_t workers = 2);
    ~PrefetchPool();
    PrefetchPool(const PrefetchPool&) = delete;
    PrefetchPool& operator=(const PrefetchPool&) = delete;

private:
    friend class AsyncSpeculator;
    class Impl;
    std::unique_ptr<Impl> impl_;
};

// Each instance is confined to one scheduling lane, like Speculator. Only
// authorized, pure computations on immutable inputs may be submitted. A
// callback must own its captures, recheck revocable authority before work,
// respect a host deadline and poll the cancellation flag during long work.
// It must not capture the pool, access this stream or keep the flag.
class AsyncSpeculator final {
public:
    using Compute = std::function<ToolOutput(const std::atomic<bool>& cancelled)>;
    struct Candidate {
        ToolCall call;
        std::uint64_t cost;
        Compute execute;
    };
    struct Submission {
        std::size_t scheduled{};
        std::size_t skipped{};
        std::size_t saturated{};
        std::uint64_t reserved{};
    };
    struct Stats {
        std::uint64_t scheduled{};
        std::uint64_t cancelled{};
        std::uint64_t warmed{};
        std::uint64_t failed{};
        std::uint64_t resident{};
        std::uint64_t saturated{};
        std::uint64_t useful{};
        std::uint64_t sampled{};
        double ewma_us{};
        bool enabled{};
    };
    static constexpr auto threshold = std::chrono::milliseconds(1);
    AsyncSpeculator(std::string principal, std::string workspace, std::string environment,
                    std::shared_ptr<ToolCache> cache, std::shared_ptr<PrefetchPool> workers,
                    Speculator::Config config = {});
    ~AsyncSpeculator();
    AsyncSpeculator(const AsyncSpeculator&) = delete;
    AsyncSpeculator& operator=(const AsyncSpeculator&) = delete;

    // Mismatched predictions receive a cancellation request before demand
    // execution. A correct but late prediction never stalls demand. Both may
    // compute independently and race for one cache insertion.
    [[nodiscard]] CacheReply demand(const ToolCall& call, const ToolCache::Compute& compute);
    // Skip catalog construction entirely when the latency gate is closed.
    [[nodiscard]] bool enabled() const noexcept;
    // Supply observed, uncached service times for externally metered tools.
    // demand also meters successful executions and consumed warm hits.
    void observe_latency(std::chrono::nanoseconds elapsed);
    [[nodiscard]] Submission prefetch(std::span<const Candidate> catalog, std::uint64_t budget);
    [[nodiscard]] Stats stats() const noexcept;
    // finish cancels without waiting. drain also waits for callbacks to exit,
    // including work already committed to cache insertion. Drain all sharing
    // streams before clearing a cache or retiring an authorization epoch.
    void finish();
    void drain();

private:
    class Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace swarmos
