// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstdint>
#include <filesystem>
#include <functional>
#include <memory>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

// Castagnoli CRC with initial and final xor of 0xffffffff. A finalized CRC
// may be supplied to continue with the next segment of the same message.
[[nodiscard]] std::uint32_t crc32c(std::string_view bytes,
                                   std::uint32_t previous = 0) noexcept;

struct WalRecord {
    std::uint64_t sequence;
    std::string payload;
    bool operator==(const WalRecord&) const = default;
};

struct WalRecovery {
    std::uint64_t records;
    std::uint64_t valid_bytes;
    std::uint64_t torn_bytes;
    bool operator==(const WalRecovery&) const = default;
};

class WalCorruption final : public std::runtime_error {
public:
    WalCorruption(std::uint64_t offset, const std::string& reason);
    [[nodiscard]] std::uint64_t offset() const noexcept { return offset_; }

private:
    std::uint64_t offset_;
};

// One process holds the writer lock for the handle lifetime. Inspection is
// shared between readers and conflicts with a writer. The containing directory
// must be stable and under the owner's control. All methods are thread safe.
//
// Each record is an independent commit. A returned sequence means the full
// frame was flushed to storage. After a crash a complete unacknowledged frame
// may also exist. Consumers should deduplicate external effects by sequence.
// A short final frame is recoverable. A malformed frame always fails closed.
class Wal final {
public:
    enum class Mode { recover, inspect };
    static constexpr std::uint32_t max_payload = 16u * 1024u * 1024u;
    static constexpr std::uint32_t frame_overhead = 32;

    explicit Wal(const std::filesystem::path& path, Mode mode = Mode::recover);
    ~Wal();
    Wal(const Wal&) = delete;
    Wal& operator=(const Wal&) = delete;

    // Binary-safe, including empty payloads. A failed write or sync poisons
    // this handle. Close and reopen it to establish the durable prefix.
    std::uint64_t append(std::string_view payload);
    [[nodiscard]] WalRecovery recovery() const noexcept;
    [[nodiscard]] std::uint64_t size() const;
    [[nodiscard]] std::vector<WalRecord> replay() const;

    // Snapshot a committed prefix, then invoke the visitor on one validated
    // record at a time. A visitor may append without changing this traversal.
    // Each reference lives only until the callback returns.
    void visit(const std::function<void(const WalRecord&)>& visitor) const;

private:
    class Impl;
    std::unique_ptr<Impl> impl_;
};

} // namespace swarmos
