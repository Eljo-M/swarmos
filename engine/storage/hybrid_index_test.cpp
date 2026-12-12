// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/hybrid_index.hpp"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <iostream>
#include <limits>
#include <random>
#include <stdexcept>
#include <thread>

namespace {
using Index = swarmos::HybridIndex;
using Kind = Index::Kind;
using Hit = Index::Hit;
using Vec = std::vector<float>;

template<class F>
void invalid(F action) {
    try {
        action();
    } catch (const std::invalid_argument&) {
        return;
    }
    assert(false);
}

void validation() {
    invalid([] { Index index(0); });
    invalid([] { Index index(Index::Config{4, 1}); });
    invalid([] { Index index(Index::Config{4, 4, 3}); });
    Index index(2);
    assert(index.search("missing", {}, 3).empty());
    index.upsert({0, "preserve", {1, 2}});
    const auto before = index.stats();
    for (const Vec& bad : std::array<Vec, 5>{
        Vec{}, Vec{1}, Vec{0, 0}, Vec{1, std::numeric_limits<float>::infinity()},
        Vec{std::numeric_limits<float>::quiet_NaN(), 1}}) {
        invalid([&] { index.upsert({0, "invalid", bad}); });
        if (!bad.empty()) {
            invalid([&] { (void)index.search("", bad, 1); });
        }
        assert(index.stats() == before);
        assert(index.get(0)->text == "preserve");
    }
    assert(index.search("  !", {}, 1).empty());
    assert(index.search("preserve", {}, 0).empty());
    Index::Options bad;
    bad.vector_weight = std::numeric_limits<double>::quiet_NaN();
    invalid([&] { (void)index.search("", {}, 2, bad); });
    bad = {};
    bad.since = 9;
    bad.through = 8;
    invalid([&] { (void)index.search("", {}, 2, bad); });
    const float huge = std::numeric_limits<float>::max();
    const float tiny = std::numeric_limits<float>::denorm_min();
    index.upsert({9, "", {huge, -huge}});
    assert(index.search("", Vec{tiny, -tiny}, 1).front().id == 9);
}

void lexical_and_fusion() {
    Index index(2);
    index.upsert({10, "ALPHA, alpha. beta", {0, 1}, Kind::episodic, 10});
    index.upsert({20, "alpha", {1, 1}, Kind::semantic, 20});
    index.upsert({30, "zeta eta", {2, 0}, Kind::episodic, 30});
    auto lexical = index.search("Alpha", {}, 20);
    assert(lexical == index.search("alpha ALPHA", {}, 20));
    assert(lexical.size() == 2);
    for (const auto& hit : lexical) {
        const double df = 2;
        const double tf = hit.id == 10 ? 2 : 1;
        const double length = hit.id == 10 ? 3 : 1;
        const double expected = std::log(4.0 / (df + 0.5)) * (tf * 2.2) /
            (tf + 1.2 * (0.25 + 0.75 * length / 2));
        assert(std::abs(hit.bm25 - expected) < 1e-14);
        assert(!hit.vector_rank && hit.lexical_rank);
    }
    const Vec x{1, 0};
    const auto dense = index.search("", x, 3);
    assert(dense.size() == 3);
    assert(dense[0].id == 30 && dense[1].id == 20 && dense[2].id == 10);
    assert(std::abs(dense[1].cosine - std::sqrt(0.5)) < 1e-14);
    Index::Options opts;
    opts.vector_weight = 0;
    assert(index.search("alpha", x, 3, opts) == lexical);
    opts.vector_weight = 1;
    assert(index.search("alpha", x, 3, opts) == dense);
    opts.vector_weight = 0.7;
    opts.rank_offset = 12;
    const auto combined = index.search("alpha", x, 3, opts);
    assert(combined == index.exact("alpha", x, 3, opts));
    assert(combined.size() == 3 && combined.front().id == 20);
    for (const auto& hit : combined) {
        const auto expected = 0.7 / (12 + hit.vector_rank) +
            (hit.lexical_rank ? 0.3 / (12 + hit.lexical_rank) : 0);
        assert(std::abs(hit.score - expected) < 1e-14);
    }
    opts.kind = Kind::episodic;
    opts.since = 10;
    opts.through = 29;
    auto filtered = index.search("alpha", x, 20, opts);
    assert(filtered.size() == 1 && filtered.front().id == 10);
    opts.through = 30;
    assert(index.search("", x, 5, opts).size() == 2);
    assert(index.stats().vocabulary == 4 && index.stats().tokens == 6);
    index.upsert({10, "gamma", {-1, 0}});
    assert(index.search("beta", {}, 5).empty());
    assert(index.search("gamma", {}, 5).front().id == 10);
    assert(index.erase(20) && !index.erase(20));
    assert(!index.get(20));
    const auto before = index.exact("gamma", x, 5);
    assert(index.stats().deleted_nodes == 2);
    index.compact();
    assert(index.stats().deleted_nodes == 0);
    assert(index.stats().tokens == 3 && index.stats().live_documents == 2);
    assert(index.search("gamma", x, 5) == before);
    assert(index.erase(10) && index.erase(30));
    index.compact();
    assert(index.stats() == Index::Stats{});
}

void equal_vectors() {
    Index index(Index::Config{2, 3, 16});
    const Vec embedding{1, 0};
    for (std::size_t i = 0; i < 100; ++i) {
        index.upsert({i, "", embedding});
    }
    const auto all = index.search("", embedding, 100);
    assert(all == index.exact("", embedding, 100));
    assert(all.size() == 100 && all.back().id == 99);
    for (std::size_t i = 0; i < 99; ++i) {
        assert(index.erase(i));
    }
    for (std::size_t i = 0; i < 50; ++i) {
        index.upsert({99, "replacement", embedding});
    }
    assert(index.search("", embedding, 1).at(0).id == 99);
    assert(index.stats().peak_degree <= 6);
    index.compact();
    assert(index.stats().live_documents == 1);
}

Vec generate(std::mt19937& rng) {
    Vec result(16);
    for (float& f : result) {
        f = static_cast<float>(rng() % 20001) - 10000.0f;
    }
    return result;
}

void recall() {
    Index index(16);
    std::mt19937 rng(12719);
    constexpr std::size_t size = 1024;
    constexpr std::size_t k = 10;
    constexpr std::size_t queries = 100;
    for (std::size_t i = 0; i < size; ++i) {
        const auto text = "row " + std::to_string(i % 11);
        index.upsert({i, text, generate(rng), i % 2 ? Kind::episodic : Kind::semantic, i});
    }
    const auto structure = index.stats();
    assert(structure.layers > 1 && structure.directed_edges > size);
    assert(structure.peak_degree <= 24);
    std::size_t found = 0;
    std::vector<std::vector<Hit>> traces;
    const auto restart = rng;
    Index::Options opts;
    opts.ef_search = 40;
    opts.visit_cap = 512;
    for (std::size_t i = 0; i < queries; ++i) {
        auto query = generate(rng);
        const auto truth = index.exact("", query, k);
        const auto approx = index.search("", query, k, opts);
        assert(truth.size() == k && approx.size() == k);
        for (const auto& hit : approx) {
            found += std::any_of(truth.begin(), truth.end(),
                [&](const Hit& candidate) { return candidate.id == hit.id; });
        }
        traces.push_back(index.search("row 1", query, k, opts));
    }
    std::cout << "HNSW recall@" << k << " = " << found << "/" << queries * k
              << ", corpus=" << size << ", dimensions=16, max_visits=" << opts.visit_cap << '\n';
    assert(found >= queries * k * 9 / 10);
    index.compact();
    assert(structure == index.stats());
    rng = restart;
    for (const auto& trace : traces) {
        assert(trace == index.search("row 1", generate(rng), k, opts));
    }
    opts.visit_cap = 3;
    assert(index.search("", generate(rng), k, opts).size() <= 3);
    opts.visit_cap = size;
    opts.ef_search = size;
    opts.kind = Kind::episodic;
    opts.since = 128;
    opts.through = 768;
    const auto query = generate(rng);
    const auto exhaustive = index.exact("3", query, 80, opts);
    assert(index.search("3", query, 80, opts) == exhaustive);
    for (const auto& hit : exhaustive) {
        assert(hit.id % 2 == 1 && hit.id >= opts.since && hit.id <= opts.through);
    }
}

void concurrent_revisions() {
    Index index(2);
    index.upsert({7, "old", {1, 0}});
    std::atomic<bool> start{false};
    std::vector<std::jthread> readers;
    for (int thread = 0; thread < 3; ++thread) {
        readers.emplace_back([&] {
            while (!start.load()) {
                std::this_thread::yield();
            }
            for (int i = 0; i < 200; ++i) {
                auto hits = index.search("old", Vec{1, 0}, 10);
                assert(hits.size() == 1 && hits[0].id == 7);
                assert((hits[0].cosine == 1 && hits[0].lexical_rank == 1) ||
                       (hits[0].cosine == 0 && hits[0].lexical_rank == 0));
            }
        });
    }
    start.store(true);
    for (int i = 0; i < 80; ++i) {
        index.upsert({7, i % 2 ? "old" : "new", i % 2 ? Vec{1, 0} : Vec{0, 1}});
        if (i % 10 == 0) {
            index.compact();
        }
    }
}
} // namespace

int main() {
    validation();
    lexical_and_fusion();
    equal_vectors();
    recall();
    concurrent_revisions();
}
