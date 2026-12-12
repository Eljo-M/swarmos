// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "merge_claim_dst/claim_dag.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <array>
#include <random>
#include <stdexcept>
#include <thread>

namespace {
using namespace swarmos;
using Json = nlohmann::json;
using Names = std::vector<std::string>;

template<class Run>
void invalid(Run&& fn) {
    try {
        fn();
        assert(false);
    } catch (const std::invalid_argument&) {}
}

Evidence source(std::string id, std::string bytes = "abc") {
    return {std::move(id), "https://example.org/path", "2024-02-29T23:59:59Z",
            bytes, Evidence::digest(bytes), 0, bytes.size(), bytes};
}

void provenance() {
    auto e = source("utf8", "ab\xc3\xa9" "cd");
    e.byte_start = 2;
    e.byte_end = 4;
    e.quote = "\xc3\xa9";
    assert(e.sha256 == "6ca34a99658c4248ac47cf76daf18c9405dcf668934b412bb6dc9ad166973187");
    e.verify();
    const auto good = e;
    auto rejects = [&](const auto& change) {
        auto item = good;
        change(item);
        invalid([&] { item.verify(); });
    };
    // Correct digest and matching substring, but the byte range splits a scalar.
    rejects([](Evidence& item) { item.byte_start = 3; item.quote = "\xa9"; });
    rejects([](Evidence& item) { item.byte_end = 3; item.quote = "\xc3"; });
    rejects([](Evidence& item) { item.byte_end = 2; item.quote.clear(); });
    rejects([](Evidence& item) { item.byte_end = SIZE_MAX; });
    rejects([](Evidence& item) { item.byte_start = SIZE_MAX; });
    rejects([](Evidence& item) { item.sha256.front() = 'x'; });
    rejects([](Evidence& item) { item.source.front() = 'x'; });
    rejects([](Evidence& item) { item.quote = "e\xcc\x81"; });
    source("binary", std::string("a\0b\r\n", 5)).verify();
    source("max_scalar", "\xf4\x8f\xbf\xbf").verify();
    source("bmp", "\xed\x9f\xbf\xe0\xa0\x80").verify();
    for (const auto& bytes : {"", "\xc3", "\x80", "\xc0\x80", "\xfe", "\xe0\x9f\xbf",
                               "\xff", "\xf4\x90\x80\x80", "\xf5\x80\x80\x80",
                               "\xf0\x8f\x80\x80", "\xed\xa0\x80", "\xc3x"}) {
        invalid([&] { source("bad", bytes).verify(); });
    }
    for (const auto& bad : {"2023-02-29T00:00:00Z", "1900-02-29T23:59:59Z",
                             "2024-04-31T00:00:00Z", "2024-00-01T00:00:00Z",
                             "2024-02-28T24:00:00Z", "2024-02-28T00:60:00Z",
                             "2024-02-28T00:00:60Z", "2024/02/28T00:00:00Z",
                             "2024-02-28 00:00:00Z", "2024-02-28T00:00:00+00:00",
                             "2024-02-28T00:00:0ZZ", ""}) {
        rejects([&](Evidence& item) { item.fetch_timestamp = bad; });
    }
    e.fetch_timestamp = "2000-02-29T00:00:00Z";
    e.verify();
    for (const auto& bad : {"", "http://", "https:///empty", "file:///etc/hosts",
                             "http://:8080/", "http://x:y", "https://x:a:b", "http://[::1",
                             "https://[::1]x", "https://[::g]", "https://[v9.]",
                             "https://a#x#y", "http://user@/path", "http://u@x@a",
                             "http://example.org/\r", "http://e x.org", "https://a/%x",
                             "http://foo/%xz", "https://foo\\x"}) {
        rejects([&](Evidence& item) { item.source_url = bad; });
    }
    for (const auto& good_url : {"http://example.com", "https://user@ex:80/p%20x?x=y#f",
                                  "https://[::1]/", "http://[2001:db8::1]:80/x",
                                  "https://[v9.host]/", "http://127.0.0.1/path?x=?",
                                  "https://host/%f0%9f%98%81#section"}) {
        e.source_url = good_url;
        e.verify();
    }
    e.source_url = "https://a/" + std::string(4086, 'b');
    assert(e.source_url.size() == 4096);
    e.verify();
    e.source_url.push_back('x');
    invalid([&] { e.verify(); });
}

void graph_queries() {
    const ClaimDag g({source("e2"), source("e1")}, {
        {"c4", "join", {}, {"c2", "c3"}, {}},
        {"c3", "right", {"e2"}, {"c1"}, {"c4"}},
        {"c2", "left", {}, {"c1"}, {"c3"}},
        {"c1", "root", {"e1"}, {}, {"c2"}},
        {"c5", "separate", {"e2"}, {}, {"c1"}}
    });
    assert(g.evidence("e1").quote == "abc");
    assert(g.claim("c4").text == "join");
    assert(g.topological_order() == Names({"c1", "c5", "c3", "c2", "c4"}));
    assert(g.trace("c4") == Names({"e2", "e1"}));
    assert(g.trace("c2") == Names({"e1"}));
    assert(g.trace("c5") == Names({"e2"}));
    const auto live = g.evaluate();
    assert(live.invalidated.empty() && live.mus == Names({"c3", "c4"}));
    assert(g.evaluate(Names{"c4"}).mus == Names({"c2", "c3"}));
    assert(g.evaluate(Names{"c2", "c3"}).mus == Names({"c5", "c1"}));
    const auto dead = g.evaluate(Names{"e1"});
    assert(dead.mus.empty());
    assert(dead.invalidated == Names({"e1", "c1", "c3", "c2", "c4"}));
    assert(g.explain("c4", Names{"e1"}) == Names({"e1", "c1", "c3", "c4"}));
    assert(g.explain("c4", Names{"e1", "c2"}) == Names({"c2", "c4"}));
    assert(g.explain("c5", Names{"e1"}).empty());
    assert(g.explain("c4", Names{"c4"}) == Names({"c4"}));
    assert(g.explain("e1", Names{"e1"}) == Names({"e1"}));
    assert(g.evaluate(Names{"c3", "e2"}).invalidated == Names({"c3", "e2", "c4", "c5"}));
    invalid([&] { (void)g.evaluate(Names{"e1", "e1"}); });
    invalid([&] { (void)g.evaluate(Names{"unknown"}); });
    invalid([&] { (void)g.evidence("c4"); });
    invalid([&] { (void)g.claim("e1"); });
    invalid([&] { (void)g.trace("e1"); });
    invalid([&] { (void)g.explain("missing", {}); });
    std::vector<std::jthread> readers;
    for (unsigned i = 0; i < 4; ++i) {
        readers.emplace_back([&] {
            for (unsigned j = 0; j < 250; ++j) {
                assert(g.evaluate() == live && g.evaluate(Names{"e1"}) == dead);
            }
        });
    }
}

void rejected_graphs() {
    const std::vector<Evidence> evidence{source("e")};
    const Claim c{"a", "assertion", {"e"}, {}, {}};
    invalid([&] { ClaimDag g({}, {c}); });
    invalid([&] { ClaimDag g(evidence, {}); });
    invalid([&] { ClaimDag g({source("e"), source("e")}, {c}); });
    invalid([&] { ClaimDag g(evidence, {c, c}); });
    invalid([&] {
        ClaimDag g(evidence, {c, {"b", "f", {"e"}, {"d"}, {}},
                              {"d", "t", {"e"}, {"b"}, {}}});
    });
    for (const Claim& broken : std::vector<Claim>{
        {"e", "collision", {"e"}, {}, {}},
        {"-id", "bad", {"e"}, {}, {}},
        {"b", "", {"e"}, {}, {}},
        {"b", "unsupported", {}, {}, {}},
        {"b", "bad", {"a"}, {}, {}},
        {"b", "bad", {"e", "e"}, {}, {}},
        {"b", "bad", {"missing"}, {}, {}},
        {"b", "bad", {"e"}, {"a", "a"}, {}},
        {"b", "bad", {"e"}, {"e"}, {}},
        {"b", "bad", {"e"}, {"missing"}, {}},
        {"b", "bad", {"e"}, {"b"}, {}},
        {"b", "bad", {"e"}, {}, {"missing"}},
        {"b", "bad", {"e"}, {}, {"e"}},
        {"b", "bad", {"e"}, {}, {"a", "a"}},
        {"b", "bad", {"e"}, {}, {"b"}},
        {"b", "\xed\xa0\x80", {"e"}, {}, {}}
    }) invalid([&] { ClaimDag g(evidence, {c, broken}); });
    Claim valid = c;
    valid.id.assign(128, 'a');
    valid.text.assign(65535, 'a');
    valid.text.append("\xf0\x90\x80\x80");
    ClaimDag g(evidence, {valid});
    assert(g.claim(valid.id).text == valid.text);
    valid.text.push_back('b');
    invalid([&] { ClaimDag bad(evidence, {valid}); });
    valid.text = "x";
    valid.id.push_back('a');
    invalid([&] { ClaimDag bad(evidence, {valid}); });
}

void wire() {
    const auto good = Json::parse(R"({
        "evidence":[{"id":"e1","source_url":"https://example.org/utf8",
            "fetch_timestamp":"2026-02-23T22:01:30Z","source":"ab\u00e9cd",
            "sha256":"6ca34a99658c4248ac47cf76daf18c9405dcf668934b412bb6dc9ad166973187",
            "byte_start":2,"byte_end":4,"quote":"\u00e9"}],
        "claims":[{"id":"c1","text":"First","evidence":["e1"],"requires":[],
                   "contradicts":[]},{"id":"c2","text":"Second","evidence":[],
                   "requires":["c1"],"contradicts":["c1"]}],
        "invalidated":["e1"]})");
    assert(evaluate_claims(good) == Json::parse(R"({"invalidated":["e1","c1","c2"],"mus":[]})"));
    auto all = good;
    all["invalidated"] = Json::array();
    assert(evaluate_claims(all) == Json::parse(R"({"invalidated":[],"mus":["c2","c1"]})"));
    for (const auto& key : {"claims", "evidence", "invalidated"}) {
        auto changed = good;
        changed.erase(key);
        invalid([&] { (void)evaluate_claims(changed); });
        changed[key] = nullptr;
        invalid([&] { (void)evaluate_claims(changed); });
    }
    for (const auto& [pointer, replacement] : std::vector<std::pair<std::string, Json>>{
        {"/unexpected", true}, {"/claims", Json::array()}, {"/evidence", 1},
        {"/claims/0/extra", "x"}, {"/claims/0/id", nullptr}, {"/claims/0/evidence", false},
        {"/claims/0/evidence/0", 2}, {"/claims/1/requires", Json::array()},
        {"/claims/0/requires", Names{"c2"}}, {"/claims/1/contradicts", Names{"c1", "c1"}},
        {"/evidence/0/byte_start", -1}, {"/evidence/0/byte_start", 2.5},
        {"/evidence/0/byte_start", "2"}, {"/evidence/0/byte_end", UINT64_MAX},
        {"/evidence/0/byte_end", 0}, {"/evidence/0/fetch_timestamp", "2026-13-23T22:01:30Z"},
        {"/evidence/0/source_url", "file:///tmp/private"}, {"/evidence/0/sha256", "F"},
        {"/invalidated", Names{"absent"}}, {"/invalidated", Names{"c1", "c1"}}
    }) {
        auto changed = good;
        changed[Json::json_pointer(pointer)] = replacement;
        invalid([&] { (void)evaluate_claims(changed); });
    }
}

