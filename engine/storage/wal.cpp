// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/wal.hpp"

#include <algorithm>
#include <array>
#include <cerrno>
#include <limits>
#include <mutex>
#include <system_error>

#ifdef _WIN32
#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#else
#include <fcntl.h>
#include <sys/file.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

namespace swarmos {
namespace {

constexpr auto crc_table = [] {
    std::array<std::uint32_t, 256> table{};
    for (std::uint32_t i = 0; i < table.size(); ++i) {
        auto c = i;
        for (unsigned bit = 0; bit < 8; ++bit) {
            c = (c >> 1) ^ ((c & 1) ? 0x82f63b78u : 0u);
        }
        table[i] = c;
    }
    return table;
}();

// The on-disk layout is independent of host endianness, packing and ABI.
// Header: SWL1 | u32 size | u64 sequence | u32 payload CRC | u32 header CRC
// Body:   exactly size bytes
// Footer: u32 CRC(header || body) | END1
constexpr std::size_t header_size = 24;
constexpr std::size_t footer_size = 8;
static_assert(header_size + footer_size == Wal::frame_overhead);
constexpr std::string_view magic = "SWL1";
constexpr std::string_view end_magic = "END1";

void put_le(std::string& out, std::uint64_t number, unsigned bytes) {
    for (unsigned i = 0; i < bytes; ++i) {
        out.push_back(static_cast<char>(number & 0xffu));
        number >>= 8;
    }
}

std::uint64_t read_le(std::string_view data) {
    std::uint64_t n = 0;
    for (auto it = data.rbegin(); it != data.rend(); ++it) {
        n = (n << 8) | static_cast<unsigned char>(*it);
    }
    return n;
}

std::string make_header(std::uint64_t sequence, std::uint32_t length,
                        std::uint32_t payload_crc) {
    std::string header;
    header.reserve(header_size);
    header.append(magic);
    put_le(header, length, 4);
    put_le(header, sequence, 8);
    put_le(header, payload_crc, 4);
    put_le(header, crc32c(header), 4);
    return header;
}

std::string make_footer(std::string_view header, std::string_view payload) {
    std::string footer;
    put_le(footer, crc32c(payload, crc32c(header)), 4);
    footer.append(end_magic);
    return footer;
}

[[noreturn]] void io_failure(const char* operation) {
#ifdef _WIN32
    const auto code = static_cast<int>(GetLastError());
    throw std::system_error(code, std::system_category(), operation);
#else
    const int code = errno;
    throw std::system_error(code, std::generic_category(), operation);
#endif
}

class File {
public:
    File(const File&) = delete;
    File& operator=(const File&) = delete;

#ifdef _WIN32
    File(const std::filesystem::path& path, bool writable)
        : handle_(CreateFileW(path.c_str(), writable ? GENERIC_READ | GENERIC_WRITE : GENERIC_READ,
                              writable ? 0 : FILE_SHARE_READ, nullptr,
                              writable ? OPEN_ALWAYS : OPEN_EXISTING,
                              FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT, nullptr)) {
        if (handle_ == INVALID_HANDLE_VALUE) io_failure("WAL open or lock");
        BY_HANDLE_FILE_INFORMATION info{};
        if (!GetFileInformationByHandle(handle_, &info) ||
            (info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT)) ||
            GetFileType(handle_) != FILE_TYPE_DISK) {
            CloseHandle(handle_);
            throw std::runtime_error("WAL requires a regular file");
        }
    }

    ~File() { CloseHandle(handle_); }

    std::uint64_t length() const {
        LARGE_INTEGER value{};
        if (!GetFileSizeEx(handle_, &value)) io_failure("WAL size");
        return static_cast<std::uint64_t>(value.QuadPart);
    }

    void truncate(std::uint64_t offset) {
        seek(offset);
        if (!SetEndOfFile(handle_)) io_failure("WAL truncate");
    }

    void sync() const {
        if (!FlushFileBuffers(handle_)) io_failure("WAL flush");
    }

    std::string read(std::uint64_t offset, std::size_t count) const {
        std::string result(count, '\0');
        std::lock_guard guard(position_);
        seek(offset);
        for (std::size_t done = 0; done < count;) {
            DWORD n = 0;
            if (!ReadFile(handle_, result.data() + done, static_cast<DWORD>(count - done),
                          &n, nullptr)) io_failure("WAL read");
            if (n == 0) throw WalCorruption(offset + done, "unexpected EOF");
            done += n;
        }
        return result;
    }

