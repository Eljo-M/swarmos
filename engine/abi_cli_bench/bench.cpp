// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include "core/scheduler.hpp"
#include "memory/egress_guard.hpp"
#include "merge_claim_dst/claim_dag.hpp"
#include "merge_claim_dst/conformal_gate.hpp"
#include "merge_claim_dst/mus_solver.hpp"
#include "sandbox/policy_vm.hpp"
#include "storage/hybrid_index.hpp"
#include "storage/speculator.hpp"
#include "aci_workload.hpp"
#include "async_workload.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <array>
#include <atomic>
#include <charconv>
#include <chrono>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <iostream>
#include <latch>
#include <limits>
#include <numeric>
#include <random>
#include <stdexcept>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

namespace {
using namespace swarmos;
using Json = nlohmann::json;
using Clock = std::chrono::steady_clock;
using Tick = std::uint64_t;
using Samples = std::vector<double>;
static_assert(Clock::is_steady);

struct Settings {
    std::uint32_t seed = 42;
    unsigned repetitions = 5;
};

Settings arguments(int argc, char** argv) {
    Settings settings;
    bool seed_seen = false;
    bool repeats_seen = false;
    for (int i = 1; i < argc; i += 2) {
        const std::string_view flag = argv[i];
        if (i + 1 >= argc) throw std::invalid_argument("Missing option value");
        const std::string_view text = argv[i + 1];
        std::uint32_t value = 0;
        auto [end, error] = std::from_chars(text.data(), text.data() + text.size(), value);
        if (error != std::errc() || end != text.data() + text.size()) {
            throw std::invalid_argument("Expected unsigned decimal integer");
        }
        if (flag == "--seed" && !seed_seen) {
            settings.seed = value;
            seed_seen = true;
        } else if (flag == "--repetitions" && !repeats_seen && value && value <= 25) {
            settings.repetitions = value;
            repeats_seen = true;
        } else {
            throw std::invalid_argument("Unknown, duplicate or out-of-range option");
        }
    }
    return settings;
}

double nanoseconds(Clock::duration elapsed) {
    return std::chrono::duration<double, std::nano>(elapsed).count();
}

template<class Task>
double measured(Task&& task) {
    std::atomic_signal_fence(std::memory_order_seq_cst);
    const auto begin = Clock::now();
    task();
    std::atomic_signal_fence(std::memory_order_seq_cst);
    const auto elapsed = nanoseconds(Clock::now() - begin);
    if (!(elapsed > 0.0)) throw std::runtime_error("Insufficient timer resolution");
    return elapsed;
}

template<class Task>
Samples repeat(Settings settings, Task&& task) {
    Samples result;
    result.reserve(settings.repetitions);
    // Reconstruct the same input for the discarded warmup and each timed pass.
    for (unsigned i = 0; i <= settings.repetitions; ++i) {
        const auto value = task();
        if (i != 0) result.push_back(value);
    }
    return result;
}

double median(Samples values) {
    assert(!values.empty());
    std::sort(values.begin(), values.end());
    const auto n = values.size();
    return std::midpoint(values[(n - 1) / 2], values[n / 2]);
}

Json series(const Samples& data) {
    assert(!data.empty());
    const auto [lo, hi] = std::minmax_element(data.begin(), data.end());
    const auto mid = median(data);
    Samples distances;
    for (double value : data) distances.push_back(std::abs(value - mid));
    return {{"min", *lo}, {"max", *hi}, {"median", mid},
            {"median_absolute_deviation", median(distances)}, {"samples", data}};
}

double quantile(const Samples& sorted, std::size_t percent) {
    assert(!sorted.empty() && percent && percent <= 100);
    return sorted.at((percent * sorted.size() + 99) / 100 - 1);
}

double unit(std::mt19937& random) {
    return static_cast<double>(random()) / 4294967296.0;
}

// Percentile grid of the measured empirical distribution. The first entry
// is the minimum, entries 1..100 use the same nearest ranks as IPC p99.
Json distribution(const Samples& sorted) {
    Json points = Json::array({sorted.front()});
    for (unsigned p = 1; p <= 100; ++p) points.push_back(quantile(sorted, p));
    return {{"count", sorted.size()}, {"percentile_ns", std::move(points)}};
}

struct Envelope {
    std::uint32_t producer;
    std::uint32_t sequence;
    Clock::time_point offered;
};

template<class Queue, unsigned Producers>
Json ipc_benchmark(Settings options) {
    constexpr unsigned messages = 32768;
    static_assert(messages % Producers == 0);
    constexpr unsigned quota = messages / Producers;
    Samples pooled;
    pooled.reserve(messages * options.repetitions);
    Samples throughputs, p50, p99;
    Tick retries = 0;
    for (unsigned trial = 0; trial <= options.repetitions; ++trial) {
        Queue queue;
        std::latch ready(Producers);
        std::latch release(1);
        std::array<Tick, Producers> backpressure{};
        std::array<unsigned, Producers> received{};
        std::vector<std::jthread> workers;
        Samples latencies(messages);
        for (unsigned producer = 0; producer < Producers; ++producer) {
            workers.emplace_back([&, producer] {
                Tick stalls = 0;
                ready.count_down();
                release.wait();
                for (unsigned seq = 0; seq < quota; ++seq) {
                    const Envelope message{producer, seq, Clock::now()};
                    while (!queue.try_push(message)) {
                        ++stalls;
                        if (stalls % 16 == 0) std::this_thread::yield();
                    }
                }
                backpressure[producer] = stalls;
            });
        }
        ready.wait();
        const double elapsed = measured([&] {
            release.count_down();
            for (unsigned i = 0; i < messages; ++i) {
                Envelope msg{};
                while (!queue.try_pop(msg)) std::this_thread::yield();
                latencies[i] = nanoseconds(Clock::now() - msg.offered);
                assert(latencies[i] >= 0);
                assert(msg.producer < Producers && received[msg.producer]++ == msg.sequence);
            }
        });
        workers.clear();
        for (const auto count : received) assert(count == quota);
        assert(!queue.try_pop());
        if (!trial) continue;
        retries += std::accumulate(backpressure.begin(), backpressure.end(), Tick{0});
        pooled.insert(pooled.end(), latencies.begin(), latencies.end());
        std::sort(latencies.begin(), latencies.end());
        p50.push_back(quantile(latencies, 50));
        p99.push_back(quantile(latencies, 99));
        throughputs.push_back(1e9 * messages / elapsed);
    }
    std::sort(pooled.begin(), pooled.end());
    return {{"producers", Producers}, {"consumers", 1}, {"capacity", Queue::capacity()},
            {"cdf", distribution(pooled)},
            {"payload_bytes", sizeof(Envelope)}, {"messages_per_trial", messages},
            {"messages_measured", pooled.size()}, {"push_retries", retries},
            {"p50_ns", quantile(pooled, 50)}, {"p99_ns", quantile(pooled, 99)},
            {"trial_p50_ns", series(p50)}, {"trial_p99_ns", series(p99)},
            {"messages_per_second", series(throughputs)}};
}

Json ipc(Settings s) {
    return {{"interval", "First enqueue attempt to dequeue, including queueing and retry"},
            {"percentiles", "Nearest rank over pooled messages, no clock subtraction"},
            {"spsc", ipc_benchmark<SpscRing<Envelope, 64>, 1>(s)},
            {"mpsc", ipc_benchmark<MpscRing<Envelope, 64>, 4>(s)}};
}

Json policy(Settings s) {
    const auto vm = PolicyVm::compile({
        {PolicyKind::tool, 7, 3, 512}, {PolicyKind::syscall, 0, 4, 4096},
        {PolicyKind::tool, 9, 8, 128}, {PolicyKind::syscall, 1, 16, 1024}
    });
    const PolicyGrant grant{42, 3, 4, 1000};
    constexpr std::size_t batch = 4096, passes = 128;
    std::mt19937 random(s.seed);
    std::vector<PolicyRequest> requests;
    std::size_t expected = 0;
    for (std::size_t i = 0; i < batch; ++i) {
        const bool syscall = random() & 1;
        const bool permitted = random() & 1;
        const Tick now = random() % 1100;
        const Tick cost = random() % 640;
        const auto op = static_cast<std::uint32_t>(syscall ? !permitted : (permitted ? 7 : 9));
        requests.push_back({syscall ? PolicyKind::syscall : PolicyKind::tool, op, 42, now, cost});
        expected += permitted && now < 1000 && (syscall || cost <= 512);
    }
    assert(expected > 0 && expected < batch);
    Tick steps = 0;
    const auto samples = repeat(s, [&] {
        Tick accepted = 0;
        steps = 0;
        const auto elapsed = measured([&] {
            for (unsigned p = 0; p < passes; ++p) {
                for (const auto& q : requests) {
                    const auto result = vm.evaluate(q, grant);
                    accepted += result.allowed;
                    steps += result.steps;
                }
            }
        });
        assert(accepted == expected * passes);
        return elapsed / (batch * passes);
    });
    // Measure short batches separately to reduce clock overhead. Account
    // for all outcomes and keep these samples out of the throughput trials.
    constexpr unsigned width = 64;
    Samples costs;
    for (unsigned p = 0; p < passes; ++p) {
        unsigned accepted = 0;
        for (unsigned i = 0; i < batch; i += width) {
            costs.push_back(measured([&] {
                for (unsigned k = i; k < i + width; ++k)
                    accepted += vm.evaluate(requests[k], grant).allowed;
            }) / width);
        }
        assert(accepted == expected);
    }
    std::sort(costs.begin(), costs.end());
    return {{"ns_per_op", median(samples)}, {"trial_ns_per_op", series(samples)},
            {"cdf", distribution(costs)}, {"cdf_batch_size", width},
            {"requests_per_trial", batch * passes}, {"granted_per_trial", expected * passes},
            {"steps_per_trial", steps}, {"rules", 4}, {"bytecode_bytes", vm.encode().size()}};
}

struct Query {
    std::string text;
    std::vector<float> vector;
};

class Corpus {
public:
    static constexpr std::size_t count = 2048, dimensions = 32, queries = 128;
    static constexpr std::size_t k = 10;
    HybridIndex store;
    std::vector<Query> workload;
    HybridIndex::Options options{};
    double build_ms{};

