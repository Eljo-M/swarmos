// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstdint>
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

enum class SnapshotKind : std::uint8_t {
    directory = 1,
    file = 2,
    symlink = 3,
    hardlink = 4,
};

struct SnapshotEntry {
    std::string path; // Relative byte path, "." for the workspace root.
    SnapshotKind kind{};
    std::uint32_t mode{};
    std::uint64_t size{};
    std::string digest; // Regular file SHA-256, including hard links.
    std::string link;   // Literal symbolic target or first hard link path.
    std::int64_t mtime_sec{};
    std::uint32_t mtime_nsec{};
    bool operator==(const SnapshotEntry&) const = default;
};

struct SnapshotChange {
    std::string path;
    std::optional<SnapshotEntry> before;
    std::optional<SnapshotEntry> after;
};

// The caller owns a quiescent workspace and its trusted parent. This is a
// Linux workspace snapshot, not a system backup. Captures regular files,
// internal hard link topology, symbolic links, directories, rwx bits and
// nanosecond mtimes. Ownership, ACLs, xattrs and special bits are excluded.
// Crossing a mount, a special file or a detectable concurrent write fails
// the capture. Keep the private, same-filesystem store outside the workspace.
// Restore atomically exchanges the workspace directory. Existing descriptors
// still refer to the retired tree and must be reopened after a restore.
class CowFs {
public:
    explicit CowFs(const std::filesystem::path& workspace,
                   const std::filesystem::path& store = {});
    [[nodiscard]] const std::filesystem::path& store() const noexcept { return store_; }
    [[nodiscard]] std::string snapshot() const;
    void restore(std::string_view root) const;
    void verify(std::string_view root) const;
    [[nodiscard]] std::vector<SnapshotEntry> list(std::string_view root) const;
    [[nodiscard]] std::vector<SnapshotChange> diff(std::string_view before,
                                                   std::string_view after) const;

private:
    std::filesystem::path workspace_;
    std::filesystem::path store_;
};

} // namespace swarmos
