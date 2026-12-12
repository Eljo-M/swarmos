// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstddef>
#include <cstdint>
#include <limits>
#include <memory>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

class HybridIndex final {
public:
    using Id = std::uint64_t;
    enum class Kind { episodic, semantic };
    struct Document {
        Id id;
        std::string text;
        std::vector<float> embedding;
        Kind kind = Kind::semantic;
        std::uint64_t timestamp = 0;
    };

    struct Config {
        std::size_t dimensions;
        std::size_t neighbors = 12;
        std::size_t ef_construction = 80;
        std::uint64_t seed = 0x1c63a9d5ULL;
        double k1 = 1.2;
        double b = 0.75;
    };

    struct Options {
        // Per-channel depth is max(k, ef_search). The visit cap counts
        // distinct nodes evaluated on layer zero, including deleted nodes.
        std::size_t ef_search = 64;
        std::size_t visit_cap = 4096;
        double vector_weight = 0.5;
        double rank_offset = 60.0;
        std::optional<Kind> kind = std::nullopt;
        std::uint64_t since = 0;
        std::uint64_t through = std::numeric_limits<std::uint64_t>::max();
    };

    struct Hit {
        Id id;
        double score;
        // A missing channel has zero rank and zero reported channel score.
        double cosine;
        double bm25;
        std::size_t vector_rank;
        std::size_t lexical_rank;
        bool operator==(const Hit&) const = default;
    };

    struct Stats {
        std::size_t live_documents;
        std::size_t deleted_nodes;
        std::size_t vocabulary;
        std::size_t tokens;
        std::size_t layers;
        std::size_t directed_edges;
        std::size_t peak_degree;
        bool operator==(const Stats&) const = default;
    };

    explicit HybridIndex(std::size_t dimensions);
    explicit HybridIndex(Config config);
    ~HybridIndex();
    HybridIndex(const HybridIndex&) = delete;
    HybridIndex& operator=(const HybridIndex&) = delete;

    // Concurrent searches share a read lock. A mutation becomes visible to
    // readers in its entirety. The index owns copies of all document data.
    void upsert(Document doc);
    bool erase(Id id);
    [[nodiscard]] std::optional<Document> get(Id id) const;
    [[nodiscard]] Stats stats() const;
    // Rebuild the graph in ascending ID order and discard deleted vectors.
    void compact();

    // Cosine similarity and BM25 with weighted reciprocal rank fusion.
    // Lexical matching folds ASCII case, preserves non-ASCII bytes and
    // splits on ASCII punctuation and whitespace. Repeated query terms
    // count once. A single supplied channel receives the full weight.
    // Filtering applies to returned documents, not graph traversal or IDF.
    [[nodiscard]] std::vector<Hit> search(std::string_view query, std::span<const float> embedding,
                                          std::size_t k) const;
    [[nodiscard]] std::vector<Hit> search(std::string_view query, std::span<const float> embedding,
                                          std::size_t k, Options options) const;
    // Exhaustive cosine candidate generation with the same rank window
    // and filters. Does not apply visit_cap.
    [[nodiscard]] std::vector<Hit> exact(std::string_view query, std::span<const float> embedding,
                                         std::size_t k) const;
    [[nodiscard]] std::vector<Hit> exact(std::string_view query, std::span<const float> embedding,
                                         std::size_t k, Options options) const;

private:
    class Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace swarmos