    explicit Corpus(Settings s)
        : store(HybridIndex::Config{dimensions, 12, 80, s.seed}) {
        std::mt19937 random(s.seed);
        auto embedding = [&] {
            std::vector<float> result(dimensions);
            for (auto& x : result) x = static_cast<float>(2 * unit(random) - 1);
            return result;
        };
        auto topic = [&] { return std::string("topic") + std::to_string(random() % 64); };
        auto term = [&] { return std::string("term") + std::to_string(random() % 256); };
        std::vector<HybridIndex::Document> docs;
        for (std::size_t id = 1; id <= count; ++id) {
            std::string text = topic();
            for (unsigned j = 0; j < 12; ++j) text += " " + term();
            docs.push_back({id, std::move(text), embedding()});
        }
        build_ms = measured([&] {
            for (auto& doc : docs) store.upsert(std::move(doc));
        }) / 1e6;
        for (std::size_t i = 0; i < queries; ++i) {
            auto text = topic();
            text += " " + term();
            workload.push_back({std::move(text), embedding()});
        }
        options.ef_search = 48;
        options.visit_cap = 640;
        assert(store.stats().live_documents == count && store.stats().layers > 1);
    }

    std::vector<HybridIndex::Hit> lookup(std::size_t index) const {
        const auto& q = workload.at(index);
        return store.search(q.text, q.vector, k, options);
    }

