// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/cow_fs.hpp"
#include "storage/wal.hpp"

#include <array>
#include <cerrno>
#include <charconv>
#include <csignal>
#include <cstdint>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <limits>
#include <map>
#include <random>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <system_error>
#include <vector>

#include <fcntl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

namespace {
namespace fs = std::filesystem;
using namespace swarmos;
using Seed = std::uint64_t;

struct Options {
    Seed seed = 1;
    Seed count = 16;
};

[[noreturn]] void fail(std::string_view why) {
    throw std::runtime_error(std::string(why));
}

void require(bool ok, std::string_view why) {
    if (!ok) fail(why);
}

void checked(int result, const char* operation) {
    if (result < 0) throw std::system_error(errno, std::generic_category(), operation);
}

Options options(int argc, char** argv) {
    Options result;
    std::set<std::string_view> assigned;
    for (int i = 1; i < argc; i += 2) {
        const std::string_view name(argv[i]);
        require(i + 1 < argc && assigned.insert(name).second, "Missing or duplicate option");
        const std::string_view raw(argv[i+1]);
        Seed n{};
        const auto end = raw.data() + raw.size();
        auto [ptr, ec] = std::from_chars(raw.data(), end, n);
        require(ec == std::errc{} && ptr == end, "Expected unsigned decimal value");
        if (name == "--seed") result.seed = n;
        else if (name == "--seeds") result.count = n;
        else fail("Unknown option");
    }
    require(result.count && result.count <= 100000, "Invalid seed count");
    require(result.count - 1 <= std::numeric_limits<Seed>::max() - result.seed,
            "Seed interval overflow");
    return result;
}

struct Scratch {
    fs::path base;
    Scratch() {
        char path[] = "/tmp/swarmos-dst-storage-XXXXXX";
        require(::mkdtemp(path) != nullptr, "Cannot create test directory");
        base = path;
    }
    ~Scratch() {
        std::error_code ec;
        fs::remove_all(base, ec);
    }
    Scratch(const Scratch&) = delete;
    Scratch& operator=(const Scratch&) = delete;
};

std::string read_file(const fs::path& path) {
    std::ifstream input;
    input.exceptions(std::ios::failbit | std::ios::badbit);
    input.open(path, std::ios::binary);
    return {std::istreambuf_iterator<char>(input), std::istreambuf_iterator<char>()};
}

void write_file(const fs::path& path, std::string_view data) {
    std::ofstream output;
    output.exceptions(std::ios::failbit | std::ios::badbit);
    output.open(path, std::ios::binary | std::ios::trunc);
    output.write(data.data(), static_cast<std::streamsize>(data.size()));
    output.close();
}

std::string bytes(std::mt19937_64& random, std::size_t size) {
    std::string out(size, '\0');
    for (auto& c : out) c = static_cast<char>(random() & 255);
    return out;
}

// This model is built from intended writes, never from the stored manifest.
// Names, contents, topology, permissions and timestamps must all match.
enum class Type { directory, file, symlink, alias };
struct Node {
    Type type;
    std::string value;
    mode_t mode;
    long nanos;
    bool operator==(const Node&) const = default;
};
using Tree = std::map<std::string, Node>;
constexpr long epoch = 1700000000;

Tree baseline(std::mt19937_64& random) {
    const auto nanos = [&] { return static_cast<long>(random() % 1000000000); };
    const Node document{Type::file, bytes(random, 1 + random() % 8192), 0640, nanos()};
    return {
        {".", {Type::directory, {}, 0700, nanos()}},
        {".settings", {Type::file, bytes(random, 37), 0600, nanos()}},
        {"empty", {Type::directory, {}, 0700, nanos()}},
        {"main", document},
        {"mirror", {Type::alias, "main", document.mode, document.nanos}},
        {"sub", {Type::directory, {}, 0750, nanos()}},
        {"sub/link", {Type::symlink, "../main", 0777, nanos()}},
        {"sub/removed", {Type::file, "", 0600, nanos()}}
    };
}

Tree revision(const Tree& before, std::mt19937_64& random) {
    Tree next = before;
    next.erase("sub/removed");
    next.erase("empty");
    auto& main = next.at("main");
    main.value += bytes(random, 1 + random() % 4096);
    main.nanos = (main.nanos + 1) % 1000000000;
    main.mode = 0700;
    next.at("mirror") = {Type::file, before.at("main").value, 0600, main.nanos};
    next.at("sub/link").value = "../../outside";
    next.emplace("sub/new item", Node{Type::file, bytes(random, 321), 0644, main.nanos});
    next.at("sub").mode = 0700;
    next.at(".").nanos = (next.at(".").nanos + 2) % 1000000000;
    return next;
}

void write_tree(const fs::path& dir, const Tree& model) {
    for (const auto& [name, entry] : model) {
        const auto path = dir / name;
        switch (entry.type) {
        case Type::directory:
            require(fs::create_directory(name == "." ? dir : path), "Directory already exists");
            break;
        case Type::file: write_file(path, entry.value); break;
        case Type::alias: fs::create_hard_link(dir / entry.value, path); break;
        case Type::symlink: fs::create_symlink(entry.value, path); break;
        }
    }
    for (const auto& [name, entry] : model) {
        const auto path = dir / name;
        if (entry.type != Type::symlink) checked(::chmod(path.c_str(), entry.mode), "chmod");
        const timespec times[] = {{0, UTIME_OMIT}, {epoch, entry.nanos}};
        checked(::utimensat(AT_FDCWD, path.c_str(), times, AT_SYMLINK_NOFOLLOW), "set mtime");
    }
}

void verify_tree(const fs::path& dir, const Tree& model) {
    std::set<std::string> observed{"."};
    for (const auto& file : fs::recursive_directory_iterator(dir)) {
        const auto name = file.path().lexically_relative(dir).native();
        require(observed.insert(name).second, "Repeated directory entry");
    }
    require(observed.size() == model.size(), "Unexpected restored tree size");
    std::set<ino_t> inodes;
    for (const auto& [name, entry] : model) {
        require(observed.contains(name), "Restored tree misses an entry");
        const auto path = dir / name;
        struct stat info{};
        checked(::lstat(path.c_str(), &info), "lstat");
        require((info.st_mode & 0777) == entry.mode, "Mode drift");
        require(info.st_mtim.tv_sec == epoch && info.st_mtim.tv_nsec == entry.nanos,
                "Timestamp drift");
        switch (entry.type) {
        case Type::directory:
            require(S_ISDIR(info.st_mode), "Directory type drift");
            break;
        case Type::file:
            require(S_ISREG(info.st_mode) && inodes.insert(info.st_ino).second,
                    "Unexpected hard link or file type");
            require(read_file(path) == entry.value, "File bytes changed");
            break;
        case Type::alias:
            require(S_ISREG(info.st_mode) && fs::equivalent(path, dir / entry.value),
                    "Hard link not preserved");
            break;
        case Type::symlink:
            require(S_ISLNK(info.st_mode) && fs::read_symlink(path).native() == entry.value,
                    "Symlink target drift");
            break;
        }
    }
}

struct Measurements {
    std::uint64_t torn = 0;
    std::uint64_t torn_bytes = 0;
    std::uint64_t complete = 0;
    std::uint64_t corrupt = 0;
    std::uint64_t rollback = 0;
    std::uint64_t refused = 0;
    std::uint64_t isolated = 0;
};

// The process receives an exact file length limit. Its final append either
// writes a prefix and fails with EFBIG or commits before abrupt termination.
// No destructor runs. This models writer loss, not controller power loss.
void interrupted_writer(const fs::path& path, const std::string& root,
                        std::uint64_t boundary, bool expect_commit) {
    const auto child = ::fork();
    checked(child, "fork");
    if (child == 0) {
        try {
            Wal writer(path);
            if (::signal(SIGXFSZ, SIG_IGN) == SIG_ERR) ::_exit(71);
            const rlimit limit{boundary, boundary};
            if (::setrlimit(RLIMIT_FSIZE, &limit)) ::_exit(72);
            try {
                const auto next = writer.append(root);
                ::_exit(expect_commit && next == 2 ? 0 : 73);
            } catch (const std::system_error& error) {
                ::_exit(!expect_commit && error.code().value() == EFBIG ? 0 : 74);
            }
        } catch (...) {
            ::_exit(75);
        }
    }
    int status = 0;
    pid_t collected;
    do {
        collected = ::waitpid(child, &status, 0);
    } while (collected < 0 && errno == EINTR);
    checked(collected, "waitpid");
    if (!WIFEXITED(status) || WEXITSTATUS(status) != 0) {
        throw std::runtime_error("Fault injector failed with wait status " + std::to_string(status));
    }
}

void recover(const fs::path& path, const std::array<std::string, 2>& roots,
             std::uint64_t cut, const fs::path& workspace, const CowFs& store,
             const std::array<Tree, 2>& models, Measurements& totals) {
    constexpr auto frame = Wal::frame_overhead + 64;
    const auto complete = cut == frame;
    const auto expected = complete ? 2u : 1u;
    require(Wal(path).append(roots[0]) == 1, "First journal record missing");
    interrupted_writer(path, roots[1], frame + cut, complete);
    require(fs::file_size(path) == frame + cut, "Unexpected injected write length");
    const auto saved = read_file(path);
    const WalRecovery wanted{expected, frame * expected, complete ? 0 : cut};
    {
        const Wal observer(path, Wal::Mode::inspect);
        require(observer.recovery() == wanted, "Inspection reported wrong boundary");
    }
    require(read_file(path) == saved, "Read-only inspection mutated journal");
    const auto fresh = std::string("restart") + std::to_string(cut);
    {
        Wal log(path);
        require(log.recovery() == wanted, "Recovery lost or invented a frame");
        require(read_file(path) == saved.substr(0, wanted.valid_bytes), "Wrong recovered prefix");
        const auto records = log.replay();
        require(records.size() == expected, "Incorrect replay size");
        for (unsigned i = 0; i < expected; ++i) {
            require(records[i] == WalRecord{i+1, roots[i]}, "Replayed incorrect root");
        }
        write_file(workspace / "uncommitted", "not in the snapshot");
        store.restore(records.back().payload);
        verify_tree(workspace, models[expected-1]);
        ++totals.rollback;
        require(log.append(fresh) == expected + 1, "Sequence gap after recovery");
    }
    const Wal reopened(path, Wal::Mode::inspect);
    require(reopened.recovery().torn_bytes == 0 && reopened.replay().back() ==
            WalRecord{expected+1, fresh}, "Recovery was not durable across reopen");
    if (complete) ++totals.complete;
    else {
        ++totals.torn;
        totals.torn_bytes += cut;
    }
}

void corrupt_frames(const fs::path& path, std::mt19937_64& random, Measurements& totals) {
    const auto valid = read_file(path);
    constexpr auto frame = Wal::frame_overhead + 64;
    for (unsigned region = 0; region < 3; ++region) {
        const auto start = (random() % 2) * frame;
        const auto offset = region == 0 ? random() % 24 :
                            region == 1 ? 24 + random() % 64 : 88 + random() % 8;
        auto damaged = valid;
        damaged.at(start + offset) ^= static_cast<char>(1u << (random() % 8));
        write_file(path, damaged);
        bool refused = false;
        try {
            Wal rejected(path);
        } catch (const WalCorruption& error) {
            refused = error.offset() == start;
        }
        require(refused && read_file(path) == damaged, "Corruption was accepted or discarded");
        ++totals.corrupt;
    }
}

void rollback_faults(const CowFs& store, const fs::path& workspace, const Tree& current,
                     const std::string& root, std::mt19937_64& random, Measurements& totals) {
    std::string digest;
    for (const auto& item : store.list(root)) {
        if (item.path == "main") digest = item.digest;
    }
    require(digest.size() == 64, "Missing baseline blob");
    const auto manifest = store.store() / ("root-" + root);
    const auto blob = store.store() / ("blob-" + digest);
    for (const auto& file : {manifest, blob}) {
        const auto good = read_file(file);
        require(!good.empty(), "Unexpected empty protected object");
        auto bad = good;
        bad[random() % bad.size()] ^= 1;
        checked(::chmod(file.c_str(), 0600), "open for fault injection");
        write_file(file, bad);
        bool refused = false;
        try {
            store.restore(root);
        } catch (const std::runtime_error&) {
            refused = true;
        }
        require(refused, "Damaged snapshot published");
        verify_tree(workspace, current);
        ++totals.refused;
        write_file(file, good);
        checked(::chmod(file.c_str(), 0400), "reseal object");
        store.verify(root);
    }
}

void simulate(Seed seed, Measurements& totals, std::string& phase) {
    phase = "setup";
    Scratch scratch;
    std::mt19937_64 random(seed);
    const auto workspace = scratch.base / "workspace";
    const auto outside = scratch.base / "outside";
    const auto guard = bytes(random, 17);
    write_file(outside, guard);
    std::array<Tree, 2> models;
    models[0] = baseline(random);
    models[1] = revision(models[0], random);
    write_tree(workspace, models[0]);
    verify_tree(workspace, models[0]);
    CowFs store(workspace, scratch.base / "store");
    phase = "capture";
    std::array<std::string, 2> roots;
    roots[0] = store.snapshot();
    fs::rename(workspace, scratch.base / "retired");
    write_tree(workspace, models[1]);
    verify_tree(workspace, models[1]);
    roots[1] = store.snapshot();
    require(roots[0] != roots[1], "Distinct versions share a root");
    phase = "manifest-diff";
    std::set<std::string> delta;
    for (const auto& [name, node] : models[0]) {
        auto it = models[1].find(name);
        if (it == models[1].end() || it->second != node) delta.insert(name);
    }
    for (const auto& [name, node] : models[1]) {
        if (!models[0].contains(name)) delta.insert(name);
    }
    for (const auto& change : store.diff(roots[0], roots[1])) {
        require(delta.erase(change.path) == 1, "Unexpected diff entry");
        require(change.before.has_value() == models[0].contains(change.path) &&
                change.after.has_value() == models[1].contains(change.path), "Incorrect diff kind");
    }
    require(delta.empty(), "Incomplete workspace diff");
    phase = "restore-integrity";
    rollback_faults(store, workspace, models[1], roots[0], random, totals);
    constexpr auto frame = Wal::frame_overhead + 64;
    const std::array<std::uint64_t, 4> cuts{1 + random() % 23, 24 + random() % 64,
                                            88 + random() % 8, frame};
    for (const auto cut : cuts) {
        phase = "writer-cut-" + std::to_string(cut);
        const auto journal = scratch.base / ("wal-" + std::to_string(cut));
        recover(journal, roots, cut, workspace, store, models, totals);
        if (cut == frame) {
            phase = "wal-corruption";
            corrupt_frames(journal, random, totals);
        }
    }
    phase = "copy-isolation";
    write_file(workspace / "main", bytes(random, 61));
    store.verify(roots[0]);
    store.verify(roots[1]);
    store.restore(roots[0]);
    verify_tree(workspace, models[0]);
    require(store.snapshot() == roots[0], "Restored root is not canonical");
    require(read_file(outside) == guard, "External symlink target was modified");
    ++totals.isolated;
}
} // namespace

int main(int argc, char** argv) {
    Seed active = 0;
    std::string phase = "arguments";
    try {
        const auto run = options(argc, argv);
        Measurements totals;
        Seed passed = 0;
        for (; passed < run.count; ++passed) {
            active = run.seed + passed;
            simulate(active, totals, phase);
        }
        std::cout << R"({"suite":"dst_storage","seed":)" << run.seed
                  << R"(,"seeds":)" << run.count << R"(,"passed":)" << passed
                  << R"(,"torn_writes":)" << totals.torn
                  << R"(,"discarded_bytes":)" << totals.torn_bytes
                  << R"(,"complete_writes":)" << totals.complete
                  << R"(,"rejected_frames":)" << totals.corrupt
                  << R"(,"journal_rollbacks":)" << totals.rollback
                  << R"(,"rejected_restores":)" << totals.refused
                  << R"(,"isolation_checks":)" << totals.isolated << "}\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "dst_storage seed=" << active << " phase=" << phase
                  << " error=" << error.what() << '\n';
        return 1;
    }
}
