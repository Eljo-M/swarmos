// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/memory_store.hpp"

#include <array>
#include <atomic>
#include <barrier>
#include <cmath>
#include <random>
#include <thread>

namespace {
using namespace swarmos;
namespace fs = std::filesystem;
using Store = MemoryStore;
using Batch = std::vector<Store::Mutation>;
using Doc = Store::Document;
constexpr HybridIndex::Config cfg{2, 4, 20, 831, 1.5, 0.9};
constexpr std::array query{1.0f, 0.5f};

template<class Error, class Action>
void expect(Action action) {
    try { action(); }
    catch (const Error&) { return; }
    assert(false);
}

void restart(const fs::path& path) {
    Store::Search ranking;
    const Doc binary{7, std::string("blue\0star", 9), {2.5f, -0.f},
                     HybridIndex::Kind::episodic, UINT64_MAX};
    {
        Store s(path, cfg);
        assert(s.revision() == 0);
        Batch docs;
        for (unsigned i = 0; i < 64; ++i)
            docs.emplace_back(Doc{i, i % 3 ? "blue" : "green", {float(i), 0.1f}});
        assert(s.commit(docs, 0) == 1);
        const Batch edits{Store::Erase{5}, Store::Compact{}, binary, Store::Erase{9}};
        assert(!s.commit(edits, 0));
        assert(s.get(5));
        assert(s.commit(edits, 1) == 2);
        ranking = s.search("blue", query, 20);
        assert(ranking.revision == 2 && ranking.hits.size() == 20);
        const auto bytes = fs::file_size(path);
        for (float bad : {0.f, std::numeric_limits<float>::infinity()}) {
            const Batch invalid{Store::Erase{7}, Store::Compact{}, Doc{5, "rollback", {1, 2}},
                                Doc{8, "bad", {bad, 0}}};
            expect<std::invalid_argument>([&] { (void)s.commit(invalid, 2); });
            assert(s.get(7) && !s.get(5));
            assert(s.search("blue", query, 20).hits == ranking.hits);
        }
        expect<std::invalid_argument>([&] { (void)s.commit({}); });
        assert(s.revision() == 2 && fs::file_size(path) == bytes);
    }
    auto other = cfg;
    ++other.seed;
    expect<std::invalid_argument>([&] { Store wrong(path, other); });
    {
        Store s(path, cfg);
        assert(s.recovery().records == 3);
        const auto result = s.search("blue", query, 20);
        assert(result.revision == ranking.revision && result.hits == ranking.hits);
        const auto doc = s.get(7);
        assert(doc && doc->text == binary.text && doc->kind == binary.kind);
        assert(doc->timestamp == UINT64_MAX && doc->embedding == binary.embedding);
        assert(std::signbit(doc->embedding[1]));
        assert(!s.get(5) && !s.get(9));
        assert(s.commit(Batch{Store::Erase{7}, Doc{5, "new", {1, 2}}}, 2) == 3);
    }
    fs::resize_file(path, fs::file_size(path) - 1);
    {
        Store s(path, cfg);
        assert(s.recovery().torn_bytes > 0 && s.revision() == 2);
        assert(s.get(7) && !s.get(5));
        assert(s.search("blue", query, 20).hits == ranking.hits);
        assert(s.commit(Batch{Store::Compact{}}, 2) == 3);
    }
    // Valid outer CRC, structurally invalid batch. Refuse to discard it.
    Wal(path).append("BAT1");
    const auto bytes = fs::file_size(path);
    expect<std::runtime_error>([&] { Store broken(path, cfg); });
    assert(fs::file_size(path) == bytes);
}

void races(const fs::path& path) {
    constexpr unsigned writers = 6;
    std::barrier start(writers);
    std::atomic<unsigned> wins = 0;
    Store s(path, cfg);
    {
        std::vector<std::jthread> threads;
        for (unsigned n = 0; n < writers; ++n) {
            threads.emplace_back([&, n] {
                const Batch edits{Doc{2*n, "paired", {1,2}}, Doc{2*n + 1, "paired", {2,1}}};
                start.arrive_and_wait();
                if (s.commit(edits, 0)) ++wins;
                else assert(s.commit(edits));
                const auto result = s.search("paired", {}, 32);
                assert(result.hits.size() == result.revision * 2);
            });
        }
    }
    assert(wins == 1 && s.revision() == writers);
    for (unsigned n = 0; n < writers * 2; ++n) assert(s.get(n));
}
} // namespace

int main() {
    const auto dir = fs::temp_directory_path() / ("swarmos-store-" + std::to_string(std::random_device{}()));
    assert(fs::create_directory(dir));
    restart(dir / "restart.wal");
    races(dir / "race.wal");
    fs::remove_all(dir);
}