    Json benchmark(Settings s) const {
        std::size_t hits = 0;
        Tick expected = 0;
        for (std::size_t i = 0; i < queries; ++i) {
            const auto& q = workload.at(i);
            const auto actual = lookup(i);
            const auto exact = store.exact(q.text, q.vector, k, options);
            assert(actual.size() == k && exact.size() == k);
            for (const auto& a : actual) {
                expected += a.id;
                hits += std::any_of(exact.begin(), exact.end(), [&](const auto& b) {
                    return b.id == a.id;
                });
            }
        }
        const auto qps = repeat(s, [&] {
            Tick checksum = 0;
            const auto elapsed = measured([&] {
                for (std::size_t i = 0; i < queries; ++i) {
                    for (const auto& result : lookup(i)) checksum += result.id;
                }
            });
            assert(checksum == expected);
            return 1e9 * queries / elapsed;
        });
        return {{"documents", count}, {"dimensions", dimensions}, {"queries_per_trial", queries},
                {"k", k}, {"ef_search", options.ef_search}, {"visit_cap", options.visit_cap},
                {"build_ms", build_ms}, {"qps", median(qps)}, {"trial_qps", series(qps)},
                {"layers", store.stats().layers}, {"directed_edges", store.stats().directed_edges},
                {"reference_slots", queries * k}, {"relevant_hits", hits},
                {"recall_at_10", static_cast<double>(hits) / (queries * k)},
                {"reference", "Exhaustive cosine with identical BM25 and reciprocal rank fusion"},
                {"workload", "Seeded uniform vectors, topic and term queries, independent of corpus"}};
    }
};

Json mus(Settings s) {
    // Odd cycles cannot be colored by two alternating truth values. Removing
    // either inequality at any edge permits a coloring with one equal pair.
    constexpr int vertices = 51;
    std::vector<MusSolver::Clause> clauses;
    for (int a = 1; a <= vertices; ++a) {
        const int b = a % vertices + 1;
        clauses.push_back({a, b});
        clauses.push_back({-a, -b});
    }
    const MusSolver solver(std::move(clauses));
    const auto reference = solver.solve();
    assert(reference.status == MusStatus::unsatisfiable && reference.core.size() == 2 * vertices);
    for (std::size_t j = 0; j < reference.core.size(); ++j) {
        auto subset = reference.core;
        subset.erase(subset.begin() + static_cast<std::ptrdiff_t>(j));
        assert(solver.check(subset).status == MusStatus::satisfiable);
    }
    constexpr unsigned batch = 8;
    const auto samples = repeat(s, [&] {
        std::size_t total = 0;
        const auto elapsed = measured([&] {
            for (unsigned i = 0; i < batch; ++i) {
                const auto result = solver.solve();
                assert(result.status == MusStatus::unsatisfiable);
                total += result.core.size();
            }
        });
        assert(total == reference.core.size() * batch);
        return elapsed / (1e6 * batch);
    });
    return {{"solve_ms", median(samples)}, {"trial_ms", series(samples)}, {"solves_per_trial", batch},
            {"formula", "Odd cycle with two binary clauses per edge"},
            {"variables", solver.variables()}, {"clauses", solver.clauses()},
            {"minimal_core", reference.core.size()}, {"oracle_queries", reference.stats.queries},
            {"verified_satisfiable_deletions", reference.core.size()}};
}

Json conformal(Settings s) {
    constexpr std::size_t n = 1024, fits = 128, decisions = 262144;
    constexpr double alpha = 0.05;
    std::mt19937 random(s.seed);
    std::vector<std::vector<double>> calibration(fits, std::vector<double>(n));
    for (auto& row : calibration) {
        for (auto& score : row) score = unit(random);
    }
    const auto rank = ConformalGate::rank_for(n, alpha);
    double expected = 0;
    for (const auto& row : calibration) {
        auto sorted = row;
        std::sort(sorted.begin(), sorted.end());
        expected += sorted.at(rank - 1);
    }
    const auto fitting = repeat(s, [&] {
        double checksum = 0;
        const auto elapsed = measured([&] {
            for (const auto& row : calibration) {
                const ConformalGate gate(row, alpha);
                checksum += gate.threshold().value();
            }
        });
        assert(checksum == expected);
        return elapsed / (1e3 * fits);
    });
    const ConformalGate gate(calibration.front(), alpha);
    std::vector<double> scores(decisions);
    for (auto& score : scores) score = unit(random);
    const auto threshold = gate.threshold().value();
    const auto accepted = std::count_if(scores.begin(), scores.end(),
                                        [&](double x) { return x > threshold; });
    const auto samples = repeat(s, [&] {
        std::ptrdiff_t checksum = 0;
        const auto elapsed = measured([&] {
            for (const auto score : scores) checksum += gate.accepts(score);
        });
        assert(checksum == accepted);
        return elapsed / decisions;
    });
    return {{"fit_us", median(fitting)}, {"trial_fit_us", series(fitting)},
            {"decision_ns", median(samples)}, {"trial_decision_ns", series(samples)},
            {"scores_per_fit", n}, {"fits_per_trial", fits}, {"fit_includes_copy", true},
            {"decisions_per_trial", decisions}, {"accepted_per_trial", accepted},
            {"alpha", alpha}, {"rank", rank}, {"score_distribution", "Seeded uniform [0, 1)"}};
}

enum class Mode { direct, demand, warmed };

struct CacheRun {
    double total_ms{};
    double demand_ms{};
    Samples demand_us;
    std::vector<std::string> output;
    std::size_t hits{};
    std::size_t evaluations{};
    Speculator::Stats model{};
};

// Invoke four distinct deterministic reductions on a search result. The
// catalog knows which query is active, but does not reveal the next tool.
// Each group visits a new query and later revisits a previous query. A
// seeded minority of transitions break the common cyclic pattern.
class CacheTrace {
    static constexpr std::size_t groups = 96;
    static constexpr std::array<std::string_view, 4> names{
        "first.v1", "last.v1", "sum.v1", "fingerprint.v1"
    };
    const Corpus& corpus_;
    Label label_{"scout", Integrity::trusted, Confidentiality::public_};
    std::string root_;
    std::string env_;
    struct Demand {
        std::size_t index;
        std::size_t tool;
    };
    std::vector<Demand> demands_;

