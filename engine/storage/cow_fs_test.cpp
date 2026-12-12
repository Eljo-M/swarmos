// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/cow_fs.hpp"

#undef NDEBUG
#include <cassert>

#include <algorithm>
#include <array>
#include <atomic>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <stdexcept>
#include <string>
#include <sys/stat.h>
#include <thread>
#include <unistd.h>

namespace {
namespace fs = std::filesystem;
using namespace swarmos;

class Temp {
public:
    fs::path base;
    Temp() {
        char pattern[] = "/tmp/swarmos-cow-XXXXXX";
        auto* result = mkdtemp(pattern);
        assert(result);
        base = result;
    }
    ~Temp() { fs::remove_all(base); }
};

void write_file(const fs::path& file, std::string_view bytes) {
    std::ofstream out;
    out.exceptions(std::ios::failbit | std::ios::badbit);
    out.open(file, std::ios::binary | std::ios::trunc);
    out.write(bytes.data(), bytes.size());
    out.close();
}

std::string read_file(const fs::path& file) {
    std::ifstream input(file, std::ios::binary);
    assert(input);
    return std::string(std::istreambuf_iterator<char>(input), {});
}

template<class Operation>
void rejects(Operation op) {
    bool failed = false;
    try { op(); } catch (const std::exception&) { failed = true; }
    assert(failed);
}

std::size_t count_objects(const fs::path& path, std::string_view prefix) {
    std::size_t count = 0;
    for (const auto& item : fs::directory_iterator(path))
        if (item.path().filename().string().starts_with(prefix)) ++count;
    return count;
}

void round_trip() {
    Temp tmp;
    const auto work = tmp.base / "workspace";
    const auto external = tmp.base / "external";
    fs::create_directories(work / "nested/empty");
    fs::create_directory(external);
    write_file(external / "marker", "outside");
    fs::create_directory_symlink(external, work / "alias");
    fs::create_symlink("../missing", work / "dangling");
    const std::string binary = std::string("a\0b", 3) + std::string(200000, '\xff');
    write_file(work / "nested/x", binary);
    fs::create_hard_link(work / "nested/x", work / "twin");
    write_file(work / "copy", binary);
    write_file(work / ".env", "");
    write_file(work / "line\nbreak", "two\nlines");
    assert(chmod((work / "nested/x").c_str(), 0751) == 0);
    assert(chmod((work / "nested").c_str(), 0555) == 0);
    CowFs store(work);
    const auto a = store.snapshot();
    assert(a.size() == 64);
    assert(store.snapshot() == a);
    store.verify(a);
    assert(store.list(a).size() == 10);
    assert(count_objects(store.store(), "blob-") == 3);
    assert(count_objects(store.store(), "root-") == 1);
    assert(store.diff(a, a).empty());
    write_file(work / "twin", "mutated");
    fs::remove(work / ".env");
    fs::remove(work / "alias");
    fs::create_directory(work / "alias");
    write_file(work / "alias/new", "new");
    const auto b = store.snapshot();
    assert(a != b);
    auto changes = store.diff(a, b);
    auto delta = [&](std::string_view path) -> const SnapshotChange& {
        const auto it = std::find_if(changes.begin(), changes.end(), [&](const auto& c) { return c.path == path; });
        assert(it != changes.end());
        return *it;
    };
    assert(!delta(".env").after && !delta("alias/new").before);
    assert(delta("alias").before->kind == SnapshotKind::symlink);
    assert(delta("alias").after->kind == SnapshotKind::directory);
    assert(delta("twin").after->kind == SnapshotKind::hardlink);
    assert(delta("nested/x").before->digest != delta("nested/x").after->digest);
    // Reopen using the default store rather than relying on process state.
    CowFs(work).restore(a);
    assert(store.snapshot() == a);
    assert(fs::equivalent(work / "twin", work / "nested/x"));
    assert(!fs::equivalent(work / "twin", work / "copy"));
    assert(fs::is_empty(work / "nested/empty"));
    assert(fs::read_symlink(work / "alias") == external);
    assert(fs::read_symlink(work / "dangling") == "../missing");
    assert(read_file(work / "twin") == binary);
    assert(fs::is_empty(work / ".env"));
    assert((fs::status(work / "nested/x").permissions() & fs::perms::mask) == fs::perms(0751));
    store.restore(b);
    assert(store.snapshot() == b);
    assert(read_file(work / "nested/x") == "mutated");
    assert(read_file(work / "copy") == binary);
    assert(read_file(external / "marker") == "outside");
    assert(count_objects(store.store(), ".txn-") == 0);
    assert(chmod((work / "nested").c_str(), 0755) == 0);
}

void corruption() {
    Temp tmp;
    const auto work = tmp.base / "workspace";
    fs::create_directory(work);
    write_file(work / "a", "abc");
    write_file(work / "z", "xyz");
    CowFs store(work, tmp.base / "storage");
    const auto a = store.snapshot();
    const auto blob = store.store() / ("blob-" + store.list(a).back().digest);
    const auto manifest = store.store() / ("root-" + a);
    assert(chmod(blob.c_str(), 0600) == 0);
    write_file(blob, "bad");
    rejects([&] { store.verify(a); });
    rejects([&] { (void)store.snapshot(); });
    write_file(work / "a", "survivor");
    rejects([&] { store.restore(a); });
    assert(read_file(work / "a") == "survivor");
    assert(count_objects(store.store(), ".txn-") == 0);
    fs::remove(blob);
    fs::create_symlink(work / "z", blob);
    rejects([&] { store.restore(a); });
    fs::remove(blob);
    rejects([&] { store.restore(a); });
    assert(chmod(manifest.c_str(), 0600) == 0);
    write_file(manifest, "other data");
    rejects([&] { (void)store.list(a); });
    rejects([&] { store.restore(a); });
    assert(read_file(work / "a") == "survivor");
}

void boundaries() {
    Temp tmp;
    const auto work = tmp.base / "workspace";
    fs::create_directory(work);
    fs::create_directory_symlink(work, tmp.base / "link");
    rejects([&] { CowFs other(tmp.base / "link"); });
    rejects([&] { CowFs other(work, work / "inside"); });
    rejects([&] { CowFs other(work, tmp.base); });
    rejects([&] { CowFs other(work, tmp.base / "link"); });
    rejects([&] { CowFs other("/"); });
    CowFs store(work);
    auto root = store.snapshot();
    assert(store.list(root).size() == 1);
    for (const auto& bad : {std::string(""), std::string("../escape"), std::string(64, 'A'),
                            std::string(65, '0'), std::string(64, '0')})
        rejects([&] { store.restore(bad); });
    assert(mkfifo((work / "fifo").c_str(), 0600) == 0);
    rejects([&] { (void)store.snapshot(); });
    assert(count_objects(store.store(), "root-") == 1);
    fs::remove(work / "fifo");
    fs::create_directories(work / "dir");
    write_file(work / "dir/added", "erase");
    store.restore(root);
    assert(fs::is_empty(work));
    assert(store.snapshot() == root);
}

void concurrent_readers() {
    Temp tmp;
    const auto work = tmp.base / "workspace";
    fs::create_directory(work);
    CowFs store(work);
    write_file(work / "version", "old");
    const auto a = store.snapshot();
    write_file(work / "version", "new");
    const auto b = store.snapshot();
    std::atomic<bool> done{false};
    std::thread reader([&] {
        CowFs peer(work);
        do {
            auto observed = peer.snapshot();
            assert(observed == a || observed == b);
            peer.verify(observed);
        } while (!done.load());
    });
    for (unsigned i = 0; i < 12; ++i) store.restore(i % 2 == 0 ? a : b);
    done = true;
    reader.join();
    assert(store.snapshot() == b);
}

} // namespace

int main() {
    round_trip();
    corruption();
    boundaries();
    concurrent_readers();
}
