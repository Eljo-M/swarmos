// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "storage/speculator.hpp"

#include <nlohmann/json.hpp>

#include <algorithm>
#include <array>
#include <chrono>
#include <future>
#include <memory>
#include <numeric>
#include <stdexcept>
#include <string>
#include <thread>
#include <utility>
#include <vector>

namespace swarmos::async_measurement {
using Clock = std::chrono::steady_clock;
using Json = nlohmann::json;
using Ms = std::chrono::milliseconds;
using Samples = std::vector<double>;
using namespace std::chrono_literals;

inline double ms(Clock::duration elapsed) {
    return std::chrono::duration<double, std::milli>(elapsed).count();
}

inline double midpoint(Samples x) {
    std::sort(x.begin(), x.end());
    return std::midpoint(x[(x.size() - 1) / 2], x[x.size() / 2]);
}

inline const Label owner("builder", Integrity::trusted, Confidentiality::public_);
inline const std::string root(64, 'c');
inline const std::string env(64, 'd');

inline ToolCall stage(unsigned step, unsigned module, std::uint32_t revision) {
    static constexpr std::array names{"compile.v1", "test.v1", "scan.v1"};
    return {names[step], "{\"module\":" + std::to_string(module) +
            ",\"revision\":" + std::to_string(revision) + "}", root, env, owner, true};
}

inline ToolOutput output(const ToolCall& call) {
    return {0, Labeled<std::string>(call.tool_id + call.args_json, owner)};
}

struct SerialRun {
    double elapsed;
    std::uint64_t scheduled;
    std::vector<ToolOutput> outputs;
};

// Run identical CPU-only, cache-backed requests. The gated arm calls the
// public demand entry point and checks eligibility before making a catalog.
inline SerialRun serial_arm(const std::vector<ToolCall>& trace, bool enabled,
                            const std::shared_ptr<PrefetchPool>& pool) {
    auto cache = std::make_shared<ToolCache>();
    AsyncSpeculator stream("builder", root, env, cache, pool);
    std::vector<ToolOutput> replies;
    replies.reserve(trace.size());
    const auto start = Clock::now();
    for (const auto& call : trace) {
        ToolCache::Compute compute = [&call] { return output(call); };
        auto reply = enabled ? stream.demand(call, compute) : cache->execute(call, compute);
        if (enabled && stream.enabled()) {
            const std::array candidates{AsyncSpeculator::Candidate{call, 1,
                [call](const std::atomic<bool>&) { return output(call); }}};
            (void)stream.prefetch(candidates, 1);
        }
        replies.push_back(std::move(reply.output));
    }
    const auto elapsed = ms(Clock::now() - start);
    stream.drain();
    return {elapsed, stream.stats().scheduled, std::move(replies)};
}

inline Json serial(std::uint32_t seed, const std::shared_ptr<PrefetchPool>& pool) {
    std::vector<ToolCall> trace;
    for (unsigned i = 0; i < 8192; ++i) {
        // Each revision is processed twice, alternating cold and hot batches.
        trace.push_back(stage(i % 3, i % 12, seed + i / 24));
    }
    constexpr unsigned trials = 40;
    Samples baseline, gated;
    std::uint64_t scheduled = 0;
    for (unsigned trial = 0; trial <= trials; ++trial) {
        const bool first = trial % 2;
        const auto a = serial_arm(trace, first, pool);
        const auto b = serial_arm(trace, !first, pool);
        if (a.outputs != b.outputs || a.outputs.size() != trace.size()) {
            throw std::runtime_error("Zero-I/O stream changed a tool result");
        }
        if (!trial) continue;
        baseline.push_back(first ? b.elapsed : a.elapsed);
        gated.push_back(first ? a.elapsed : b.elapsed);
        scheduled += a.scheduled + b.scheduled;
    }
    const double demand = midpoint(baseline);
    const double speculative = midpoint(gated);
    return {{"demands_per_trial", trace.size()}, {"paired_trials", trials},
            {"demand_only_ms", demand}, {"async_ms", speculative},
            {"demand_only_samples_ms", baseline}, {"async_samples_ms", gated},
            {"overhead_pct", 100.0 * (speculative / demand - 1.0)},
            {"scheduled", scheduled}, {"outputs_equal", true}};
}

struct Lane {
    Samples samples;
    std::vector<ToolOutput> replies;
    std::size_t hits{}, computed{}, scheduled{}, warmed{}, cancelled{}, useful{};
};

struct Run {
    std::vector<Lane> lanes;
    double elapsed{};
};

inline ToolOutput simulate(const ToolCall& call, Ms delay) {
    std::this_thread::sleep_for(delay);
    return output(call);
}

constexpr unsigned agents = 4;
constexpr unsigned batches = 11;
constexpr unsigned trials = 2;

// Each agent iterates compile, test, scan on independently keyed modules.
// The next revision is known at scheduling time, but the scheduler must infer
// the next tool from demand. Every fourth batch reuses the previous revision.
inline std::uint32_t revision(std::uint32_t seed, unsigned batch) {
    return seed + (batch % 4 == 3 ? batch - 1 : batch);
}

inline Run concurrent(std::uint32_t seed, Ms latency, bool speculative,
                      const std::shared_ptr<PrefetchPool>& pool) {
    auto cache = std::make_shared<ToolCache>();
    std::vector<std::unique_ptr<AsyncSpeculator>> streams;
    std::vector<std::future<void>> setup;
    for (unsigned id = 0; id < agents; ++id) {
        auto& stream = streams.emplace_back(
            std::make_unique<AsyncSpeculator>("builder", root, env, cache, pool));
        // The same six untimed dry runs in each arm. Their first three
        // service times are actual misses. No timed key is resident yet.
        setup.push_back(std::async(std::launch::async, [&, id, scheduler = stream.get()] {
            for (unsigned i = 0; i < 18; ++i) {
                const auto call = stage(i % 3, id, seed - 1);
                ToolCache::Compute tool = [&] { return simulate(call, latency); };
                if (speculative) (void)scheduler->demand(call, tool);
                else (void)cache->execute(call, tool);
            }
            scheduler->finish();
        }));
    }
    for (auto& state : setup) state.get();

    // Independent host work (analysis/review) is represented by an identical
    // delay between requests. Include that delay in elapsed time, never in
    // the foreground tool latency. The catalog always offers all three tools.
    const auto review = std::chrono::duration_cast<std::chrono::microseconds>(latency) * 5 / 4;
    std::vector<std::future<Lane>> actors;
    const auto start = Clock::now();
    for (unsigned id = 0; id < agents; ++id) {
        actors.push_back(std::async(std::launch::async, [&, id] {
            Lane lane;
            auto& stream = *streams[id];
            for (unsigned step = 0; step < batches * 3; ++step) {
                const auto call = stage(step % 3, id, revision(seed, step / 3));
                ToolCache::Compute tool = [&] { return simulate(call, latency); };
                const auto before = Clock::now();
                auto reply = speculative ? stream.demand(call, tool) : cache->execute(call, tool);
                lane.samples.push_back(ms(Clock::now() - before));
                lane.hits += reply.source == CacheSource::hit;
                lane.computed += reply.source == CacheSource::computed;
                lane.replies.push_back(std::move(reply.output));
                if (step + 1 == batches * 3) break;
                if (speculative && stream.enabled()) {
                    std::vector<AsyncSpeculator::Candidate> candidates;
                    for (unsigned op = 0; op < 3; ++op) {
                        auto next = stage(op, id, revision(seed, (step + 1) / 3));
                        candidates.push_back({next, 1, [next, latency](const std::atomic<bool>& stop) {
                            if (stop.load()) throw std::runtime_error("Cancelled prediction");
                            return simulate(next, latency);
                        }});
                    }
                    (void)stream.prefetch(candidates, 1);
                }
                std::this_thread::sleep_for(review);
            }
            stream.drain();
            const auto totals = stream.stats();
            lane.scheduled = totals.scheduled;
            lane.warmed = totals.warmed;
            lane.cancelled = totals.cancelled;
            lane.useful = totals.useful;
            return lane;
        }));
    }
    Run result;
    for (auto& state : actors) result.lanes.push_back(state.get());
    result.elapsed = ms(Clock::now() - start);
    return result;
}

struct Totals {
    Samples latency;
    Samples elapsed;
    std::size_t hits{}, computed{}, scheduled{}, warmed{}, cancelled{}, useful{};

