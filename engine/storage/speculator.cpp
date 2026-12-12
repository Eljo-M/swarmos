// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/speculator.hpp"
#include "core/ipc.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <list>
#include <map>
#include <stdexcept>
#include <thread>
#include <utility>

namespace swarmos {
namespace {
using History = std::vector<std::string>;
using Tick = std::uint64_t;

bool hex_digest(std::string_view text) {
    return text.size() == 64 && std::all_of(text.begin(), text.end(), [](char c) {
        return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
    });
}

void validate(const Speculator::Config& c) {
    if (c.order == 0 || c.order > 8 || c.contexts < c.order || c.contexts > 8192 ||
        !c.successors || c.successors > 64 || !std::isfinite(c.half_life) ||
        c.half_life < 1 || c.half_life > 1000000 ||
        !std::isfinite(c.min_support) || c.min_support < 1 ||
        !std::isfinite(c.min_confidence) || c.min_confidence <= 0 ||
        c.min_confidence > 1 || c.max_attempts == 0 || c.max_attempts > 16) {
        throw std::invalid_argument("Invalid prediction bounds");
    }
}

void accumulate(Tick& total, Tick delta) noexcept {
    total += std::min(delta, std::numeric_limits<Tick>::max() - total);
}

struct Edge {
    double count{};
    double useful{};
    double wasted{};

    void decay(double factor) {
        count *= factor;
        useful *= factor;
        wasted *= factor;
    }

    double reliability(double factor) const {
        return (2.0 + useful * factor) / (2.0 + (useful + wasted) * factor);
    }
};

struct Row {
    Tick updated{};
    double total{};
    std::map<std::string, Edge> next;
    std::list<History>::iterator position;

    double factor(Tick tick, double half_life) const {
        return std::exp2(-static_cast<double>(tick - updated) / half_life);
    }

    void decay(Tick tick, double half_life) {
        const double multiplier = factor(tick, half_life);
        total *= multiplier;
        for (auto& entry : next) entry.second.decay(multiplier);
        updated = tick;
    }

    void train(const std::string& id, std::size_t limit) {
        if (!next.contains(id) && next.size() >= limit) {
            // Keep evicted mass in the denominator. Otherwise a narrow table
            // could turn unrelated tools into a confident guess.
            auto victim = std::min_element(next.begin(), next.end(), [](const auto& a, const auto& b) {
                return a.second.count < b.second.count;
            });
            next.erase(victim);
        }
        next[id].count += 1.0;
        total += 1.0;
    }
};

struct Pending {
    History context;
    std::string tool;
    std::string digest;
    Tick cost;
};

struct PlanningScope {
    bool& busy;
    explicit PlanningScope(bool& flag) : busy(flag) { busy = true; }
    ~PlanningScope() { busy = false; }
};
} // namespace

class Speculator::Impl {
    friend class AsyncSpeculator;
    std::string principal_;
    std::string workspace_;
    std::string environment_;
    Config config_;
    History history_;
    std::list<History> lru_;
    std::map<History, Row> rows_;
    std::vector<Pending> pending_;
    Stats totals_;
    bool planned_ = true;
    bool busy_ = false;

    void require_idle() const {
        if (busy_) throw std::logic_error("Recursive speculative scheduling");
    }

    bool eligible(const ToolCall& call) const {
        return call.pure && call.workspace_merkle_root == workspace_ &&
               call.env_hash == environment_ && call.label.owned_by(principal_) &&
               call.label.integrity() == Integrity::trusted &&
               call.label.confidentiality() == Confidentiality::public_ &&
               !call.tool_id.empty() && call.tool_id.size() <= 128;
    }

    History suffix(std::size_t size) const {
        return History(history_.end() - static_cast<std::ptrdiff_t>(size), history_.end());
    }

