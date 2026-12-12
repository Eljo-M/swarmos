// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/speculator.hpp"

#include <array>
#include <atomic>
#include <chrono>
#include <memory>
#include <stdexcept>
#include <thread>
#include <vector>

namespace {
using namespace swarmos;
using namespace std::chrono_literals;
using Candidate = AsyncSpeculator::Candidate;
const Label clean("agent", Integrity::trusted, Confidentiality::public_);
const std::string root(64, 'a'), env(64, 'f');

ToolCall call(std::string id, std::string args = "{}") {
    return {std::move(id), std::move(args), root, env, clean, true};
}
ToolOutput done() { return {0, Labeled<std::string>("ok", clean)}; }

template<class Check>
void until(Check ready) {
    const auto deadline = std::chrono::steady_clock::now() + 5s;
    while (!ready()) {
        assert(std::chrono::steady_clock::now() < deadline);
        std::this_thread::yield();
    }
}

struct Fixture {
    std::shared_ptr<ToolCache> cache = std::make_shared<ToolCache>();
    AsyncSpeculator stream;
    const ToolCall read = call("read");
    const ToolCall compile = call("compile");
    const ToolCall fresh = call("compile", "{\"rev\":2}");

    explicit Fixture(std::shared_ptr<PrefetchPool> pool)
        : stream("agent", root, env, cache, std::move(pool)) {}

