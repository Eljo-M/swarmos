// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/hybrid_index.hpp"

#include <algorithm>
#include <cmath>
#include <functional>
#include <map>
#include <mutex>
#include <queue>
#include <shared_mutex>
#include <stdexcept>
#include <tuple>
#include <unordered_map>
#include <unordered_set>
#include <utility>

namespace swarmos {
namespace {
using Slot = std::size_t;
using Id = HybridIndex::Id;
using Document = HybridIndex::Document;
using Options = HybridIndex::Options;
using Config = HybridIndex::Config;
using Hit = HybridIndex::Hit;
using Links = std::vector<Slot>;
using Terms = std::map<std::string, std::size_t>;

void validate(const Config& config) {
    if (config.dimensions == 0 || config.neighbors < 2 || config.neighbors > 256 ||
        config.ef_construction < config.neighbors || !std::isfinite(config.k1) ||
        config.k1 <= 0.0 || config.k1 > 1000.0 ||
        !(config.b >= 0.0 && config.b <= 1.0)) {
        throw std::invalid_argument("invalid hybrid index parameters");
    }
}

void validate(const Options& options) {
    if (!options.ef_search || !options.visit_cap || options.since > options.through ||
        !(options.vector_weight >= 0.0 && options.vector_weight <= 1.0) ||
        !(options.rank_offset >= 0.0 && options.rank_offset <= 1e12)) {
        throw std::invalid_argument("invalid retrieval options");
    }
}

Terms tokenize(std::string_view source) {
    Terms terms;
    std::string word;
    auto flush = [&] {
        if (!word.empty()) {
            ++terms[word];
            word.clear();
        }
    };
    for (unsigned char c : source) {
        if (c >= 'A' && c <= 'Z') {
            word.push_back(static_cast<char>(c - 'A' + 'a'));
        } else if ((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c >= 128) {
            word.push_back(static_cast<char>(c));
        } else {
            flush();
        }
    }
    flush();
    return terms;
}

// A geometric tail P(level >= l) = (1/M)^l from a mixed document key.
// Integer arithmetic avoids implementation-specific random distributions.
std::size_t level_of(Id id, const Config& cfg) {
    std::uint64_t x = (id ^ cfg.seed) + 0x9e3779b97f4a7c15ULL;
    x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9ULL;
    x = (x ^ (x >> 27)) * 0x94d049bb133111ebULL;
    x ^= x >> 31;
    std::size_t level = 0;
    while (level < 32 && x % cfg.neighbors == 0) {
        ++level;
        x /= cfg.neighbors;
    }
    return level;
}

double inverse_norm(std::span<const float> v, std::size_t dimensions) {
    if (v.size() != dimensions) {
        throw std::invalid_argument("embedding dimension mismatch");
    }
    double norm2 = 0.0;
    for (double x : v) {
        if (!std::isfinite(x)) {
            throw std::invalid_argument("non-finite embedding");
        }
        norm2 += x * x;
    }
    if (norm2 == 0.0) {
        throw std::invalid_argument("cosine similarity requires a nonzero vector");
    }
    return 1.0 / std::sqrt(norm2);
}

struct VectorView {
    std::span<const float> data;
    double inverse;
};

double cosine(VectorView a, VectorView b) {
    double dot = 0.0;
    for (std::size_t i = 0; i < a.data.size(); ++i) {
        dot += static_cast<double>(a.data[i]) * b.data[i];
    }
    return std::clamp(dot * a.inverse * b.inverse, -1.0, 1.0);
}

struct Node {
    Document doc;
    double inverse;
    Terms terms;
    std::size_t length = 0;
    std::vector<Links> layers;
    bool live = true;

    Node(Document input, const Config& cfg)
        : doc(std::move(input)),
          inverse(inverse_norm(doc.embedding, cfg.dimensions)),
          terms(tokenize(doc.text)), layers(level_of(doc.id, cfg) + 1) {
        for (const auto& term : terms) {
            length += term.second;
        }
    }

    VectorView vector() const { return {doc.embedding, inverse}; }

    bool matches(const Options& options) const {
        return live && (!options.kind || doc.kind == *options.kind) &&
               doc.timestamp >= options.since && doc.timestamp <= options.through;
    }
};

// Negative similarity sorts ascending. The slot breaks ties between obsolete
// and current revisions of one ID without relying on pointer values.
struct Candidate {
    double cost;
    Id id;
    Slot slot;
    auto operator<=>(const Candidate&) const = default;
};
using Ranking = std::vector<Candidate>;

void truncate(Ranking& results, std::size_t count) {
    count = std::min(count, results.size());
    std::partial_sort(results.begin(), results.begin() + count, results.end());
    results.resize(count);
}

std::vector<Hit> fuse(const Ranking& vectors, const Ranking& lexical, double weight,
                      double offset, std::size_t k) {
    std::map<Id, Hit> merged;
    for (std::size_t i = 0; i < vectors.size(); ++i) {
        const auto& v = vectors[i];
        auto& hit = merged[v.id];
        hit.id = v.id;
        hit.vector_rank = i + 1;
        hit.cosine = -v.cost;
        hit.score = weight / (offset + i + 1);
    }
    for (std::size_t i = 0; i < lexical.size(); ++i) {
        const auto& t = lexical[i];
        auto& hit = merged[t.id];
        hit.id = t.id;
        hit.lexical_rank = i + 1;
        hit.bm25 = -t.cost;
        hit.score += (1.0 - weight) / (offset + i + 1);
    }
    std::vector<Hit> result;
    result.reserve(merged.size());
    for (const auto& item : merged) {
        result.push_back(item.second);
    }
    k = std::min(k, result.size());
    std::partial_sort(result.begin(), result.begin() + k, result.end(),
        [](const Hit& a, const Hit& b) {
            return a.score == b.score ? a.id < b.id : a.score > b.score;
        });
    result.resize(k);
    return result;
}

class State {
    // Tombstones remain traversable. Their lexical postings and source text
    // disappear on erase, and compaction reclaims their graph storage.
    std::vector<Node> nodes_;
    std::map<Id, Slot> current_;
    std::unordered_map<std::string, std::unordered_map<Slot, std::size_t>> postings_;
    std::size_t tokens_ = 0;
    Slot entry_ = 0;

    Candidate score(VectorView query, Slot slot) const {
        const auto& node = nodes_[slot];
        return {-cosine(query, node.vector()), node.doc.id, slot};
    }

    Slot descend(VectorView query, Slot start, std::size_t level) const {
        auto best = score(query, start);
        for (;;) {
            const Slot before = best.slot;
            for (Slot next : nodes_[before].layers[level]) {
                best = std::min(best, score(query, next));
            }
            if (best.slot == before) {
                return before;
            }
        }
    }

    // A min-heap expands the closest unvisited vertex. A max-heap keeps the
    // best accepted results. Filtered vertices can bridge disconnected groups.
    Ranking layer_search(VectorView query, Slot start, std::size_t level, std::size_t ef,
                         std::size_t cap, const Options* filter) const {
        std::priority_queue<Candidate, Ranking, std::greater<>> frontier;
        std::priority_queue<Candidate> best;
        std::unordered_set<Slot> visited;
        auto visit = [&](Slot slot) {
            if (visited.size() >= cap || !visited.insert(slot).second) {
                return;
            }
            const auto candidate = score(query, slot);
            if (best.size() == ef && candidate >= best.top()) {
                return;
            }
            frontier.push(candidate);
            if (!filter || nodes_[slot].matches(*filter)) {
                best.push(candidate);
                if (best.size() > ef) {
                    best.pop();
                }
            }
        };
        visit(start);
        while (!frontier.empty() && visited.size() < cap) {
            const auto current = frontier.top();
            if (best.size() == ef && current > best.top()) {
                break;
            }
            frontier.pop();
            for (Slot neighbor : nodes_[current.slot].layers[level]) {
                visit(neighbor);
            }
        }
        Ranking result(best.size());
        for (auto i = result.rbegin(); i != result.rend(); ++i) {
            *i = best.top();
            best.pop();
        }
        return result;
    }

    // Select neighbors from different directions first. Fill remaining
    // degree from the rejected candidates, preserving similarity order.
    Links diversify(const Ranking& ordered, std::size_t limit) const {
        Links selected;
        Links deferred;
        for (const auto& option : ordered) {
            const auto v = nodes_[option.slot].vector();
            const bool redundant = std::any_of(selected.begin(), selected.end(), [&](Slot chosen) {
                return cosine(v, nodes_[chosen].vector()) > -option.cost;
            });
            if (redundant) {
                deferred.push_back(option.slot);
            } else {
                selected.push_back(option.slot);
                if (selected.size() == limit) {
                    return selected;
                }
            }
        }
        const auto extra = std::min(limit - selected.size(), deferred.size());
        selected.insert(selected.end(), deferred.begin(), deferred.begin() + extra);
        return selected;
    }

    struct Patch {
        Slot node;
        std::size_t level;
        Links links;
    };

    // Prepare changes first. No existing edge changes until postings and the
    // document revision table have both been allocated successfully.
    std::vector<Patch> connect(Slot fresh, const Config& cfg) {
        std::vector<Patch> pending;
        if (fresh == 0) {
            return pending;
        }
        const auto query = nodes_[fresh].vector();
        const auto height = nodes_[fresh].layers.size();
        const auto maximum = nodes_[entry_].layers.size();
        Slot cursor = entry_;
        for (auto h = maximum; h > height; --h) {
            cursor = descend(query, cursor, h - 1);
        }
        for (auto h = std::min(maximum, height); h > 0; --h) {
            const auto level = h - 1;
            const auto candidates = layer_search(query, cursor, level, cfg.ef_construction, fresh, nullptr);
            cursor = candidates.front().slot;
            auto& links = nodes_[fresh].layers[level];
            links = diversify(candidates, cfg.neighbors);
            const auto bound = level == 0 ? 2 * cfg.neighbors : cfg.neighbors;
            // Protect a two-way insertion chain on level zero. Otherwise a
            // run of equal vectors can prune all incoming edges to a newer
            // revision and strand the only live result behind tombstones.
            if (level == 0 && std::find(links.begin(), links.end(), fresh - 1) == links.end()) {
                links.push_back(fresh - 1);
            }
            for (Slot neighbor : links) {
                const auto& prior = nodes_[neighbor].layers[level];
                auto updated = prior;
                updated.push_back(fresh);
                if (updated.size() > bound) {
                    Ranking ordered;
                    ordered.reserve(updated.size());
                    Links protected_edges;
                    for (Slot slot : updated) {
                        if (level == 0 && (slot + 1 == neighbor || neighbor + 1 == slot)) {
                            protected_edges.push_back(slot);
                        } else {
                            ordered.push_back(score(nodes_[neighbor].vector(), slot));
                        }
                    }
                    std::sort(ordered.begin(), ordered.end());
                    updated = diversify(ordered, bound - protected_edges.size());
                    updated.insert(updated.end(), protected_edges.begin(), protected_edges.end());
                }
                pending.push_back({neighbor, level, std::move(updated)});
            }
        }
        return pending;
    }

    Ranking semantic(VectorView query, const Options& options, std::size_t depth,
                     bool exhaustive) const {
        if (exhaustive) {
            Ranking result;
            result.reserve(current_.size());
            for (const auto& [id, slot] : current_) {
                if (nodes_[slot].matches(options)) {
                    result.push_back(score(query, slot));
                }
            }
            truncate(result, depth);
            return result;
        }
        Slot cursor = entry_;
        for (auto h = nodes_[cursor].layers.size(); h > 1; --h) {
            cursor = descend(query, cursor, h - 1);
        }
        return layer_search(query, cursor, 0, depth, options.visit_cap, &options);
    }

    Ranking bm25(const Terms& terms, const Config& cfg, const Options& options,
                 std::size_t depth) const {
        if (!tokens_) {
            return {};
        }
        const double count = static_cast<double>(current_.size());
        const double average = static_cast<double>(tokens_) / count;
        std::unordered_map<Slot, double> scores;
        for (const auto& item : terms) {
            const auto it = postings_.find(item.first);
            if (it == postings_.end()) {
                continue;
            }
            const double df = static_cast<double>(it->second.size());
            const double idf = std::log1p((count - df + 0.5) / (df + 0.5));
            for (const auto& [slot, frequency] : it->second) {
                const auto& node = nodes_[slot];
                if (node.matches(options)) {
                    const double length = static_cast<double>(node.length);
                    const double bias = cfg.k1 * (1.0 - cfg.b + cfg.b * length / average);
                    const double tf = static_cast<double>(frequency);
                    scores[slot] += idf * tf * (cfg.k1 + 1.0) / (tf + bias);
                }
            }
        }
        Ranking result;
        result.reserve(scores.size());
        for (const auto& [slot, value] : scores) {
            result.push_back({-value, nodes_[slot].doc.id, slot});
        }
        truncate(result, depth);
        return result;
    }

    void unpost(Slot slot) {
        for (const auto& item : nodes_[slot].terms) {
            const auto it = postings_.find(item.first);
            if (it != postings_.end()) {
                it->second.erase(slot);
                if (it->second.empty()) {
                    postings_.erase(it);
                }
            }
        }
    }

    void retire(Slot slot) {
        auto& node = nodes_[slot];
        unpost(slot);
        node.live = false;
        tokens_ -= node.length;
        node.terms.clear();
        std::string{}.swap(node.doc.text);
    }

public:
    void insert(Document doc, const Config& cfg) {
        const Slot fresh = nodes_.size();
        nodes_.emplace_back(std::move(doc), cfg);
        auto& node = nodes_.back();
        try {
            if (node.length > std::numeric_limits<std::size_t>::max() - tokens_) {
                throw std::overflow_error("corpus length overflow");
            }
            auto patches = connect(fresh, cfg);
            for (const auto& [term, frequency] : node.terms) {
                postings_[term].emplace(fresh, frequency);
            }
            auto [pos, inserted] = current_.try_emplace(node.doc.id, fresh);
            if (!inserted) {
                retire(pos->second);
                pos->second = fresh;
            }
            for (auto& patch : patches) {
                nodes_[patch.node].layers[patch.level].swap(patch.links);
            }
            tokens_ += node.length;
            if (node.layers.size() > nodes_[entry_].layers.size()) {
                entry_ = fresh;
            }
        } catch (...) {
            unpost(fresh);
            nodes_.pop_back();
            throw;
        }
    }

    bool erase(Id id) {
        const auto it = current_.find(id);
        if (it == current_.end()) {
            return false;
        }
        retire(it->second);
        current_.erase(it);
        return true;
    }

    std::optional<Document> get(Id id) const {
        const auto it = current_.find(id);
        if (it == current_.end()) {
            return std::nullopt;
        }
        return nodes_[it->second].doc;
    }

    void compact(const Config& cfg) {
        State fresh;
        fresh.nodes_.reserve(current_.size());
        for (const auto& [id, slot] : current_) {
            fresh.insert(nodes_[slot].doc, cfg);
        }
        *this = std::move(fresh);
    }

    HybridIndex::Stats stats() const {
        HybridIndex::Stats result{};
        result.live_documents = current_.size();
        result.deleted_nodes = nodes_.size() - current_.size();
        result.vocabulary = postings_.size();
        result.tokens = tokens_;
        for (const auto& node : nodes_) {
            result.layers = std::max(result.layers, node.layers.size());
            for (const auto& level : node.layers) {
                result.directed_edges += level.size();
                result.peak_degree = std::max(result.peak_degree, level.size());
            }
        }
        return result;
    }

    std::vector<Hit> retrieve(const Config& cfg, std::string_view text,
                              std::span<const float> embedding, std::size_t k,
                              const Options& options, bool exhaustive) const {
        validate(options);
        const auto terms = tokenize(text);
        const double inverse = embedding.empty() ? 0.0 : inverse_norm(embedding, cfg.dimensions);
        if (k == 0 || current_.empty() || (terms.empty() && embedding.empty())) {
            return {};
        }
        const auto depth = std::min(current_.size(), std::max(k, options.ef_search));
        const double weight = embedding.empty() ? 0.0 : (terms.empty() ? 1.0 : options.vector_weight);
        Ranking vectors;
        Ranking lexical;
        if (weight > 0.0) {
            vectors = semantic({embedding, inverse}, options, depth, exhaustive);
        }
        if (weight < 1.0) {
            lexical = bm25(terms, cfg, options, depth);
        }
        return fuse(vectors, lexical, weight, options.rank_offset, k);
    }
};
} // namespace

class HybridIndex::Impl {
public:
    const Config config;
#if defined(__MINGW32__)
    mutable std::mutex mutex;
    using ReadLock = std::unique_lock<std::mutex>;
#else
    mutable std::shared_mutex mutex;
    using ReadLock = std::shared_lock<std::shared_mutex>;
#endif
    State state;
    explicit Impl(Config cfg) : config(cfg) { validate(cfg); }
};

HybridIndex::HybridIndex(std::size_t dimensions) : HybridIndex(Config{dimensions}) {}
HybridIndex::HybridIndex(Config config) : impl_(std::make_unique<Impl>(config)) {}
HybridIndex::~HybridIndex() = default;

void HybridIndex::upsert(Document doc) {
    const std::unique_lock lock(impl_->mutex);
    impl_->state.insert(std::move(doc), impl_->config);
}

bool HybridIndex::erase(Id id) {
    const std::unique_lock lock(impl_->mutex);
    return impl_->state.erase(id);
}

std::optional<Document> HybridIndex::get(Id id) const {
    const Impl::ReadLock lock(impl_->mutex);
    return impl_->state.get(id);
}

HybridIndex::Stats HybridIndex::stats() const {
    const Impl::ReadLock lock(impl_->mutex);
    return impl_->state.stats();
}

void HybridIndex::compact() {
    const std::unique_lock lock(impl_->mutex);
    impl_->state.compact(impl_->config);
}

std::vector<HybridIndex::Hit> HybridIndex::search(std::string_view text,
    std::span<const float> embedding, std::size_t k) const {
    return search(text, embedding, k, Options{});
}

std::vector<HybridIndex::Hit> HybridIndex::search(std::string_view text,
    std::span<const float> embedding, std::size_t k, Options options) const {
    const Impl::ReadLock lock(impl_->mutex);
    return impl_->state.retrieve(impl_->config, text, embedding, k, options, false);
}

std::vector<HybridIndex::Hit> HybridIndex::exact(std::string_view text,
    std::span<const float> embedding, std::size_t k) const {
    return exact(text, embedding, k, Options{});
}

std::vector<HybridIndex::Hit> HybridIndex::exact(std::string_view text,
    std::span<const float> embedding, std::size_t k, Options options) const {
    const Impl::ReadLock lock(impl_->mutex);
    return impl_->state.retrieve(impl_->config, text, embedding, k, options, true);
}

} // namespace swarmos