    Row& touch(const History& context) {
        auto existing = rows_.find(context);
        if (existing != rows_.end()) {
            lru_.splice(lru_.end(), lru_, existing->second.position);
            return existing->second;
        }
        if (rows_.size() == config_.contexts) {
            rows_.erase(lru_.front());
            lru_.pop_front();
        }
        lru_.push_back(context);
        try {
            auto& row = rows_[context];
            row.position = std::prev(lru_.end());
            return row;
        } catch (...) {
            lru_.pop_back();
            throw;
        }
    }

    void feedback(const Pending& item, bool useful) {
        if (useful) {
            accumulate(totals_.useful, 1);
            accumulate(totals_.useful_cost, item.cost);
        } else {
            accumulate(totals_.wasted, 1);
            accumulate(totals_.wasted_cost, item.cost);
        }
        auto row = rows_.find(item.context);
        if (row == rows_.end()) return;
        auto edge = row->second.next.find(item.tool);
        if (edge == row->second.next.end()) return;
        row->second.decay(totals_.observations, config_.half_life);
        // Log cost prevents a single expensive observation from permanently
        // silencing a useful path. Public counters use actual reserved units.
        double& counter = useful ? edge->second.useful : edge->second.wasted;
        counter += std::log2(1.0 + static_cast<double>(item.cost));
    }

    void settle(std::string_view demand_hit) {
        for (const auto& item : pending_) {
            feedback(item, !demand_hit.empty() && item.digest == demand_hit);
        }
        pending_.clear();
    }

public:
    Impl(std::string principal, std::string workspace, std::string environment, Config config)
        : principal_(std::move(principal)), workspace_(std::move(workspace)),
          environment_(std::move(environment)), config_(config) {
        validate(config_);
        if (!valid_principal(principal_) || !hex_digest(workspace_) || !hex_digest(environment_)) {
            throw std::invalid_argument("Invalid speculation scope");
        }
        history_.reserve(config_.order);
        pending_.reserve(config_.max_attempts);
    }

    void finish() {
        require_idle();
        settle({});
        history_.clear();
        planned_ = true;
    }

    void observe(const ToolCall& demand, bool hit) {
        require_idle();
        if (!eligible(demand)) {
            finish();
            return;
        }
        std::string digest;
        try {
            digest = ToolCache::digest(demand);
        } catch (...) {
            finish();
            throw;
        }
        if (totals_.observations == std::numeric_limits<Tick>::max()) {
            throw std::overflow_error("Observation clock exhausted");
        }
        ++totals_.observations;
        settle(hit ? std::string_view(digest) : std::string_view{});
        for (std::size_t order = 1; order <= history_.size(); ++order) {
            auto& row = touch(suffix(order));
            row.decay(totals_.observations, config_.half_life);
            row.train(demand.tool_id, config_.successors);
        }
        if (history_.size() == config_.order) history_.erase(history_.begin());
        history_.push_back(demand.tool_id);
        planned_ = false;
    }

    std::vector<Prediction> predict() const {
        require_idle();
        std::vector<Prediction> result;
        for (std::size_t order = history_.size(); order > 0; --order) {
            const auto found = rows_.find(suffix(order));
            if (found == rows_.end()) continue;
            const Row& row = found->second;
            const auto factor = row.factor(totals_.observations, config_.half_life);
            if (row.total * factor < config_.min_support) continue;
            for (const auto& [tool, edge] : row.next) {
                const auto confidence = (edge.count / row.total) * edge.reliability(factor);
                if (confidence >= config_.min_confidence) {
                    result.push_back({tool, confidence, edge.count * factor, order});
                }
            }
            // A well-sampled, ambiguous suffix is evidence for abstention.
            // Only a sparse suffix backs off to a shorter history.
            break;
        }
        std::sort(result.begin(), result.end(), [](const auto& a, const auto& b) {
            if (a.confidence != b.confidence) return a.confidence > b.confidence;
            return a.tool_id < b.tool_id;
        });
        return result;
    }

