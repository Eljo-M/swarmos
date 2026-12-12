// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "core/tool_dispatch.hpp"
#include "memory/egress_guard.hpp"
#include <array>

using namespace swarmos;

int main() {
    const Label clean("scout", Integrity::trusted, Confidentiality::public_);
    const Label secret("scout", Integrity::trusted, Confidentiality::secret);
    const Label tainted("scout", Integrity::untrusted, Confidentiality::public_);
    const Label foreign("observer", Integrity::trusted, Confidentiality::public_);
    const std::string root(64, 'a'), env(64, 'b');
    unsigned evaluated = 0;
    unsigned written = 0;
    const auto read = [&](std::string_view args) {
        ++evaluated;
        return ToolOutput{0, Labeled(std::string(args), clean)};
    };
    const auto write = [&](std::string_view args) {
        ++written;
        return ToolOutput{0, Labeled(std::string(args), clean)};
    };
    const auto rules = PolicyVm::compile({{PolicyKind::tool, 7, 1, 100},
                                          {PolicyKind::tool, 8, 2, 100},
                                          {PolicyKind::tool, 9, 1, 10}});
    ToolDispatch dispatch("scout", 42, root, env, {
        {7, "lookup.v1", true, 15, read},
        {8, "write.v1", false, 15, write},
        {9, "expensive.v1", true, 15, read}
    }, rules);
    ToolCache cache;
    Speculator history("scout", root, env);
    const auto demand = [&](std::uint32_t operation, const Label& control) {
        return ToolDispatch::Input{operation, Labeled(std::string(R"({"b":2, "a":1})"), clean), control};
    };
    const PolicyGrant grant{42, 3, 0, 100};
    const PolicyGrant empty{42, 0, 0, 100};
    const PolicyGrant other{43, 3, 0, 100};
    const auto first = dispatch.execute(demand(7, clean), grant, 10, cache, &history);
    assert(first && first->source == CacheSource::computed);
    assert(first->output.payload.value() == R"({"a":1,"b":2})");
    assert(first->output.payload.label() == tainted);
    assert(!dispatch.execute(demand(7, clean), empty, 11, cache));
    assert(!dispatch.execute(demand(7, clean), grant, 100, cache));
    assert(!dispatch.execute(demand(7, clean), other, 11, cache));
    assert(!dispatch.execute(demand(7, foreign), grant, 11, cache));
    assert(!dispatch.execute(demand(9, clean), grant, 11, cache));
    assert(!dispatch.execute(demand(999, clean), grant, 11, cache));
    assert(cache.stats().hits == 0 && evaluated == 1);
    const auto scoped = dispatch.execute(demand(7, secret), grant, 12, cache);
    assert(scoped && scoped->output.payload.label() == secret.join(tainted));
    assert(evaluated == 2);
    const auto cached = dispatch.execute(demand(7, clean), grant, 13, cache, &history);
    assert(cached && cached->source == CacheSource::hit && cached->output == first->output);
    const EgressGuard outbound(Capability("scout", {"api.example.org"}));
    assert(!outbound.evaluate("api.example.org", std::array{cached->output.payload.label()}).allowed);
    for (const auto& bad : {secret, tainted, foreign}) {
        assert(!dispatch.execute(demand(8, bad), grant, 14, cache));
    }
    assert(written == 0);
    for (int i = 0; i < 2; ++i) {
        auto direct = dispatch.execute(demand(8, clean), grant, 15, cache);
        assert(direct && direct->source == CacheSource::bypass);
    }
    assert(written == 2);
    for (int i = 0; i < 12; ++i) {
        assert(dispatch.execute(demand(7, clean), grant, 16, cache, &history));
    }
    cache.clear();
    const std::array catalog{demand(7, clean), demand(8, clean)};
    assert(dispatch.warm(catalog, empty, 17, cache, history, 30).attempted == 0);
    assert(written == 2 && evaluated == 2);
    assert(dispatch.execute(demand(7, clean), grant, 18, cache, &history));
    cache.clear();
    auto report = dispatch.warm(catalog, grant, 19, cache, history, 30);
    assert(report.warmed == 1 && report.spent == 15);
    assert(written == 2 && evaluated == 4);
    assert(dispatch.execute(demand(7, clean), grant, 20, cache, &history)->source == CacheSource::hit);
    assert(history.stats().useful == 1);
}