    void add(const Run& run) {
        elapsed.push_back(run.elapsed);
        for (const auto& lane : run.lanes) {
            latency.insert(latency.end(), lane.samples.begin(), lane.samples.end());
            hits += lane.hits;
            computed += lane.computed;
            scheduled += lane.scheduled;
            warmed += lane.warmed;
            cancelled += lane.cancelled;
            useful += lane.useful;
        }
    }
    Json report() {
        if (latency.size() != trials * batches * agents * 3 || hits + computed != latency.size()) {
            throw std::runtime_error("Unexpected foreground request accounting");
        }
        std::sort(latency.begin(), latency.end());
        auto at = [&](unsigned percentile) { return latency[(latency.size() * percentile + 99) / 100 - 1]; };
        return {{"p50_ms", at(50)}, {"p95_ms", at(95)},
                {"elapsed_ms", std::accumulate(elapsed.begin(), elapsed.end(), 0.0)},
                {"elapsed_samples_ms", elapsed}, {"hits", hits}, {"computed", computed},
                {"scheduled", scheduled}, {"warmed", warmed}, {"cancelled", cancelled},
                {"useful", useful}, {"sorted_ms", latency}};
    }
};

inline Json pair(std::uint32_t seed, Ms latency, const std::shared_ptr<PrefetchPool>& pool) {
    Totals baseline, background;
    for (unsigned trial = 0; trial < trials; ++trial) {
        const bool first = trial % 2;
        const auto a = concurrent(seed, latency, first, pool);
        const auto b = concurrent(seed, latency, !first, pool);
        for (unsigned i = 0; i < agents; ++i) {
            if (a.lanes[i].replies != b.lanes[i].replies) {
                throw std::runtime_error("A prediction changed the result trace");
            }
        }
        baseline.add(first ? b : a);
        background.add(first ? a : b);
    }
    const auto demand = baseline.report();
    const auto async = background.report();
    const auto ratio = [&](const char* field) {
        return demand.at(field).get<double>() / async.at(field).get<double>();
    };
    return {{"latency_ms", latency.count()}, {"agents", agents}, {"paired_trials", trials},
            {"demands_per_mode", baseline.latency.size()}, {"review_ms", 1.25 * latency.count()},
            {"demand_only", demand}, {"async", async}, {"p50_speedup", ratio("p50_ms")},
            {"p95_speedup", ratio("p95_ms")}, {"elapsed_speedup", ratio("elapsed_ms")},
            {"outputs_equal", true}};
}

} // namespace swarmos::async_measurement

namespace swarmos {
inline nlohmann::json async_workload(std::uint32_t seed) {
    using namespace async_measurement;
    auto pool = std::make_shared<PrefetchPool>(agents);
    Json result{{"seed", seed}, {"threshold_us", 1000}, {"serial", serial(seed, pool)},
                {"workload", "Simulated tool and review delays, trained cyclic stages, four lanes"}};
    for (int ms : {5, 10, 20, 50}) result["latencies"].push_back(pair(seed, Ms(ms), pool));
    return result;
}
} // namespace swarmos