    Report prewarm(ToolCache& cache, std::span<const Candidate> catalog, Tick budget) {
        require_idle();
        Report report;
        if (planned_ || !budget) return report;
        if (catalog.size() > 256) throw std::length_error("Speculation catalog too large");
        const auto predictions = predict();
        planned_ = true;
        PlanningScope guard(busy_);
        for (const auto& prediction : predictions) {
            const Candidate* candidate = nullptr;
            for (const auto& entry : catalog) {
                if (entry.call.tool_id != prediction.tool_id) continue;
                if (candidate) {
                    candidate = nullptr;
                    break;
                }
                candidate = &entry;
            }
            if (!candidate || !eligible(candidate->call) || !candidate->execute ||
                !candidate->cost || candidate->cost > budget - report.spent ||
                report.attempted >= config_.max_attempts) {
                ++report.skipped;
                continue;
            }
            const auto& call = candidate->call;
            Pending item{suffix(prediction.order), prediction.tool_id, {}, candidate->cost};
            try {
                item.digest = ToolCache::digest(call);
                if (cache.lookup(call)) {
                    ++report.resident;
                    continue;
                }
            } catch (const std::invalid_argument&) {
                ++report.skipped;
                continue;
            } catch (const std::length_error&) {
                ++report.skipped;
                continue;
            }
            // Charge only when this lane actually executes a tool. Concurrent
            // leaders can win the race between lookup and execute.
            bool ran = false;
            try {
                const auto reply = cache.execute(call, [&] {
                    ran = true;
                    ++report.attempted;
                    report.spent += item.cost;
                    return candidate->execute();
                });
                if (!ran) {
                    ++report.resident;
                    continue;
                }
                if (reply.source == CacheSource::computed && reply.output.exit_code == 0 &&
                    cache.lookup(call).has_value()) {
                    pending_.push_back(std::move(item));
                    ++report.warmed;
                    continue;
                }
            } catch (const std::bad_alloc&) {
                throw;
            } catch (...) {
                // Speculative failures are not demand failures. Avoid echoing
                // exception text, which may include confidential tool data.
            }
            if (ran) feedback(item, false);
            ++report.failed;
        }
        accumulate(totals_.attempted, report.attempted);
        accumulate(totals_.warmed, report.warmed);
        accumulate(totals_.failed, report.failed);
        return report;
    }

    Stats stats() const {
        auto output = totals_;
        output.contexts = rows_.size();
        output.pending = pending_.size();
        return output;
    }
};

Speculator::Speculator(std::string principal, std::string workspace, std::string environment)
    : Speculator(std::move(principal), std::move(workspace), std::move(environment), Config{}) {}

Speculator::Speculator(std::string principal, std::string workspace, std::string environment,
                       Config config)
    : impl_(std::make_unique<Impl>(std::move(principal), std::move(workspace),
                                   std::move(environment), config)) {}

Speculator::~Speculator() = default;

void Speculator::observe(const ToolCall& demand, bool cache_hit) {
    impl_->observe(demand, cache_hit);
}

std::vector<Speculator::Prediction> Speculator::predict() const {
    return impl_->predict();
}

Speculator::Report Speculator::prewarm(ToolCache& cache, std::span<const Candidate> catalog,
                                       std::uint64_t budget) {
    return impl_->prewarm(cache, catalog, budget);
}

void Speculator::finish() { impl_->finish(); }
Speculator::Stats Speculator::stats() const { return impl_->stats(); }

namespace {
using Timer = std::chrono::steady_clock;
using Nanoseconds = std::chrono::nanoseconds;
using AtomicCount = std::atomic<std::uint64_t>;

// Shared until every worker on this stream has retired its callback. A stream
// can have older, interrupted work in several lanes after a prediction miss.
struct Accounting {
    AtomicCount outstanding{}, warmed{}, failed{}, resident{}, cancelled{};
    void retire() noexcept {
        if (outstanding.fetch_sub(1, std::memory_order_acq_rel) == 1) {
            outstanding.notify_all();
        }
    }
    void drain() const noexcept {
        for (;;) {
            const auto n = outstanding.load(std::memory_order_acquire);
            if (n == 0) return;
            outstanding.wait(n, std::memory_order_relaxed);
        }
    }
};

struct Forecast {
    Pending item;
    AsyncSpeculator::Candidate input;
    std::shared_ptr<ToolCache> cache;
    std::shared_ptr<Accounting> counters;
    std::atomic<bool> cancelled{};
    // Publish the measured service time only after successful insertion.
    std::atomic<std::int64_t> service_ns{-1};

