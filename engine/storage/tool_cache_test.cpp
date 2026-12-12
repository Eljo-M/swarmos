// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "storage/tool_cache.hpp"

#include <atomic>
#include <chrono>
#include <future>
#include <stdexcept>
#include <thread>
#include <vector>

namespace {
using namespace swarmos;
using namespace std::chrono_literals;

Label plain() { return {"alice", Integrity::trusted, Confidentiality::public_}; }

ToolCall request() {
    return {"query", "{}", std::string(64, 'a'), std::string(64, 'b'), plain(), true};
}

ToolOutput response(std::string content = "result", Label label = plain(), int code = 0) {
    return {code, {std::move(content), std::move(label)}};
}

template<class Exception, class Fn>
void expect(Fn fn) {
    try {
        fn();
        assert(false);
    } catch (const Exception&) {}
}

void identity() {
    const auto call = request();
    const auto key = ToolCache::digest(call);
    assert(key == "dad52dcfadc39dc6046d94b453e9409ebe463ddb95af38e7e999e0cb0bea1116");
    for (int index = 0; index < 4; ++index) {
        auto altered = call;
        switch (index) {
            case 0: altered.tool_id += "@v2"; break;
            case 1: altered.args_json = R"({"x":1})"; break;
            case 2: altered.workspace_merkle_root[0] = '1'; break;
            case 3: altered.env_hash[0] = '1'; break;
        }
        assert(ToolCache::digest(altered) != key);
    }
    auto first = call, second = call;
    first.args_json = R"({"b":{"x":1},"a":[1,2.20]})";
    second.args_json = R"( { "a" : [1,22e-1], "b":{"\u0078": 1} })";
    assert(ToolCache::digest(first) == ToolCache::digest(second));
    second.args_json = R"({"b":{"x":1},"a":[2.20,1]})";
    assert(ToolCache::digest(first) != ToolCache::digest(second));
    first.args_json = R"({"n":9007199254740992.0})";
    second.args_json = R"({"n":9007199254740993.0})";
    assert(ToolCache::digest(first) != ToolCache::digest(second));
    for (int index = 0; index < 5; ++index) {
        auto invalid = call;
        switch (index) {
            case 0: invalid.tool_id.clear(); break;
            case 1: invalid.args_json = R"({"x":1,"x":2})"; break;
            case 2: invalid.workspace_merkle_root.pop_back(); break;
            case 3: invalid.env_hash[0] = 'G'; break;
            case 4: invalid.tool_id.push_back('\0'); break;
        }
        expect<std::invalid_argument>([&] { (void)ToolCache::digest(invalid); });
    }
}

void provenance() {
    const Label sensitive("alice", Integrity::trusted, Confidentiality::secret);
    const Label stranger("bob", Integrity::trusted, Confidentiality::public_);
    const Label indirect("alice", Integrity::untrusted, Confidentiality::public_);
    ToolCache cache;
    const auto call = request();
    const auto secret = cache.execute(call, [&] { return response("private", sensitive); });
    assert(secret.source == CacheSource::computed);
    const auto replay = cache.execute(call, [] { return response("unexpected"); });
    assert(replay.source == CacheSource::hit && replay.output == secret.output);
    assert(replay.output.payload.label().integrity() == Integrity::untrusted);
    assert(replay.output.payload.label().confidentiality() == Confidentiality::secret);
    for (const auto& different : {stranger, sensitive, indirect}) {
        auto scoped = call;
        scoped.label = different;
        assert(ToolCache::digest(scoped) == ToolCache::digest(call));
        assert(!cache.lookup(scoped));
        auto result = cache.execute(scoped, [&] {
            return response("local", different.owned_by("bob") ? stranger : plain());
        });
        assert(result.source == CacheSource::computed);
        assert(different.flows_to(result.output.payload.label()));
        assert(cache.lookup(scoped)->payload.value() == "local");
    }
    auto mixed = call;
    mixed.label = plain().join(stranger);
    auto cross = cache.execute(mixed, [] { return response("mixed"); });
    assert(cross.source == CacheSource::bypass && !cache.lookup(mixed));
    assert(cross.output.payload.label().principals().size() == 2);
    auto foreign = call;
    foreign.tool_id = "external";
    auto result = cache.execute(foreign, [&] { return response("other", stranger); });
    assert(result.output.payload.label().principals().size() == 2);
    assert(!cache.lookup(foreign));
    auto impure = call;
    impure.pure = false;
    int writes = 0;
    for (int i = 0; i < 2; ++i)
        assert(cache.execute(impure, [&] { ++writes; return response(); }).source == CacheSource::bypass);
    assert(!cache.lookup(impure) && writes == 2);
    assert(cache.stats().bypasses == 3 && cache.stats().rejected == 1);
}

void limits() {
    expect<std::invalid_argument>([] { ToolCache invalid(0); });
    expect<std::invalid_argument>([] { ToolCache invalid(1, 0); });
    expect<std::invalid_argument>([] { ToolCache invalid(1, 2, 0); });
    ToolCache cache(2, 1024);
    auto a = request(), b = a, c = a;
    b.tool_id = "second";
    c.tool_id = "third";
    auto run = [] { return response(std::string("a\0b", 3)); };
    (void)cache.execute(a, run);
    (void)cache.execute(b, run);
    assert(cache.lookup(a)->payload.value().size() == 3);
    (void)cache.execute(c, run);
    assert(cache.lookup(a) && !cache.lookup(b) && cache.lookup(c));
    assert(cache.stats().evictions == 1 && cache.stats().entries == 2);
    const auto small = cache.stats().bytes;
    (void)cache.execute(b, [] { return response(std::string(1024, 'b')); });
    assert(!cache.lookup(b) && cache.stats().bytes == small);
    (void)cache.execute(b, [] { return response(std::string(800, 'a')); });
    assert(cache.stats().bytes <= 1024 && cache.stats().entries == 1);
    assert(cache.stats().evictions == 3);
    cache.clear();
    assert(!cache.lookup(b) && !cache.stats().entries && !cache.stats().bytes);
    (void)cache.execute(c, [] { return response("error", plain(), 9); });
    assert(!cache.lookup(c));
    expect<std::invalid_argument>([&] { (void)cache.execute(c, {}); });
    expect<std::logic_error>([&] {
        (void)cache.execute(a, [&] { return cache.execute(a, run).output; });
    });
    assert(cache.stats().flights == 0 && cache.stats().errors == 1);
    assert(cache.execute(a, run).source == CacheSource::computed);
}

void concurrent(bool fail) {
    constexpr unsigned participants = 12;
    const auto call = request();
    ToolCache cache;
    std::atomic<unsigned> computes{};
    std::promise<void> release;
    const auto ready = release.get_future().share();
    std::vector<std::future<CacheReply>> tasks;
    for (unsigned i = 0; i < participants; ++i) {
        tasks.emplace_back(std::async(std::launch::async, [&] {
            return cache.execute(call, [&] {
                ++computes;
                ready.wait();
                if (fail) throw std::runtime_error("tool failure");
                return response();
            });
        }));
    }
    const auto deadline = std::chrono::steady_clock::now() + 10s;
    while (cache.stats().joins < participants - 1 && std::chrono::steady_clock::now() < deadline)
        std::this_thread::yield();
    release.set_value();
    unsigned leaders = 0;
    for (auto& task : tasks) {
        if (fail) {
            expect<std::runtime_error>([&] { (void)task.get(); });
        } else {
            const auto answer = task.get();
            if (answer.source == CacheSource::computed) ++leaders;
            else assert(answer.source == CacheSource::joined);
            assert(answer.output.payload.value() == "result");
        }
    }
    assert(computes == 1 && leaders == (fail ? 0u : 1u));
    const auto stats = cache.stats();
    assert(stats.flights == 0 && stats.misses == 1 && stats.joins == participants - 1);
    assert(stats.errors == (fail ? 1u : 0u));
    assert(cache.lookup(call).has_value() == !fail);
    if (fail) assert(cache.execute(call, [] { return response(); }).source == CacheSource::computed);
}

void invalidation() {
    ToolCache cache(8, 4096, 1);
    const auto call = request();
    std::promise<void> started, resume;
    auto task = std::async(std::launch::async, [&] {
        return cache.execute(call, [&] {
            started.set_value();
            resume.get_future().wait();
            return response("previous");
        });
    });
    started.get_future().wait();
    cache.clear();
    assert(cache.stats().flights == 1);
    expect<std::length_error>([&] { (void)cache.execute(call, [] { return response(); }); });
    resume.set_value();
    assert(task.get().output.payload.value() == "previous");
    assert(!cache.lookup(call) && !cache.stats().flights);
    auto result = cache.execute(call, [] { return response("fresh"); });
    assert(result.source == CacheSource::computed && result.output.payload.value() == "fresh");
}
} // namespace

int main() {
    identity();
    provenance();
    limits();
    concurrent(false);
    concurrent(true);
    invalidation();
}
