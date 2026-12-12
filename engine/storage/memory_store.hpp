// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once
#include "storage/hybrid_index.hpp"
#include "storage/wal.hpp"

#include <mutex>
#include <shared_mutex>
#include <variant>

namespace swarmos {
// Single-writer durable index. Each batch is one journal frame. The initial
// frame binds ranking parameters and graph seed to avoid replay drift.
class MemoryStore {
public:
    using Document = HybridIndex::Document;
    using Id = HybridIndex::Id;
    struct Erase { Id id; };
    struct Compact {};
    using Mutation = std::variant<Document, Erase, Compact>;
    struct Search {
        std::uint64_t revision;
        std::vector<HybridIndex::Hit> hits;
    };

    MemoryStore(const std::filesystem::path& path, HybridIndex::Config config);
    // Revisions start at zero. An expected revision mismatch returns nullopt.
    // On uncertain durable writes reopen the journal before retrying.
    [[nodiscard]] std::optional<std::uint64_t> commit(
        std::span<const Mutation> changes, std::optional<std::uint64_t> expected = {});
    [[nodiscard]] std::uint64_t revision() const;
    [[nodiscard]] std::optional<Document> get(Id id) const;
    [[nodiscard]] Search search(std::string_view query, std::span<const float> vector,
                                std::size_t count, HybridIndex::Options options = {}) const;
    [[nodiscard]] WalRecovery recovery() const noexcept { return log_.recovery(); }

private:
    const HybridIndex::Config config_;
    std::unique_ptr<HybridIndex> index_;
    Wal log_;
#if defined(__MINGW32__)
    // Serialize reads on winpthreads to keep revision and result atomic
    // under contention between queued readers and writers.
    mutable std::mutex mutex_;
    using ReadLock = std::unique_lock<std::mutex>;
#else
    mutable std::shared_mutex mutex_;
    using ReadLock = std::shared_lock<std::shared_mutex>;
#endif
    void rebuild();
    const HybridIndex& checked() const;
};
} // namespace swarmos