    Forecast(Pending key, const AsyncSpeculator::Candidate& value,
             std::shared_ptr<ToolCache> target, std::shared_ptr<Accounting> totals)
        : item(std::move(key)), input(value), cache(std::move(target)), counters(std::move(totals)) {}

    bool stopped() noexcept {
        if (!cancelled.load(std::memory_order_acquire)) return false;
        ++counters->cancelled;
        return true;
    }

    void run() noexcept {
        try {
            if (stopped()) return;
            if (cache->lookup(input.call)) {
                ++counters->resident;
                return;
            }
            if (stopped()) return;
            const auto start = Timer::now();
            auto result = input.execute(cancelled);
            const auto elapsed = std::chrono::duration_cast<Nanoseconds>(Timer::now() - start);
            // Commit boundary. Speculative failures, cancellations and partial
            // outputs never reach a demand caller sharing a cache flight.
            if (stopped()) return;
            if (result.exit_code != 0 || !result.payload.label().valid()) {
                ++counters->failed;
                return;
            }
            const auto reply = cache->execute(input.call, [&] { return std::move(result); });
            if (reply.source != CacheSource::computed) {
                ++counters->resident;
            } else if (cache->lookup(input.call)) {
                service_ns.store(elapsed.count(), std::memory_order_release);
                ++counters->warmed;
            } else {
                ++counters->failed;
            }
        } catch (...) {
            if (!stopped()) ++counters->failed;
        }
    }
};

// A rolling lower median is >= threshold exactly when strictly more than
// half of the recent times are >= threshold. The bit window avoids sorting
// or allocating in the demand path. An EWMA suppresses threshold chatter.
class LatencyGate {
    static constexpr std::size_t depth = 9;
    std::array<bool, depth> slow_{};
    unsigned count_{}, cursor_{}, above_{};
public:
    double ewma_us{};
    std::uint64_t samples{};
    bool enabled{};

    void observe(Nanoseconds dt) noexcept {
        const double us = std::chrono::duration<double, std::micro>(dt).count();
        ewma_us = samples ? ewma_us + (us - ewma_us) * 0.25 : us;
        ++samples;
        above_ -= slow_[cursor_];
        slow_[cursor_] = dt >= AsyncSpeculator::threshold;
        above_ += slow_[cursor_];
        cursor_ = (cursor_ + 1) % depth;
        if (count_ < depth) ++count_;
        enabled = count_ >= 3 && 2 * above_ > count_ &&
                  ewma_us >= std::chrono::duration<double, std::micro>(AsyncSpeculator::threshold).count();
    }
};
} // namespace

class PrefetchPool::Impl {
    struct Lane {
        MpscRing<std::shared_ptr<Forecast>, 8> jobs;
        AtomicCount epoch{};
        std::atomic<bool> closing{};
        std::thread worker;

