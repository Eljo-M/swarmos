// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/memory_store.hpp"

#include <bit>
#include <mutex>
#include <utility>

namespace swarmos {
namespace {
using Kind = HybridIndex::Kind;
static_assert(std::numeric_limits<float>::is_iec559 && std::numeric_limits<double>::is_iec559);

void put(std::string& out, std::uint64_t number, unsigned width = 8) {
    for (unsigned i = 0; i < width; ++i) {
        out.push_back(static_cast<char>(number & 255u));
        number >>= 8;
    }
}

std::string config_frame(const HybridIndex::Config& cfg) {
    std::string out("MEM1");
    put(out, cfg.dimensions);
    put(out, cfg.neighbors);
    put(out, cfg.ef_construction);
    put(out, cfg.seed);
    put(out, std::bit_cast<std::uint64_t>(cfg.k1));
    put(out, std::bit_cast<std::uint64_t>(cfg.b));
    return out;
}

std::string encode(std::span<const MemoryStore::Mutation> changes, std::size_t dimensions) {
    if (changes.empty()) throw std::invalid_argument("Empty memory batch");
    if (changes.size() > Wal::max_payload - 8) throw std::length_error("Batch too large");
    std::string out("BAT1");
    put(out, changes.size(), 4);
    for (const auto& m : changes) {
        const auto room = Wal::max_payload - out.size();
        if (const auto* doc = std::get_if<MemoryStore::Document>(&m)) {
            if (doc->embedding.size() != dimensions) throw std::invalid_argument("Wrong dimension");
            if (doc->kind != Kind::semantic && doc->kind != Kind::episodic)
                throw std::invalid_argument("Unknown document kind");
            // One-byte opcode doubles as the document kind. Vector length
            // is fixed by the journal configuration, text length is u32.
            if (room < 21 || doc->text.size() > room - 21 ||
                dimensions > (room - 21 - doc->text.size()) / 4)
                throw std::length_error("Batch too large");
            out.push_back(doc->kind == Kind::semantic ? 'S' : 'E');
            put(out, doc->id);
            put(out, doc->timestamp);
            put(out, doc->text.size(), 4);
            out.append(doc->text);
            for (float n : doc->embedding) put(out, std::bit_cast<std::uint32_t>(n), 4);
        } else if (const auto* erase = std::get_if<MemoryStore::Erase>(&m)) {
            if (room < 9) throw std::length_error("Batch too large");
            out.push_back('D');
            put(out, erase->id);
        } else {
            if (!std::holds_alternative<MemoryStore::Compact>(m))
                throw std::invalid_argument("Invalid memory mutation");
            if (room < 1) throw std::length_error("Batch too large");
            out.push_back('C');
        }
    }
    return out;
}

class Reader {
    std::string_view bytes_;
public:
    explicit Reader(std::string_view bytes) : bytes_(bytes) {}
    std::size_t remaining() const { return bytes_.size(); }
    std::string_view take(std::size_t n) {
        if (n > remaining()) throw std::runtime_error("Truncated memory batch");
        const auto result = bytes_.substr(0, n);
        bytes_.remove_prefix(n);
        return result;
    }
    std::uint64_t number(unsigned width = 8) {
        const auto part = take(width);
        std::uint64_t value = 0;
        for (unsigned i = 0; i < width; ++i) {
            value |= std::uint64_t(static_cast<unsigned char>(part[i])) << (8 * i);
        }
        return value;
    }
};

void apply_batch(HybridIndex& index, std::string_view frame, std::size_t dimensions) {
    Reader input(frame);
    if (input.take(4) != "BAT1") throw std::runtime_error("Unknown memory batch version");
    const auto count = input.number(4);
    if (count == 0 || count > input.remaining()) throw std::runtime_error("Invalid batch count");
    for (std::uint64_t i = 0; i < count; ++i) {
        const char op = input.take(1).front();
        if (op == 'C') {
            index.compact();
        } else if (op == 'D') {
            index.erase(input.number());
        } else if (op == 'S' || op == 'E') {
            MemoryStore::Document doc{};
            doc.id = input.number();
            doc.timestamp = input.number();
            doc.kind = op == 'S' ? Kind::semantic : Kind::episodic;
            doc.text = input.take(input.number(4));
            if (dimensions > input.remaining() / 4) throw std::runtime_error("Truncated embedding");
            doc.embedding.reserve(dimensions);
            for (std::size_t j = 0; j < dimensions; ++j) {
                doc.embedding.push_back(std::bit_cast<float>(std::uint32_t(input.number(4))));
            }
            index.upsert(std::move(doc));
        } else {
            throw std::runtime_error("Unknown memory operation");
        }
    }
    if (input.remaining()) throw std::runtime_error("Trailing memory batch data");
}
} // namespace

MemoryStore::MemoryStore(const std::filesystem::path& path, HybridIndex::Config config)
    : config_(config), index_(std::make_unique<HybridIndex>(config)), log_(path) {
    if (log_.size() == 0) log_.append(config_frame(config_));
    else rebuild();
}

void MemoryStore::rebuild() {
    index_.reset();
    auto next = std::make_unique<HybridIndex>(config_);
    log_.visit([&](const WalRecord& rec) {
        if (rec.sequence == 1) {
            if (rec.payload != config_frame(config_))
                throw std::invalid_argument("Incompatible memory store configuration");
        } else {
            apply_batch(*next, rec.payload, config_.dimensions);
        }
    });
    index_ = std::move(next);
}

const HybridIndex& MemoryStore::checked() const {
    if (!index_) throw std::logic_error("Reopen memory store for recovery");
    return *index_;
}

std::optional<std::uint64_t> MemoryStore::commit(std::span<const Mutation> changes,
                                                 std::optional<std::uint64_t> expected) {
    std::unique_lock lock(mutex_);
    checked();
    if (expected && *expected != log_.size() - 1) return std::nullopt;
    const auto frame = encode(changes, config_.dimensions);
    try {
        apply_batch(*index_, frame, config_.dimensions);
    } catch (...) {
        // The journal is still the exact pre-transaction state, including
        // graph insertion order, deleted nodes and compaction boundaries.
        rebuild();
        throw;
    }
    try {
        return log_.append(frame) - 1;
    } catch (...) {
        // The kernel may have persisted a frame even on a failed sync.
        index_.reset();
        throw;
    }
}

std::uint64_t MemoryStore::revision() const {
    ReadLock lock(mutex_);
    checked();
    return log_.size() - 1;
}

std::optional<MemoryStore::Document> MemoryStore::get(Id id) const {
    ReadLock lock(mutex_);
    return checked().get(id);
}

MemoryStore::Search MemoryStore::search(std::string_view query, std::span<const float> vector,
                                         std::size_t count, HybridIndex::Options options) const {
    ReadLock lock(mutex_);
    return {log_.size() - 1, checked().search(query, vector, count, options)};
}
} // namespace swarmos