    void write(std::uint64_t offset, std::string_view data) {
        std::lock_guard guard(position_);
        seek(offset);
        while (!data.empty()) {
            DWORD n = 0;
            if (!WriteFile(handle_, data.data(), static_cast<DWORD>(data.size()),
                           &n, nullptr)) io_failure("WAL write");
            if (n == 0) throw std::runtime_error("WAL write stalled");
            data.remove_prefix(n);
        }
    }

private:
    void seek(std::uint64_t offset) const {
        LARGE_INTEGER value{};
        value.QuadPart = static_cast<LONGLONG>(offset);
        if (!SetFilePointerEx(handle_, value, nullptr, FILE_BEGIN)) io_failure("WAL seek");
    }

    HANDLE handle_;
    mutable std::mutex position_;
#else
    static_assert(sizeof(off_t) >= 8, "WAL requires 64-bit file offsets");

    File(const std::filesystem::path& path, bool writable) {
        const int flags = (writable ? O_RDWR | O_CREAT : O_RDONLY)
                        | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
        do {
            fd_ = ::open(path.c_str(), flags, 0600);
        } while (fd_ < 0 && errno == EINTR);
        if (fd_ < 0) io_failure("WAL open");
        try {
            const int lock = (writable ? LOCK_EX : LOCK_SH) | LOCK_NB;
            while (::flock(fd_, lock) < 0) {
                if (errno != EINTR) io_failure("WAL lock");
            }
            if (!S_ISREG(status().st_mode)) throw std::runtime_error("WAL requires a regular file");
            if (writable) {
                // Flush the directory even for existing files. A prior creator
                // may have crashed between open(O_CREAT) and the first sync.
                sync();
                const auto parent = path.has_parent_path() ? path.parent_path() : ".";
                const int dir = ::open(parent.c_str(), O_RDONLY | O_DIRECTORY | O_CLOEXEC);
                if (dir < 0) io_failure("WAL parent open");
                try {
                    sync_fd(dir);
                } catch (...) {
                    ::close(dir);
                    throw;
                }
                ::close(dir);
            }
        } catch (...) {
            ::close(fd_);
            throw;
        }
    }

    ~File() { ::close(fd_); }

    std::uint64_t length() const {
        return static_cast<std::uint64_t>(status().st_size);
    }

    void truncate(std::uint64_t offset) {
        while (::ftruncate(fd_, static_cast<off_t>(offset)) < 0) {
            if (errno != EINTR) io_failure("WAL truncate");
        }
    }

    void sync() const { sync_fd(fd_); }

    std::string read(std::uint64_t offset, std::size_t count) const {
        std::string result(count, '\0');
        for (std::size_t done = 0; done < count;) {
            const auto n = ::pread(fd_, result.data() + done, count - done,
                                   static_cast<off_t>(offset + done));
            if (n < 0) {
                if (errno == EINTR) continue;
                io_failure("WAL read");
            }
            if (n == 0) throw WalCorruption(offset + done, "unexpected EOF");
            done += static_cast<std::size_t>(n);
        }
        return result;
    }

    void write(std::uint64_t offset, std::string_view data) {
        while (!data.empty()) {
            const auto n = ::pwrite(fd_, data.data(), data.size(), static_cast<off_t>(offset));
            if (n < 0) {
                if (errno == EINTR) continue;
                io_failure("WAL write");
            }
            if (n == 0) throw std::runtime_error("WAL write stalled");
            offset += static_cast<std::size_t>(n);
            data.remove_prefix(static_cast<std::size_t>(n));
        }
    }

private:
    struct stat status() const {
        struct stat st{};
        if (::fstat(fd_, &st) < 0) io_failure("WAL stat");
        return st;
    }

    static void sync_fd(int fd) {
        while (::fsync(fd) < 0) {
            if (errno != EINTR) io_failure("WAL fsync");
        }
    }