        Lane() : worker([this] { consume(); }) {}
        Lane(const Lane&) = delete;
        Lane& operator=(const Lane&) = delete;
        ~Lane() {
            closing.store(true, std::memory_order_release);
            wake();
            worker.join();
        }
        void wake() noexcept {
            epoch.fetch_add(1, std::memory_order_release);
            epoch.notify_one();
        }
        void consume() noexcept {
            for (;;) {
                // Sample the generation before inspecting the queue to avoid
                // a lost notification between an empty probe and sleeping.
                const auto observed = epoch.load(std::memory_order_acquire);
                if (auto next = jobs.try_pop()) {
                    auto totals = (*next)->counters;
                    (*next)->run();
                    next.reset();
                    totals->retire();
                    continue;
                }
                if (closing.load(std::memory_order_acquire)) return;
                epoch.wait(observed, std::memory_order_acquire);
            }
        }
    };
    std::vector<std::unique_ptr<Lane>> lanes_;
    AtomicCount cursor_{};

public:
    explicit Impl(std::size_t workers) {
        if (!workers || workers > 64) throw std::invalid_argument("Invalid worker count");
        lanes_.reserve(workers);
        for (std::size_t i = 0; i < workers; ++i) lanes_.push_back(std::make_unique<Lane>());
    }
    bool submit(const std::shared_ptr<Forecast>& forecast) noexcept {
        const auto first = cursor_.fetch_add(1, std::memory_order_relaxed);
        ++forecast->counters->outstanding;
        for (std::size_t i = 0; i < lanes_.size(); ++i) {
            auto& lane = *lanes_[(first + i) % lanes_.size()];
            if (!lane.jobs.try_push(forecast)) continue;
            lane.wake();
            return true;
        }
        forecast->counters->retire();
        return false;
    }
};

PrefetchPool::PrefetchPool(std::size_t workers) : impl_(std::make_unique<Impl>(workers)) {}
PrefetchPool::~PrefetchPool() = default;

class AsyncSpeculator::Impl {
public:
    Speculator history;
    std::shared_ptr<ToolCache> cache;
    std::shared_ptr<PrefetchPool> pool;
    std::shared_ptr<Accounting> counters = std::make_shared<Accounting>();
    std::vector<std::shared_ptr<Forecast>> active;
    LatencyGate gate;
    Tick scheduled{}, saturated{}, useful{};
    unsigned skipped{};
    bool busy{};

    Impl(std::string principal, std::string workspace, std::string environment,
         std::shared_ptr<ToolCache> target, std::shared_ptr<PrefetchPool> workers,
         Speculator::Config config)
        : history(std::move(principal), std::move(workspace), std::move(environment), config),
          cache(std::move(target)), pool(std::move(workers)) {
        if (!cache || !pool) throw std::invalid_argument("Missing cache or worker pool");
        active.reserve(config.max_attempts);
    }

    void check() const {
        if (busy) throw std::logic_error("Recursive asynchronous scheduling");
    }

    void finish() {
        for (auto& task : active) task->cancelled.store(true, std::memory_order_release);
        active.clear();
        history.finish();
    }

    void sample(Nanoseconds dt) {
        const auto previous = gate.enabled;
        gate.observe(dt);
        if (previous && !gate.enabled) finish();
    }

    CacheReply demand(const ToolCall& call, const ToolCache::Compute& compute) {
        check();
        PlanningScope guard(busy);
        auto& model = *history.impl_;
        if (!gate.enabled) {
            const auto start = Timer::now();
            auto result = cache->execute(call, compute);
            if (result.source == CacheSource::computed && result.output.exit_code == 0 &&
                model.eligible(call)) {
                sample(std::chrono::duration_cast<Nanoseconds>(Timer::now() - start));
                skipped = 15;
                if (gate.enabled) model.observe(call, false);
            }
            return result;
        }
        try {
            const bool eligible = model.eligible(call);
            const auto digest = eligible && !active.empty() ? ToolCache::digest(call) : std::string{};
            for (const auto& task : active) {
                if (task->item.digest != digest) task->cancelled.store(true, std::memory_order_release);
            }
            const auto start = Timer::now();
            auto result = cache->execute(call, compute);
            const auto elapsed = std::chrono::duration_cast<Nanoseconds>(Timer::now() - start);
            const auto source = result.source;
            std::int64_t saved = -1;
            for (const auto& task : active) {
                task->cancelled.store(true, std::memory_order_release);
                const auto duration = task->service_ns.load(std::memory_order_acquire);
                const bool hit = source == CacheSource::hit && task->item.digest == digest;
                if (hit && duration >= 0) {
                    ++useful;
                    saved = duration;
                }
                model.feedback(task->item, hit);
            }
            active.clear();
            if (!eligible || result.output.exit_code != 0) {
                finish();
            } else {
                if (saved >= 0) sample(Nanoseconds(saved));
                else if (source == CacheSource::computed) sample(elapsed);
                if (gate.enabled) model.observe(call, source == CacheSource::hit);
            }
            return result;
        } catch (...) {
            finish();
            throw;
        }
    }

