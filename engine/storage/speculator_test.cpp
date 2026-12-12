// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/speculator.hpp"

#include <array>
#include <limits>
#include <stdexcept>
#include <utility>

namespace {
using namespace swarmos;
using Candidate = Speculator::Candidate;
const std::string root(64, 'a');
const std::string env(64, 'b');
const Label public_input("scout", Integrity::trusted, Confidentiality::public_);

ToolCall call(std::string tool, std::string args = "{}") {
    return {std::move(tool), std::move(args), root, env, public_input, true};
}

ToolOutput output(int code = 0) {
    return {code, Labeled<std::string>("result", public_input)};
}

template<class Error, class Function>
void throws(Function action) {
    try {
        action();
        assert(false);
    } catch (const Error&) {}
}

void train(Speculator& model, std::string target = "rank", unsigned repeats = 6) {
    for (unsigned i = 0; i < repeats; ++i) {
        model.observe(call("read"));
        model.observe(call(target));
        model.finish();
    }
}

void learned_context() {
    Speculator model("scout", root, env);
    assert(model.predict().empty());
    for (unsigned i = 0; i < 20; ++i) {
        model.observe(call(i % 2 ? "source" : "claim"));
        model.observe(call("read"));
        model.observe(call(i % 2 ? "index" : "verify"));
        model.finish();
    }
    model.observe(call("read"));
    assert(model.predict().empty());
    model.finish();
    for (const auto& start : {"source", "claim"}) {
        model.observe(call(start));
        model.observe(call("read"));
        auto predictions = model.predict();
        assert(predictions.size() == 1 && predictions.front().order == 2);
        assert(predictions.front().confidence == 1 && predictions.front().support > 4);
        assert(predictions.front().tool_id == (std::string(start) == "source" ? "index" : "verify"));
        model.finish();
    }
    train(model, "rank", 150);
    model.observe(call("source"));
    model.observe(call("read"));
    // The old second-order row lost support. Back off to the newer pattern.
    auto guesses = model.predict();
    assert(guesses.size() == 1 && guesses[0].order == 1 && guesses[0].tool_id == "rank");
}

void real_hit() {
    Speculator model("scout", root, env);
    ToolCache cache;
    unsigned runs = 0;
    auto compute = [&] { ++runs; return output(); };
    std::array catalog{Candidate{call("rank", R"({"x":3,"y":1})"), 7, compute}};
    train(model);
    model.observe(call("read"));
    assert(!model.prewarm(cache, catalog, 0).attempted);
    auto report = model.prewarm(cache, catalog, 7);
    assert(report.attempted == 1 && report.warmed == 1 && report.spent == 7);
    assert(!model.prewarm(cache, catalog, 7).attempted && runs == 1);
    assert(model.stats().pending == 1 && model.stats().observations == 13);
    auto demand = call("rank", R"({ "y" : 1, "x" : 3 })");
    auto reply = cache.execute(demand, compute);
    assert(reply.source == CacheSource::hit && runs == 1);
    assert(reply.output.payload.label().integrity() == Integrity::untrusted);
    model.observe(demand, reply.source == CacheSource::hit);
    assert(model.stats().useful == 1 && model.stats().useful_cost == 7);
    model.finish();
    model.observe(call("read"));
    report = model.prewarm(cache, catalog, 7);
    assert(report.resident == 1 && report.spent == 0 && runs == 1);
    model.finish();
    cache.clear();
    model.observe(call("read"));
    assert(model.prewarm(cache, catalog, 7).warmed == 1);
    // An unrelated hit must not receive credit for the prediction.
    model.observe(call("rank", R"({"x":30,"y":1})"), true);
    assert(model.stats().wasted == 1 && model.stats().wasted_cost == 7);
}

void scope_and_authority() {
    Speculator model("scout", root, env);
    train(model);
    unsigned runs = 0;
    ToolCache cache;
    auto execute = [&] { ++runs; return output(); };
    auto deny = [&](ToolCall other) {
        model.observe(call("read"));
        std::array catalog{Candidate{other, 1, execute}};
        assert(model.prewarm(cache, catalog, 1).skipped == 1);
        const auto count = model.stats().observations;
        model.observe(other);
        assert(model.stats().observations == count);
        assert(model.predict().empty());
    };
    auto impure = call("rank");
    impure.pure = false;
    deny(impure);
    auto foreign = call("rank");
    foreign.workspace_merkle_root = std::string(64, '3');
    deny(foreign);
    foreign = call("rank");
    foreign.env_hash = std::string(64, '3');
    deny(foreign);
    for (const auto& label : {Label("writer", Integrity::trusted, Confidentiality::public_),
                             Label("scout", Integrity::trusted, Confidentiality::secret),
                             Label("scout", Integrity::trusted, Confidentiality::internal),
                             Label("scout", Integrity::untrusted, Confidentiality::public_)}) {
        auto request = call("rank");
        request.label = label;
        deny(request);
    }
    auto attempt = [&](const std::vector<Candidate>& entries) {
        model.observe(call("read"));
        assert(model.prewarm(cache, entries, 3).skipped == 1);
        model.finish();
    };
    attempt({{call("rank"), 4, execute}});
    attempt({{call("rank"), 0, execute}});
    attempt({{call("rank"), 1, {}}});
    attempt({{call("rank"), 1, execute}, {call("rank"), 2, execute}});
    attempt({{call("rank", "invalid"), 1, execute}});
    assert(runs == 0 && cache.stats().entries == 0);
    throws<std::invalid_argument>([&] { model.observe(call("bad", "[]")); });
}

void failed_attempts() {
    for (int mode : {0, 1, 2}) {
        Speculator model("scout", root, env);
        train(model);
        ToolCache cache;
        model.observe(call("read"));
        std::array catalog{Candidate{call("rank"), 8, [&]() -> ToolOutput {
            if (mode == 0) throw std::runtime_error("computation failed");
            if (mode == 1) model.observe(call("recursive"));
            return output(1);
        }}};
        auto report = model.prewarm(cache, catalog, 8);
        assert(report.failed == 1 && report.spent == 8 && !report.warmed);
        assert(!cache.lookup(call("rank")) && model.stats().wasted_cost == 8);
        assert(model.predict().empty());
        model.finish();
        train(model, "rank", 100);
        model.observe(call("read"));
        assert(!model.predict().empty());
    }
}

void limits() {
    Speculator::Config config;
    config.min_confidence = 0.25;
    config.max_attempts = 1;
    config.order = 1;
    config.contexts = 3;
    Speculator model("scout", root, env, config);
    ToolCache cache;
    train(model, "first");
    train(model, "second");
    model.observe(call("read"));
    const auto guesses = model.predict();
    assert(guesses.size() == 2 && guesses[0].tool_id == "second");
    const auto compute = [] { return output(); };
    std::array entries{Candidate{call("first"), 1, compute}, Candidate{call("second"), 1, compute}};
    const auto report = model.prewarm(cache, entries, 2);
    assert(report.warmed == 1 && report.spent == 1 && report.skipped == 1);
    assert(cache.lookup(call("second")) && !cache.lookup(call("first")));
    model.finish();
    assert(model.stats().wasted == 1 && !model.stats().pending);
    for (int i = 0; i < 100; ++i) model.observe(call("new_" + std::to_string(i)));
    assert(model.stats().contexts == config.contexts);
    model.observe(call("read"));
    assert(model.predict().empty());

    config.successors = 1;
    Speculator restricted("scout", root, env, config);
    for (unsigned i = 0; i < 24; ++i) train(restricted, "item" + std::to_string(i), 1);
    restricted.observe(call("read"));
    assert(restricted.predict().empty());
    config.half_life = std::numeric_limits<double>::quiet_NaN();
    throws<std::invalid_argument>([&] { Speculator bad("scout", root, env, config); });
    throws<std::invalid_argument>([&] { Speculator bad("scout", "bad", env); });
}
} // namespace

int main() {
    learned_context();
    real_hit();
    scope_and_authority();
    failed_attempts();
    limits();
}