    int fd_;
#endif
};

WalRecovery scan(const File& file, std::uint64_t limit,
                 const std::function<void(const WalRecord&)>& visitor = {}) {
    WalRecovery result{};
    auto& offset = result.valid_bytes;
    while (offset < limit) {
        const auto remaining = limit - offset;
        const auto raw = file.read(offset, std::min<std::uint64_t>(header_size, remaining));
        const std::string_view header(raw);
        const auto length = read_le(header.substr(4 > raw.size() ? raw.size() : 4, 4));
        if (length > Wal::max_payload) throw WalCorruption(offset, "length exceeds limit");
        const auto crc = header.size() <= 16 ? 0 : read_le(header.substr(16, 4));
        const auto sequence = result.records + 1;
        // Even a short header must match every available magic, sequence
        // and checksum byte. Do not silently truncate unrelated data.
        const auto expected = make_header(sequence, static_cast<std::uint32_t>(length),
                                          static_cast<std::uint32_t>(crc));
        if (!expected.starts_with(header)) throw WalCorruption(offset, "invalid header or sequence");
        if (remaining < header_size + length) break;
        auto payload = file.read(offset + header_size, static_cast<std::size_t>(length));
        if (crc32c(payload) != crc) throw WalCorruption(offset, "payload CRC mismatch");
        const auto footer_start = offset + header_size + length;
        const auto footer = file.read(footer_start, std::min<std::uint64_t>(footer_size, limit - footer_start));
        if (!make_footer(header, payload).starts_with(footer)) {
            throw WalCorruption(offset, "frame CRC or commit marker mismatch");
        }
        if (footer.size() != footer_size) break;
        if (visitor) visitor(WalRecord{sequence, std::move(payload)});
        ++result.records;
        offset = footer_start + footer_size;
    }
    result.torn_bytes = limit - offset;
    return result;
}

} // namespace

std::uint32_t crc32c(std::string_view bytes, std::uint32_t previous) noexcept {
    auto crc = ~previous;
    for (unsigned char byte : bytes) crc = crc_table[(crc ^ byte) & 0xff] ^ (crc >> 8);
    return ~crc;
}

WalCorruption::WalCorruption(std::uint64_t offset, const std::string& reason)
    : std::runtime_error("WAL corruption at byte " + std::to_string(offset) + ": " + reason),
      offset_(offset) {}

class Wal::Impl {
public:
    Impl(const std::filesystem::path& path, Mode mode)
        : writable(mode == Mode::recover), file(path, writable),
          initial(scan(file, file.length())), end(initial.valid_bytes), count(initial.records) {
        if (writable && initial.torn_bytes) {
            file.truncate(end);
            file.sync();
        }
    }

    const bool writable;
    File file;
    const WalRecovery initial;
    mutable std::mutex mutex;
    std::uint64_t end;
    std::uint64_t count;
    bool poisoned = false;

    void require_healthy() const {
        if (poisoned) throw std::logic_error("WAL requires recovery after a failed append");
    }
};

Wal::Wal(const std::filesystem::path& path, Mode mode) {
    if (path.empty() || path.native().find(std::filesystem::path::value_type{}) !=
                        std::filesystem::path::string_type::npos) {
        throw std::invalid_argument("Invalid WAL path");
    }
    impl_ = std::make_unique<Impl>(path, mode);
}

Wal::~Wal() = default;

WalRecovery Wal::recovery() const noexcept { return impl_->initial; }

std::uint64_t Wal::size() const {
    std::lock_guard guard(impl_->mutex);
    impl_->require_healthy();
    return impl_->count;
}

std::uint64_t Wal::append(std::string_view payload) {
    if (payload.size() > max_payload) throw std::length_error("WAL payload exceeds limit");
    auto& state = *impl_;
    std::lock_guard guard(state.mutex);
    state.require_healthy();
    if (!state.writable) throw std::logic_error("Cannot append during inspection");
    const auto length = frame_overhead + payload.size();
    if (state.end > std::numeric_limits<std::int64_t>::max() - length) {
        throw std::length_error("WAL file offset exhausted");
    }
    auto frame = make_header(state.count + 1, static_cast<std::uint32_t>(payload.size()),
                             crc32c(payload));
    const auto footer = make_footer(frame, payload);
    frame.reserve(length);
    frame.append(payload);
    frame.append(footer);
    state.poisoned = true;
    if (state.file.length() != state.end) throw WalCorruption(state.end, "external resize");
    state.file.write(state.end, frame);
    state.file.sync();
    state.end += length;
    state.poisoned = false;
    return ++state.count;
}

void Wal::visit(const std::function<void(const WalRecord&)>& visitor) const {
    if (!visitor) throw std::invalid_argument("Missing WAL visitor");
    std::uint64_t limit;
    {
        std::lock_guard guard(impl_->mutex);
        impl_->require_healthy();
        limit = impl_->end;
    }
    const auto seen = scan(impl_->file, limit, visitor);
    if (seen.torn_bytes != 0) throw WalCorruption(seen.valid_bytes, "committed prefix changed");
}

std::vector<WalRecord> Wal::replay() const {
    std::vector<WalRecord> result;
    visit([&](const WalRecord& record) { result.push_back(record); });
    return result;
}

} // namespace swarmos