    Submission plan(std::span<const Candidate> catalog, Tick budget) {
        check();
        Submission report;
        auto& model = *history.impl_;
        if (!gate.enabled || model.planned_ || !budget) return report;
        if (catalog.size() > 256) throw std::length_error("Speculation catalog too large");
        PlanningScope guard(busy);
        const auto predictions = model.predict();
        model.planned_ = true;
        for (const auto& prediction : predictions) {
            const Candidate* candidate = nullptr;
            for (const auto& entry : catalog) {
                if (entry.call.tool_id != prediction.tool_id) continue;
                if (candidate) {
                    candidate = nullptr;
                    break;
                }
                candidate = &entry;
            }
            if (!candidate || !model.eligible(candidate->call) || !candidate->execute ||
                !candidate->cost || candidate->cost > budget - report.reserved ||
                report.scheduled >= model.config_.max_attempts) {
                ++report.skipped;
                continue;
            }
            Pending item{model.suffix(prediction.order), prediction.tool_id, {}, candidate->cost};
            try {
                item.digest = ToolCache::digest(candidate->call);
            } catch (const std::invalid_argument&) {
                ++report.skipped;
                continue;
            } catch (const std::length_error&) {
                ++report.skipped;
                continue;
            }
            auto task = std::make_shared<Forecast>(std::move(item), *candidate, cache, counters);
            if (!pool->impl_->submit(task)) {
                ++report.saturated;
                ++saturated;
                continue;
            }
            active.push_back(std::move(task));
            ++scheduled;
            ++report.scheduled;
            report.reserved += candidate->cost;
        }
        return report;
    }
};

AsyncSpeculator::AsyncSpeculator(std::string principal, std::string workspace, std::string environment,
                                 std::shared_ptr<ToolCache> cache, std::shared_ptr<PrefetchPool> workers,
                                 Speculator::Config config)
    : impl_(std::make_unique<Impl>(std::move(principal), std::move(workspace),
                                   std::move(environment), std::move(cache), std::move(workers),
                                   config)) {}
AsyncSpeculator::~AsyncSpeculator() { drain(); }

CacheReply AsyncSpeculator::demand(const ToolCall& call, const ToolCache::Compute& compute) {
    // The steady-state fast path forwards the return slot directly into the
    // demand cache. After fifteen unmetered requests, time the next eligible
    // miss. Waiting for a miss avoids aliasing a periodic sequence of hits.
    auto& state = *impl_;
    if (!state.gate.enabled && state.gate.samples >= 9 && state.skipped) {
        state.check();
        PlanningScope guard(state.busy);
        --state.skipped;
        return state.cache->execute(call, compute);
    }
    return impl_->demand(call, compute);
}

bool AsyncSpeculator::enabled() const noexcept { return impl_->gate.enabled; }

void AsyncSpeculator::observe_latency(std::chrono::nanoseconds elapsed) {
    impl_->check();
    if (elapsed.count() < 0) throw std::invalid_argument("Negative service time");
    impl_->sample(elapsed);
}

AsyncSpeculator::Submission AsyncSpeculator::prefetch(std::span<const Candidate> catalog,
                                                      std::uint64_t budget) {
    return impl_->plan(catalog, budget);
}

AsyncSpeculator::Stats AsyncSpeculator::stats() const noexcept {
    const auto& counts = *impl_->counters;
    return {impl_->scheduled, counts.cancelled.load(), counts.warmed.load(), counts.failed.load(),
            counts.resident.load(), impl_->saturated, impl_->useful, impl_->gate.samples,
            impl_->gate.ewma_us, impl_->gate.enabled};
}

void AsyncSpeculator::finish() {
    impl_->check();
    impl_->finish();
}

void AsyncSpeculator::drain() {
    finish();
    impl_->counters->drain();
}

} // namespace swarmos