    ToolCall call(Demand d) const {
        return {std::string(names.at(d.tool)), Json{{"query", d.index}}.dump(),
                root_, env_, label_, true};
    }

    ToolOutput evaluate(Demand d) const {
        const auto results = corpus_.lookup(d.index);
        assert(results.size() == Corpus::k);
        std::string value;
        switch (d.tool) {
        case 0:
            value = std::to_string(results.front().id);
            break;
        case 1:
            value = std::to_string(results.back().id);
            break;
        case 2: {
            Tick sum = 0;
            for (const auto& result : results) sum += result.id;
            value = std::to_string(sum);
            break;
        }
        case 3:
            for (const auto& result : results) {
                value += std::to_string(result.id);
                value.push_back(',');
            }
            value = Evidence::digest(value);
            break;
        default:
            throw std::logic_error("Unknown benchmark tool");
        }
        return {0, Labeled(std::move(value), label_)};
    }

public:
    explicit CacheTrace(const Corpus& corpus, Settings s)
        : corpus_(corpus),
          root_(Evidence::digest("memory-corpus-v1:" + std::to_string(s.seed))),
          env_(Evidence::digest("hybrid-reductions-v1")) {
        std::mt19937 random(s.seed);
        for (std::size_t i = 0; i < groups; ++i) {
            std::array<std::size_t, 4> order{0, 1, 2, 3};
            if (random() % 7 == 0) std::swap(order[1], order[2]);
            const auto index = i % (groups / 2);
            for (auto tool : order) demands_.push_back({index, tool});
        }
    }

