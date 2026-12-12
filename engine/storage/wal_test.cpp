// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/wal.hpp"

#include <atomic>
#include <chrono>
#include <fstream>
#include <iterator>
#include <random>
#include <thread>
#include <utility>

#ifndef _WIN32
#include <csignal>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
#endif

namespace {
namespace fs = std::filesystem;
using swarmos::Wal;
using swarmos::WalCorruption;
using swarmos::WalRecord;
using swarmos::WalRecovery;
using swarmos::crc32c;

struct Scratch {
    fs::path root;
    Scratch() {
        const auto stamp = std::chrono::steady_clock::now().time_since_epoch().count();
        root = fs::temp_directory_path() / ("swarmos-wal-" + std::to_string(stamp)
                                        + "-" + std::to_string(std::random_device{}()));
        assert(fs::create_directory(root));
    }
    ~Scratch() {
        std::error_code ec;
        fs::remove_all(root, ec);
        assert(!ec);
    }
};

template <typename Error, typename F>
void expect(F&& action) {
    try {
        action();
    } catch (const Error&) {
        return;
    }
    assert(false && "Expected exception");
}

std::string read_file(const fs::path& path) {
    std::ifstream in(path, std::ios::binary);
    assert(in);
    return {std::istreambuf_iterator<char>(in), std::istreambuf_iterator<char>()};
}

void replace_file(const fs::path& path, std::string_view bytes) {
    std::ofstream out(path, std::ios::binary | std::ios::trunc);
    out.write(bytes.data(), static_cast<std::streamsize>(bytes.size()));
    out.close();
    assert(out.good());
}

void checksums() {
    assert(crc32c("") == 0);
    assert(crc32c("123456789") == 0xe3069283u);
    assert(crc32c(std::string(32, '\0')) == 0x8a9136aau);
    assert(crc32c(std::string(32, static_cast<char>(0xff))) == 0x62a8ab43u);
    std::string bytes;
    for (unsigned i = 0; i < 256; ++i) bytes.push_back(static_cast<char>(i));
    const std::string_view view(bytes);
    const auto expected = crc32c(view);
    for (std::size_t i = 0; i <= bytes.size(); ++i) {
        assert(crc32c(view.substr(i), crc32c(view.substr(0, i))) == expected);
    }
}

void lifecycle(const fs::path& path) {
    expect<std::system_error>([&] { Wal absent(path, Wal::Mode::inspect); });
    assert(!fs::exists(path));
    expect<std::invalid_argument>([] { Wal empty(""); });
    expect<std::invalid_argument>([&] {
        auto bad = path.native();
        bad.push_back(0);
        Wal invalid(bad);
    });
    const std::string binary("x\0\xff", 3);
    {
        Wal log(path);
        assert(log.recovery() == WalRecovery{});
        assert(log.replay().empty());
        expect<std::system_error>([&] { Wal second(path); });
        expect<std::system_error>([&] { Wal inspector(path, Wal::Mode::inspect); });
        assert(log.append("") == 1);
        assert(log.append(binary) == 2);
        assert(log.size() == 2);
        expect<std::length_error>([&] { log.append(std::string(Wal::max_payload + 1, 'a')); });
        assert(log.size() == 2);
        expect<std::invalid_argument>([&] { log.visit({}); });
        std::size_t visits = 0;
        log.visit([&](const WalRecord& record) {
            assert(record.sequence == ++visits);
            if (visits == 1) assert(log.append("after") == 3);
        });
        assert(visits == 2);
        assert(log.size() == 3);
        assert(log.recovery() == WalRecovery{});
    }
    const auto bytes = read_file(path);
    assert(bytes.size() == Wal::frame_overhead * 3 + 8);
    assert(bytes.substr(0, 4) == "SWL1");
    assert(bytes.substr(4, 4) == std::string(4, 0));
    assert(bytes.substr(8, 8) == std::string("\1\0\0\0\0\0\0\0", 8));
    assert(bytes.substr(28, 4) == "END1");
    {
        Wal reader(path, Wal::Mode::inspect);
        Wal other(path, Wal::Mode::inspect);
        expect<std::system_error>([&] { Wal writer(path); });
        expect<std::logic_error>([&] { reader.append("denied"); });
        const std::vector<WalRecord> expected{{1, ""}, {2, binary}, {3, "after"}};
        assert(reader.replay() == expected);
        assert(other.replay() == expected);
    }
    assert(bytes == read_file(path));
    {
        Wal log(path);
        assert((log.recovery() == WalRecovery{3, bytes.size(), 0}));
        assert(log.append("four") == 4);
    }
}

void short_writes(const fs::path& path) {
    const std::string first("stable");
    const std::string second("torn\0write", 10);
    {
        Wal log(path);
        log.append(first);
        log.append(second);
    }
    const auto bytes = read_file(path);
    const auto boundary = first.size() + Wal::frame_overhead;
    for (std::size_t n = 0; n <= bytes.size(); ++n) {
        const auto cut = bytes.substr(0, n);
        replace_file(path, cut);
        const std::size_t count = (n >= boundary) + (n == bytes.size());
        const auto durable = count == 2 ? bytes.size() : count == 1 ? boundary : 0;
        const WalRecovery expected{count, durable, n - durable};
        std::vector<WalRecord> prefix{{1, first}, {2, second}};
        prefix.resize(count);
        {
            Wal inspector(path, Wal::Mode::inspect);
            assert(inspector.recovery() == expected);
            assert(inspector.replay() == prefix);
        }
        assert(read_file(path) == cut);
        {
            Wal log(path);
            assert(log.recovery() == expected);
            assert(log.replay() == prefix);
        }
        assert(read_file(path) == bytes.substr(0, durable));
        {
            Wal reopened(path);
            assert(reopened.recovery().torn_bytes == 0);
            assert(reopened.append("next") == count + 1);
        }
        prefix.push_back({count + 1, "next"});
        assert(Wal(path).replay() == prefix);
    }
}

void reject_corruption(const fs::path& path) {
    {
        Wal log(path);
        log.append("one");
        log.append("two");
        log.append("three");
    }
    const auto bytes = read_file(path);
    auto damaged = [&](const std::string& input, std::uint64_t offset) {
        replace_file(path, input);
        try {
            Wal log(path);
            assert(false && "corrupt WAL accepted");
        } catch (const WalCorruption& e) {
            assert(e.offset() == offset);
        }
        assert(read_file(path) == input);
        expect<WalCorruption>([&] { Wal inspect(path, Wal::Mode::inspect); });
    };
    constexpr auto stride = Wal::frame_overhead + 3;
    for (std::size_t pos = 0; pos < bytes.size(); ++pos) {
        auto copy = bytes;
        copy[pos] ^= 1;
        damaged(copy, pos < stride ? 0 : pos < 2 * stride ? stride : 2 * stride);
    }
    // Even self-consistent CRCs do not allow a sequence jump or duplicate.
    damaged(bytes.substr(stride), 0);
    damaged(bytes + bytes, bytes.size());
    damaged(bytes + "SWR", bytes.size());
    damaged(bytes + "garbage", bytes.size());
    damaged(bytes.substr(0, stride) + bytes.substr(2 * stride), stride);
    auto bad_partial = bytes.substr(0, stride - 1);
    bad_partial.back() ^= 1;
    damaged(bad_partial, 0);
}

void concurrent_appends(const fs::path& path) {
    constexpr std::size_t threads = 4;
    constexpr std::size_t per_thread = 24;
    std::vector<WalRecord> reference(threads * per_thread);
    {
        Wal log(path);
        std::vector<std::jthread> writers;
        std::atomic<bool> begin{false};
        for (unsigned id = 0; id < threads; ++id) {
            writers.emplace_back([&, id] {
                begin.wait(false);
                std::mt19937 rng(73 + id);
                for (std::size_t i = 0; i < per_thread; ++i) {
                    std::string payload(rng() % 4096, 0);
                    for (auto& c : payload) c = static_cast<char>(rng());
                    const auto seq = log.append(payload);
                    assert(seq >= 1 && seq <= reference.size());
                    reference[seq - 1] = {seq, std::move(payload)};
                    if (i % 7 == 0) {
                        std::uint64_t seen = 0;
                        log.visit([&](const WalRecord& r) { assert(r.sequence == ++seen); });
                        assert(seen >= seq);
                    }
                }
            });
        }
        begin.store(true);
        begin.notify_all();
        writers.clear();
        assert(log.size() == reference.size());
        assert(log.replay() == reference);
    }
    assert(Wal(path, Wal::Mode::inspect).replay() == reference);
}

#ifndef _WIN32
void interrupted_append(const fs::path& path) {
    // Force a real short pwrite, followed by EFBIG. Exit without destructors.
    const auto child = ::fork();
    assert(child >= 0);
    if (child == 0) {
        Wal log(path);
        assert(log.append("saved") == 1);
        assert(::signal(SIGXFSZ, SIG_IGN) != SIG_ERR);
        constexpr rlim_t max_bytes = Wal::frame_overhead + 5 + 27;
        const rlimit bounds{max_bytes, max_bytes};
        assert(::setrlimit(RLIMIT_FSIZE, &bounds) == 0);
        expect<std::system_error>([&] { log.append("interrupted"); });
        expect<std::logic_error>([&] { log.append("retry"); });
        expect<std::logic_error>([&] { (void)log.replay(); });
        ::_exit(0);
    }
    int status = 0;
    assert(::waitpid(child, &status, 0) == child);
    assert(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    Wal recovered(path);
    assert((recovered.recovery() == WalRecovery{1, Wal::frame_overhead + 5, 27}));
    assert((recovered.replay() == std::vector<WalRecord>{{1, "saved"}}));
    assert(recovered.append("continued") == 2);
}
#endif
} // namespace

int main() {
    Scratch scratch;
    checksums();
    lifecycle(scratch.root / "lifecycle");
    short_writes(scratch.root / "short");
    reject_corruption(scratch.root / "corrupt");
    concurrent_appends(scratch.root / "concurrent");
#ifndef _WIN32
    interrupted_append(scratch.root / "interrupted");
    const auto link = scratch.root / "link";
    fs::create_symlink(scratch.root / "lifecycle", link);
    expect<std::system_error>([&] { Wal unsafe(link); });
#endif
}