std::string node(std::size_t i) {
    auto id = std::to_string(i);
    id.insert(id.begin(), 'c');
    return id;
}

void depth_limit() {
    constexpr std::size_t count = 4096;
    std::vector<Claim> chain;
    for (std::size_t i = 0; i < count; ++i) {
        Claim next{node(i), "chain", {}, {}, {}};
        if (i == 0) next.evidence.push_back("e");
        else next.dependencies.push_back(node(i - 1));
        chain.push_back(std::move(next));
    }
    std::reverse(chain.begin(), chain.end());
    const ClaimDag dag({source("e")}, chain);
    const auto closure = dag.evaluate(Names{"e"});
    assert(closure.invalidated.size() == count + 1);
    assert(closure.invalidated == dag.explain(node(count - 1), Names{"e"}));
    assert(dag.trace(node(count - 1)) == Names{"e"});
    chain.push_back({node(count), "overflow", {"e"}, {}, {}});
    invalid([&] { ClaimDag bad({source("e")}, chain); });
}

// Compare multi-source propagation against the least fixed point of a
// deliberately independent repeated scan over randomized support edges.
void property_test() {
    constexpr std::size_t count = 40;
    for (unsigned seed = 0; seed < 128; ++seed) {
        std::mt19937 rng(seed);
        std::array<std::array<bool, count>, count> supports{}, conflicts{};
        std::array<bool, count> marked{};
        std::vector<Claim> claims;
        Names seeds;
        for (std::size_t i = 0; i < count; ++i) {
            auto& c = claims.emplace_back(Claim{node(i), "fact", {"e"}, {}, {}});
            if (rng() % 7 == 0) {
                seeds.push_back(c.id);
                marked[i] = true;
            }
            for (std::size_t j = 0; j < count; ++j) {
                if (j < i && rng() % 8 == 0) {
                    supports[i][j] = true;
                    c.dependencies.push_back(node(j));
                }
                if (i != j && rng() % 10 == 0) {
                    conflicts[i][j] = true;
                    c.contradicts.push_back(node(j));
                }
            }
        }
        std::shuffle(claims.begin(), claims.end(), rng);
        const ClaimDag graph({source("e")}, claims);
        bool changed;
        do {
            changed = false;
            for (std::size_t i = count; i-- > 0;) {
                for (std::size_t j = 0; j < i; ++j) {
                    if (!marked[i] && marked[j] && supports[i][j]) {
                        marked[i] = true;
                        changed = true;
                    }
                }
            }
        } while (changed);
        const auto result = graph.evaluate(seeds);
        assert(result.invalidated.size() ==
               static_cast<std::size_t>(std::count(marked.begin(), marked.end(), true)));
        bool inconsistent = false;
        for (std::size_t i = 0; i < count; ++i) {
            const auto& dead = result.invalidated;
            assert((std::find(dead.begin(), dead.end(), node(i)) != dead.end()) == marked[i]);
            for (std::size_t j = 0; j < count; ++j) {
                inconsistent |= conflicts[i][j] && !marked[i] && !marked[j];
            }
        }
        assert(result.mus.size() == (inconsistent ? 2 : 0));
        if (inconsistent) {
            const auto a = std::stoul(result.mus[0].substr(1));
            const auto b = std::stoul(result.mus[1].substr(1));
            assert(!marked.at(a) && !marked.at(b) && conflicts.at(a).at(b));
        }
    }
}
} // namespace

int main() {
    provenance();
    graph_queries();
    rejected_graphs();
    wire();
    depth_limit();
    property_test();
}