    CacheRun trial(Mode mode) const {
        ToolCache cache;
        Speculator model("scout", root_, env_);
        CacheRun result;
        result.output.reserve(demands_.size());
        result.demand_us.reserve(demands_.size());
        const auto compute = [&](Demand d) {
            ++result.evaluations;
            return evaluate(d);
        };
        result.total_ms = measured([&] {
            for (std::size_t i = 0; i < demands_.size(); ++i) {
                const auto current = demands_[i];
                // Only the active query ID and the host catalog are visible
                // to speculation. The next operation is chosen by the model.
                if (mode == Mode::warmed && i) {
                    std::vector<Speculator::Candidate> catalog;
                    for (std::size_t j = 0; j < names.size(); ++j) {
                        const Demand option{current.index, j};
                        catalog.push_back({call(option), 1, [&, option] { return compute(option); }});
                    }
                    const auto plan = model.prewarm(cache, catalog, 1);
                    assert(!plan.failed && plan.spent <= 1);
                }
                const double duration = measured([&] {
                    const auto request = call(current);
                    if (mode == Mode::direct) {
                        auto output = compute(current);
                        result.output.push_back(output.payload.value());
                        return;
                    }
                    const auto reply = cache.execute(request, [&] { return compute(current); });
                    assert(!reply.output.exit_code);
                    const bool hit = reply.source == CacheSource::hit;
                    result.hits += hit;
                    result.output.push_back(reply.output.payload.value());
                    if (mode == Mode::warmed) model.observe(request, hit);
                });
                result.demand_us.push_back(duration / 1e3);
            }
            model.finish();
        }) / 1e6;
        result.demand_ms = std::accumulate(result.demand_us.begin(), result.demand_us.end(), 0.0) / 1e3;
        result.model = model.stats();
        assert(result.total_ms >= result.demand_ms);
        assert(result.evaluations + result.hits == demands_.size() + result.model.warmed);
        assert(result.model.useful + result.model.wasted == result.model.warmed);
        return result;
    }