    void train() {
        for (int n = 0; n < 9; ++n) stream.observe_latency(2ms);
        (void)cache->execute(read, done);
        (void)cache->execute(compile, done);
        for (int n = 0; n < 6; ++n) {
            (void)stream.demand(read, done);
            (void)stream.demand(compile, done);
            stream.finish();
        }
        (void)stream.demand(read, done);
    }
    AsyncSpeculator::Submission plan(AsyncSpeculator::Compute fn) {
        return stream.prefetch(std::array{Candidate{fresh, 4, std::move(fn)}}, 4);
    }
};

void latency() {
    Fixture f(std::make_shared<PrefetchPool>(1));
    auto& s = f.stream;
    assert(!s.enabled());
    for (int i = 0; i < 3; ++i) s.observe_latency(1ms);
    assert(s.enabled() && s.stats().ewma_us == 1000);
    for (int i = 0; i < 9; ++i) s.observe_latency(80ms);
    for (int i = 0; i < 4; ++i) s.observe_latency(99us);
    assert(s.enabled());
    s.observe_latency(99us);
    assert(s.stats().ewma_us > 1000 && !s.enabled());
    for (int i = 0; i < 50; ++i) s.observe_latency(10us);
    for (int i = 0; i < 5; ++i) s.observe_latency(1001us);
    assert(!s.enabled() && s.stats().ewma_us < 1000);
    s.observe_latency(5ms);
    assert(s.enabled());
    try {
        s.observe_latency(-1ns);
        assert(false);
    } catch (const std::invalid_argument&) {}
}

void admission() {
    Fixture f(std::make_shared<PrefetchPool>(1));
    f.train();
    std::atomic<unsigned> executions{};
    std::array jobs{Candidate{f.fresh, 5, [&](const std::atomic<bool>&) {
        ++executions;
        return done();
    }}};
    assert(f.stream.prefetch(jobs, 4).skipped == 1);
    (void)f.stream.demand(f.read, done);
    const std::array duplicates{jobs[0], jobs[0]};
    assert(f.stream.prefetch(duplicates, 10).skipped == 1);
    auto deny = [&](ToolCall trial) {
        f.stream.finish();
        (void)f.stream.demand(f.read, done);
        auto candidates = jobs;
        candidates.front().call = std::move(trial);
        assert(f.stream.prefetch(candidates, 5).skipped == 1);
    };
    auto bad = f.fresh;
    bad.pure = false;
    deny(bad);
    bad = f.fresh;
    bad.workspace_merkle_root[0] = 'e';
    deny(bad);
    bad = f.fresh;
    bad.env_hash[0] = 'e';
    deny(bad);
    bad = f.fresh;
    bad.label = Label("other", Integrity::trusted, Confidentiality::public_);
    deny(bad);
    bad.label = Label("agent", Integrity::trusted, Confidentiality::secret);
    deny(bad);
    bad.label = Label("agent", Integrity::untrusted, Confidentiality::public_);
    deny(bad);
    deny(call("compile", "{"));
    f.stream.finish();
    (void)f.stream.demand(f.read, done);
    const auto submitted = f.stream.prefetch(jobs, 5);
    assert(submitted.scheduled == 1 && submitted.reserved == 5);
    assert(!f.stream.prefetch(jobs, 5).scheduled);
    until([&] { return f.stream.stats().warmed == 1; });
    const auto reply = f.stream.demand(f.fresh, []() -> ToolOutput { throw std::logic_error("miss"); });
    assert(reply.source == CacheSource::hit && reply.output.payload.value() == "ok");
    assert(reply.output.payload.label().integrity() == Integrity::untrusted);
    assert(executions == 1 && f.stream.stats().useful == 1);
}

void cancellation() {
    Fixture f(std::make_shared<PrefetchPool>(1));
    f.train();
    std::atomic<bool> started{}, observed{};
    const auto submission = f.plan([&](const std::atomic<bool>& stop) {
        started = true;
        until([&] { return stop.load(); });
        observed = true;
        // A late success after cancellation must never populate this key.
        return done();
    });
    assert(submission.scheduled == 1);
    until([&] { return started.load(); });
    // The tool name matches. The arguments do not.
    assert(f.stream.demand(f.compile, done).source == CacheSource::hit);
    until([&] { return observed.load(); });
    f.stream.drain();
    assert(f.stream.stats().cancelled == 1 && !f.cache->lookup(f.fresh));
}

void slow_and_failed() {
    Fixture f(std::make_shared<PrefetchPool>(1));
    f.train();
    std::atomic<bool> started{};
    assert(f.plan([&](const std::atomic<bool>& stop) -> ToolOutput {
        started = true;
        until([&] { return stop.load(); });
        throw std::runtime_error("Interrupted");
    }).scheduled);
    until([&] { return started.load(); });
    // The speculative callback waits for cancellation. A demand that joined
    // an incomplete speculative flight would deadlock at this point.
    assert(f.stream.demand(f.fresh, done).source == CacheSource::computed);
    f.stream.drain();
    assert(f.stream.stats().cancelled == 1 && f.cache->lookup(f.fresh));
    Fixture g(std::make_shared<PrefetchPool>(1));
    g.train();
    assert(g.plan([](const std::atomic<bool>&) -> ToolOutput {
        throw std::runtime_error("failure");
    }).scheduled);
    until([&] { return g.stream.stats().failed == 1; });
    assert(!g.cache->lookup(g.fresh));
    assert(g.stream.demand(g.fresh, done).source == CacheSource::computed);
}

void saturation() {
    auto pool = std::make_shared<PrefetchPool>(1);
    Fixture blocker(pool);
    blocker.train();
    std::atomic<bool> occupied{};
    assert(blocker.plan([&](const std::atomic<bool>& stop) {
        occupied = true;
        until([&] { return stop.load(); });
        return done();
    }).scheduled == 1);
    until([&] { return occupied.load(); });
    std::vector<std::unique_ptr<Fixture>> waiting;
    for (unsigned i = 0; i < 9; ++i) {
        auto& lane = waiting.emplace_back(std::make_unique<Fixture>(pool));
        lane->train();
        auto submission = lane->plan([](const std::atomic<bool>&) {
            assert(false);
            return done();
        });
        assert(submission.scheduled == (i < 8));
        assert(submission.saturated == (i == 8));
        assert(submission.reserved == (i == 8 ? 0 : 4));
        lane->stream.finish();
    }
    blocker.stream.drain();
    for (auto& lane : waiting) {
        lane->stream.drain();
        const auto stats = lane->stream.stats();
        assert(stats.cancelled == stats.scheduled);
        assert(!stats.warmed && !stats.failed && !lane->cache->lookup(lane->fresh));
    }
}

void parallel_producers() {
    auto pool = std::make_shared<PrefetchPool>(3);
    std::vector<std::jthread> lanes;
    for (unsigned i = 0; i < 8; ++i) {
        lanes.emplace_back([pool] {
            for (unsigned round = 0; round < 20; ++round) {
                Fixture f(pool);
                f.train();
                assert(f.plan([](const std::atomic<bool>&) { return done(); }).scheduled);
                if (round % 2) {
                    until([&] { return f.stream.stats().warmed != 0; });
                    assert(f.stream.demand(f.fresh, done).source == CacheSource::hit);
                }
                // Destruction drains the lane even on the abrupt paths.
            }
        });
    }
}

} // namespace

int main() {
    latency();
    admission();
    cancellation();
    slow_and_failed();
    saturation();
    parallel_producers();
}