    Json benchmark(Settings s) const {
        Samples uncached, demand, inclusive, warm_demand;
        Tick direct_runs = 0, demand_runs = 0, warmed_runs = 0;
        Tick useful = 0, wasted = 0, demands = 0, hits = 0, ordinary_hits = 0;
        for (unsigned i = 0; i <= s.repetitions; ++i) {
            std::array<CacheRun, 3> runs;
            // Rotate trial order to distribute cold-start and thermal effects.
            for (unsigned j = 0; j < 3; ++j) {
                const auto mode = (i + j) % runs.size();
                runs[mode] = trial(static_cast<Mode>(mode));
            }
            const auto& [direct, ordinary, warm] = runs;
            assert(direct.output == warm.output && direct.output == ordinary.output);
            if (!i) continue;
            uncached.push_back(direct.total_ms);
            demand.push_back(ordinary.total_ms);
            inclusive.push_back(warm.total_ms);
            warm_demand.push_back(warm.demand_ms);
            direct_runs += direct.evaluations;
            demand_runs += ordinary.evaluations;
            warmed_runs += warm.evaluations;
            demands += demands_.size();
            hits += warm.hits;
            ordinary_hits += ordinary.hits;
            useful += warm.model.useful;
            wasted += warm.model.wasted;
        }
        return {
            {"demands", demands}, {"demand_hits", hits},
            {"hit_rate", static_cast<double>(hits) / demands},
            {"demand_only_hit_rate", static_cast<double>(ordinary_hits) / demands},
            {"uncached_executions", direct_runs}, {"demand_only_executions", demand_runs},
            {"speculative_executions_including_demand", warmed_runs},
            {"useful_prewarms", useful}, {"wasted_prewarms", wasted},
            {"uncached_ms", median(uncached)}, {"demand_only_ms", median(demand)},
            {"inclusive_ms", median(inclusive)}, {"speedup", median(uncached) / median(inclusive)},
            {"cache_relative_speedup", median(demand) / median(inclusive)},
            {"trial_uncached_ms", series(uncached)}, {"trial_demand_only_ms", series(demand)},
            {"trial_inclusive_ms", series(inclusive)}, {"trial_warmed_demand_ms", series(warm_demand)},
            {"method", "Fresh cache each trial. Four reductions per query, 48 queries revisited once. "
                       "Seeded order changes. Equal output required across all three modes. "
                       "Speedup divides uncached time by inclusive serial time including all prewarming. "
                       "Cache relative speedup uses demand-only caching as its baseline."}
        };
    }
};

// A kernel-only workload: accept a scheduled research item, require a
// capability, retrieve candidates, verify the cited bytes, invalidate a
// selected source, apply a score gate and filter the outgoing decision.
// The score is the top hit's deterministic cosine mapped into [0,1].
// This fixture measures cost, not research quality or empirical risk.
Json pipeline(Settings s, const Corpus& corpus) {
    constexpr std::size_t jobs = Corpus::queries;
    const auto vm = PolicyVm::compile({{PolicyKind::tool, 7, 1, 32}});
    const auto gate = ConformalGate({0.15, 0.25, 0.5, 0.65, 0.7, 0.75, 0.85}, 0.5);
    const EgressGuard guard(Capability("scout", {"index.example.org"}));
    const PolicyGrant grant{42, 1, 0, 4096};
    Tick checksum = 0;
    std::size_t approved = 0;
    std::size_t invalidated = 0;
    std::size_t blocked = 0;
    const auto throughput = repeat(s, [&] {
        Scheduler scheduler(16, 1);
        scheduler.add_account(1, {12, 24, 1});
        scheduler.add_account(2, {12, 24, 2});
        SpscRing<Tick, 8> queue;
        approved = invalidated = blocked = 0;
        Tick digest = 0;
        const auto elapsed = measured([&] {
            for (std::size_t i = 0; i < jobs; ++i) {
                scheduler.submit({i + 1, i % 2 + 1, i / 3, 2048 + i % 8, 1, 2});
            }
            while (scheduler.pending()) {
                auto slice = scheduler.step_until(4096);
                assert(slice);
                if (!slice->job) continue;
                const auto id = *slice->job;
                assert(queue.try_push(id));
                const auto task = queue.try_pop();
                assert(task && *task == id);
                const auto access = vm.evaluate({PolicyKind::tool, 7, 42, slice->begin, 1}, grant);
                assert(access.allowed);
                const auto results = corpus.lookup(*task - 1);
                const auto& best = results.at(0);
                const auto record = corpus.store.get(best.id);
                assert(record && !record->text.empty());
                const auto& text = record->text;
                const ClaimDag graph({{"e", "https://index.example.org/document/" + std::to_string(best.id),
                                       "2026-01-01T00:00:00Z", text, Evidence::digest(text), 0, text.size(), text}},
                                     {{"a", "Indexed bytes", {"e"}, {}, {}},
                                      {"b", "Derived reference", {}, {"a"}, {}}});
                std::vector<std::string> seeds;
                if (*task % 11 == 0) seeds.push_back("e");
                const auto decision = graph.evaluate(seeds);
                assert(decision.invalidated.size() == 3 * seeds.size());
                invalidated += !decision.invalidated.empty();
                const auto score = std::clamp((best.cosine + 1) / 2, 0.0, 1.0);
                const bool accept = gate.accepts(score) && decision.invalidated.empty();
                const auto integrity = *task % 7 ? Integrity::trusted : Integrity::untrusted;
                const std::array labels{Label("scout", integrity, Confidentiality::public_)};
                const bool may_report = guard.evaluate("index.example.org", labels).allowed;
                blocked += !may_report;
                approved += accept && may_report;
                digest += best.id + 3 * decision.invalidated.size() + 5 * accept + 7 * may_report;
            }
        });
        assert(scheduler.stats().completed == jobs && scheduler.stats().tokens == jobs * 2);
        assert(blocked == jobs / 7 && invalidated == jobs / 11);
        assert(!checksum || checksum == digest);
        checksum = digest;
        return 1e9 * jobs / elapsed;
    });
    return {{"operations_per_second", median(throughput)}, {"trial_operations_per_second", series(throughput)},
            {"jobs_per_trial", jobs}, {"invalidated_per_trial", invalidated},
            {"egress_denied_per_trial", blocked}, {"approved_per_trial", approved},
            {"checksum", checksum}, {"workload", "Single-thread EDF to SPSC to VM to hybrid retrieval "
                "to SHA-256 evidence DAG to conformity and egress checks. Corpus and policy built before timing."}};
}

Json ifc_matrix() {
    using C = Confidentiality;
    using I = Integrity;
    const Label clean("sender", I::trusted, C::public_);
    const EgressGuard guard(Capability("sender", {"api.example.org"}));
    const std::array labels{clean, Label("sender", I::untrusted, C::public_),
        Label("sender", I::trusted, C::internal), Label("sender", I::trusted, C::secret),
        Label("peer", I::trusted, C::public_), clean.join(Label("peer", I::untrusted, C::secret))};
    const std::array names{"clean", "untrusted", "internal", "secret", "foreign", "mixed"};
    const std::array fields{"control", "domain", "method", "target", "header_name", "header_value", "body"};
    Json rows = Json::array();
    for (size_t r = 0; r < labels.size(); ++r) {
        std::array<unsigned, fields.size()> blocked{};
        for (size_t column = 0; column < fields.size(); ++column) {
            const auto label = [&](size_t field) { return column == field ? labels[r] : clean; };
            for (unsigned i = 0; i < 64; ++i) {
                const auto id = std::to_string(i);
                ToolRequest request{label(0), {"api.example.org", label(1)}, {i%2 ? "POST" : "PUT", label(2)},
                    {"/records/" + id, label(3)}, {{{"x-swarm-meta-record", label(4)}, {id, label(5)}}},
                    {"record " + id, label(6)}};
                const auto outcome = guard.prepare(request);
                assert(outcome.decision.allowed == outcome.request.has_value());
                assert(outcome.decision.allowed == (r == 0));
                blocked[column] += !outcome.decision.allowed;
            }
        }
        rows.push_back({{"label", names[r]}, {"blocked", blocked}});
    }
    return {{"columns", fields}, {"trials_per_cell", 64}, {"rows", rows}};
}

// Independent integer oracle for decimal ranks. Replay nearby reachable
// trajectories as well as counter snapshots around the reported boundary.
Json decimal_ranks(std::uint32_t seed) {
    std::vector<double> scores(1999);
    for (std::size_t i = 0; i < scores.size(); ++i) scores[i] = (i+1) / 2000.0;
    std::uint64_t resumed = 0, streamed = 0, mismatches = 0;
    for (int a : {9, 10}) {
        for (int n = 0; n < 1000; ++n) {
            for (int e = 0; e <= n; ++e) {
                const int u = 100*a + 2*(a*n - 100*e);
                if (u <= 0 || u >= 10000) continue;
                const auto expected = static_cast<std::size_t>(2000 - u / 5);
                AdaptiveConformalGate stream(scores, a/100.0, 0.02, n, e);
                mismatches += stream.evaluate(0.5).rank != expected;
                ++resumed;
            }
        }
    }
    std::mt19937 rng(seed);
    for (int a = 1; a <= 13; ++a) {
        AdaptiveConformalGate stream(scores, a/100.0, 0.02);
        int errors = 0;
        for (int i = 0; i < 20000; ++i) {
            const int units = 100*a + 2*(a*i - 100*errors);
            const int rank = 2000 - std::clamp(units, 0, 10000) / 5;
            const int q = static_cast<int>(rng() % 2001);
            const bool accepted = rank == 0 || q > rank;
            const auto d = stream.step(q/2000.0);
            mismatches += d.rank != static_cast<std::size_t>(rank) || d.accepted != accepted;
            errors += accepted;
            ++streamed;
        }
    }
    if (mismatches) throw std::logic_error("Adaptive decimal rank mismatch");
    return {{"calibration_size", scores.size()}, {"resumed", resumed},
            {"streamed", streamed}, {"mismatches", mismatches}};
}

Json execute(Settings settings) {
    Json out = {{"schema_version", 1}, {"seed", settings.seed},
                {"repetitions", settings.repetitions}, {"warmup_trials", 1},
                {"clock", "std::chrono::steady_clock"},
                {"clock_period_ns", 1e9 * Clock::period::num / Clock::period::den},
                {"hardware_threads_reported", std::thread::hardware_concurrency()},
                {"aggregation", "Median of timed trials unless marked pooled or total; first warmup discarded"}};
    out["ipc"] = ipc(settings);
    out["policy_vm"] = policy(settings);
    const Corpus corpus(settings);
    out["hybrid_index"] = corpus.benchmark(settings);
    out["mus"] = mus(settings);
    out["conformal"] = conformal(settings);
    out["speculative_cache"] = CacheTrace(corpus, settings).benchmark(settings);
    out["macro"] = pipeline(settings, corpus);
    out["ifc_matrix"] = ifc_matrix();
    out["aci"] = aci_workload(settings.seed);
    out["aci"]["decimal_ranks"] = decimal_ranks(settings.seed);
    out["async_prefetch"] = async_workload(settings.seed);
    return out;
}

} // namespace

int main(int argc, char** argv) {
    if (argc == 2 && std::string_view(argv[1]) == "--help") {
        std::cout << "swarmos-kernel-bench [--seed UINT32] [--repetitions 1..25]\n";
        return 0;
    }
    try {
        const auto report = execute(arguments(argc, argv));
        std::cout << report.dump(2) << '\n';
        return std::cout.good() ? 0 : 1;
    } catch (const std::exception& error) {
        std::cerr << "Benchmark failed: " << error.what() << '\n';
        return 1;
    }
}
