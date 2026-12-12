// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "storage/cow_fs.hpp"

#include <openssl/evp.h>
#include <openssl/rand.h>

#include <algorithm>
#include <array>
#include <bit>
#include <cerrno>
#include <cstring>
#include <dirent.h>
#include <fcntl.h>
#include <linux/fs.h>
#include <linux/openat2.h>
#include <map>
#include <memory>
#include <set>
#include <stdexcept>
#include <sys/file.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <system_error>
#include <unistd.h>
#include <utility>

namespace swarmos {
namespace {
namespace fs = std::filesystem;
using Entry = SnapshotEntry;
using Kind = SnapshotKind;
using Entries = std::vector<Entry>;
using Stat = struct stat;
constexpr auto max_manifest = 256u * 1024u * 1024u;
constexpr std::size_t max_entries = 1'000'000;
constexpr unsigned max_depth = 256;
constexpr std::string_view format = "SWCOW01\n";
constexpr int dir_flags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;

[[noreturn]] void fail(const char* context) {
    throw std::system_error(errno, std::generic_category(), context);
}

void checked(int rc, const char* context) {
    if (rc < 0) fail(context);
}

void valid(bool condition) {
    if (!condition) throw std::runtime_error("Invalid snapshot object or manifest");
}

class Fd {
public:
    explicit Fd(int fd) : fd_(fd) { checked(fd, "open snapshot path"); }
    Fd(Fd&& other) noexcept : fd_(std::exchange(other.fd_, -1)) {}
    Fd(const Fd&) = delete;
    Fd& operator=(const Fd&) = delete;
    ~Fd() { if (fd_ >= 0) ::close(fd_); }
    operator int() const noexcept { return fd_; }
    int detach() { return std::exchange(fd_, -1); }
private:
    int fd_;
};

// Each component comes either from readdir or a validated manifest. Kernel
// resolution also prevents races through replaced ancestors or bind mounts.
Fd child(int dir, const std::string& name, int flags = dir_flags) {
    open_how how{};
    how.flags = flags | O_CLOEXEC | O_NOFOLLOW;
    how.resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_XDEV;
    return Fd(static_cast<int>(syscall(SYS_openat2, dir, name.c_str(), &how, sizeof(how))));
}

Stat info(int fd) {
    Stat st{};
    checked(fstat(fd, &st), "stat snapshot file");
    return st;
}

Stat lookup(int dir, const std::string& name) {
    Stat st{};
    checked(fstatat(dir, name.c_str(), &st, AT_SYMLINK_NOFOLLOW), "stat workspace entry");
    return st;
}

void unchanged(const Stat& first, const Stat& second) {
    if (first.st_dev != second.st_dev || first.st_ino != second.st_ino ||
        first.st_mode != second.st_mode || first.st_size != second.st_size ||
        first.st_mtim.tv_sec != second.st_mtim.tv_sec ||
        first.st_mtim.tv_nsec != second.st_mtim.tv_nsec ||
        first.st_ctim.tv_sec != second.st_ctim.tv_sec ||
        first.st_ctim.tv_nsec != second.st_ctim.tv_nsec)
        throw std::runtime_error("Workspace changed during snapshot");
}

void flush(int fd) {
    while (fsync(fd) < 0) if (errno != EINTR) fail("flush snapshot");
}

void write_all(int fd, std::string_view bytes) {
    while (!bytes.empty()) {
        const auto n = write(fd, bytes.data(), bytes.size());
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) fail("write snapshot");
        if (n == 0) throw std::runtime_error("Short snapshot write");
        bytes.remove_prefix(static_cast<std::size_t>(n));
    }
}

template<class Visitor>
void read_all(int fd, Visitor visit) {
    std::array<char, 65536> buffer;
    for (;;) {
        const auto n = read(fd, buffer.data(), buffer.size());
        if (n < 0 && errno == EINTR) continue;
        if (n < 0) fail("read snapshot");
        if (n == 0) break;
        visit(std::string_view(buffer.data(), static_cast<std::size_t>(n)));
    }
}

std::string hex(const unsigned char* data, std::size_t size) {
    constexpr char digits[] = "0123456789abcdef";
    std::string result;
    result.reserve(size * 2);
    for (std::size_t i = 0; i < size; ++i) {
        result.push_back(digits[data[i] >> 4]);
        result.push_back(digits[data[i] & 15]);
    }
    return result;
}

class Sha256 {
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)> state_{EVP_MD_CTX_new(), EVP_MD_CTX_free};
public:
    Sha256() {
        if (!state_ || EVP_DigestInit_ex(state_.get(), EVP_sha256(), nullptr) != 1)
            throw std::runtime_error("SHA-256 initialization failed");
    }
    void append(std::string_view part) {
        if (EVP_DigestUpdate(state_.get(), part.data(), part.size()) != 1)
            throw std::runtime_error("SHA-256 update failed");
    }
    std::string finish() {
        std::array<unsigned char, 32> result{};
        unsigned n = 0;
        if (EVP_DigestFinal_ex(state_.get(), result.data(), &n) != 1 || n != result.size())
            throw std::runtime_error("SHA-256 finalization failed");
        return hex(result.data(), n);
    }
};

std::string hash(std::string_view bytes) {
    Sha256 h;
    h.append(bytes);
    return h.finish();
}

bool digest_ok(std::string_view digest) {
    return digest.size() == 64 && digest.find_first_not_of("0123456789abcdef") == std::string_view::npos;
}

std::string unique_name() {
    std::array<unsigned char, 16> data{};
    if (RAND_bytes(data.data(), data.size()) != 1)
        throw std::runtime_error("Snapshot nonce creation failed");
    return ".txn-" + hex(data.data(), data.size());
}

std::vector<std::string> names(int fd) {
    Fd dup = child(fd, ".");
    DIR* stream = fdopendir(dup);
    if (!stream) fail("read snapshot directory");
    dup.detach();
    auto close_dir = [](DIR* d) { closedir(d); };
    std::unique_ptr<DIR, decltype(close_dir)> guard(stream, close_dir);
    std::vector<std::string> result;
    for (;;) {
        errno = 0;
        const dirent* entry = readdir(stream);
        if (!entry) {
            if (errno) fail("enumerate snapshot directory");
            break;
        }
        const std::string_view name(entry->d_name);
        if (name != "." && name != "..") result.emplace_back(name);
        if (result.size() > max_entries) throw std::length_error("Too many snapshot entries");
    }
    std::sort(result.begin(), result.end());
    return result;
}

Fd lock_store(const fs::path& path, int operation) {
    Fd fd(open(path.c_str(), dir_flags));
    const auto st = info(fd);
    if (st.st_uid != geteuid() || (st.st_mode & 0077))
        throw std::invalid_argument("Snapshot store must be private to the current user");
    while (flock(fd, operation) < 0) if (errno != EINTR) fail("lock snapshot store");
    return fd;
}

Fd object(int store, const std::string& name) {
    auto fd = child(store, name, O_RDONLY | O_NONBLOCK);
    valid(S_ISREG(info(fd).st_mode));
    return fd;
}

std::string transfer(int source, int destination, std::uint64_t expected) {
    Sha256 digest;
    read_all(source, [&](std::string_view bytes) {
        valid(bytes.size() <= expected);
        expected -= bytes.size();
        if (destination >= 0) write_all(destination, bytes);
        digest.append(bytes);
    });
    valid(expected == 0);
    return digest.finish();
}

// Publication never overwrites an existing object. Validate duplicates too:
// a damaged object must not silently become part of another valid snapshot.
class Publication {
    int store_;
    std::string name_;
    Fd file_;
public:
    explicit Publication(int store)
        : store_(store), name_(unique_name()),
          file_(openat(store_, name_.c_str(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC, 0600)) {}
    ~Publication() { unlinkat(store_, name_.c_str(), 0); }
    int fd() const { return file_; }
    void commit(const std::string& prefix, const std::string& digest) {
        const auto target = prefix + digest;
        checked(fchmod(file_, 0400), "seal snapshot object");
        flush(file_);
        if (linkat(store_, name_.c_str(), store_, target.c_str(), 0) < 0) {
            if (errno != EEXIST) fail("publish snapshot object");
            auto existing = object(store_, target);
            valid(transfer(existing, -1, info(file_).st_size) == digest);
        }
    }
};

void number(std::string& out, std::uint64_t value, unsigned bytes) {
    for (unsigned i = 0; i < bytes; ++i) {
        out.push_back(static_cast<char>(value & 255));
        value >>= 8;
    }
}

void field(std::string& out, std::string_view value) {
    number(out, value.size(), 4);
    out.append(value);
}

// The root is a two-level Merkle commitment: canonical binary metadata in
// path order, with each file represented by the digest of its entire stream.
std::string encode(const Entries& entries) {
    std::string out(format);
    number(out, entries.size(), 4);
    for (const auto& e : entries) {
        number(out, static_cast<unsigned>(e.kind), 1);
        number(out, e.mode, 4);
        number(out, e.size, 8);
        number(out, std::bit_cast<std::uint64_t>(e.mtime_sec), 8);
        number(out, e.mtime_nsec, 4);
        field(out, e.path);
        field(out, e.digest);
        field(out, e.link);
        if (out.size() > max_manifest) throw std::length_error("Snapshot metadata limit exceeded");
    }
    return out;
}

struct Reader {
    std::string_view input;
    std::uint64_t take(unsigned bytes) {
        valid(input.size() >= bytes);
        std::uint64_t result = 0;
        for (unsigned i = 0; i < bytes; ++i)
            result |= std::uint64_t(static_cast<unsigned char>(input[i])) << (8 * i);
        input.remove_prefix(bytes);
        return result;
    }
    std::string text() {
        auto n = take(4);
        valid(n <= input.size());
        std::string result(input.substr(0, n));
        input.remove_prefix(n);
        valid(result.find('\0') == std::string::npos);
        return result;
    }
};

std::string parent_of(const std::string& path) {
    auto slash = path.rfind('/');
    return slash == std::string::npos ? "." : path.substr(0, slash);
}

std::string leaf_of(const std::string& path) {
    return path.substr(path.rfind('/') + 1);
}

void validate(const Entry& e, const std::map<std::string, const Entry*>& seen) {
    valid(e.mode <= 0777 && e.mtime_nsec < 1'000'000'000 && e.path.size() < PATH_MAX);
    if (seen.empty()) {
        valid(e.path == "." && e.kind == Kind::directory);
    } else {
        const auto parent = seen.find(parent_of(e.path));
        const auto leaf = leaf_of(e.path);
        valid(!leaf.empty() && leaf != "." && leaf != ".." && leaf.size() <= NAME_MAX);
        valid(parent != seen.end() && parent->second->kind == Kind::directory);
        valid(!e.path.starts_with("./") && std::count(e.path.begin(), e.path.end(), '/') < max_depth);
    }
    switch (e.kind) {
    case Kind::directory:
        valid(e.size == 0 && e.digest.empty() && e.link.empty());
        break;
    case Kind::file:
        valid(digest_ok(e.digest) && e.link.empty());
        break;
    case Kind::symlink:
        valid(!e.link.empty() && e.link.size() < PATH_MAX && e.size == e.link.size() && e.digest.empty());
        break;
    case Kind::hardlink: {
        const auto it = seen.find(e.link);
        valid(it != seen.end() && it->second->kind == Kind::file);
        const auto& other = *it->second;
        valid(other.digest == e.digest && other.size == e.size && other.mode == e.mode &&
              other.mtime_sec == e.mtime_sec && other.mtime_nsec == e.mtime_nsec);
        break;
    }
    default:
        valid(false);
    }
}

Entries load(int store, std::string_view root) {
    if (!digest_ok(root)) throw std::invalid_argument("Expected lowercase SHA-256 snapshot root");
    auto fd = object(store, "root-" + std::string(root));
    std::string bytes;
    read_all(fd, [&](std::string_view part) {
        valid(bytes.size() + part.size() <= max_manifest);
        bytes.append(part);
    });
    valid(hash(bytes) == root && bytes.starts_with(format));
    Reader reader{std::string_view(bytes).substr(format.size())};
    const auto count = reader.take(4);
    valid(count > 0 && count <= max_entries && count <= bytes.size() / 38);
    Entries result;
    result.reserve(count);
    std::map<std::string, const Entry*> seen;
    for (std::size_t i = 0; i < count; ++i) {
        Entry e;
        e.kind = static_cast<Kind>(reader.take(1));
        e.mode = reader.take(4);
        e.size = reader.take(8);
        e.mtime_sec = std::bit_cast<std::int64_t>(reader.take(8));
        e.mtime_nsec = reader.take(4);
        e.path = reader.text();
        e.digest = reader.text();
        e.link = reader.text();
        validate(e, seen);
        result.push_back(std::move(e));
        valid(seen.emplace(result.back().path, &result.back()).second);
    }
    valid(reader.input.empty());
    return result;
}


Entry metadata(const std::string& path, const Stat& st) {
    Entry e;
    e.path = path;
    e.mode = st.st_mode & 0777;
    e.mtime_sec = st.st_mtim.tv_sec;
    e.mtime_nsec = st.st_mtim.tv_nsec;
    return e;
}

class Capture {
    int store_;
    Entries entries_;
    std::map<std::pair<dev_t, ino_t>, std::pair<std::size_t, Stat>> hardlinks_;

    void file(int parent, const std::string& name, const Stat& st, Entry& e) {
        auto fd = child(parent, name, O_RDONLY | O_NONBLOCK);
        unchanged(st, info(fd));
        e.size = st.st_size;
        if (st.st_nlink > 1) {
            auto [it, fresh] = hardlinks_.try_emplace({st.st_dev, st.st_ino}, entries_.size(), st);
            if (!fresh) {
                unchanged(st, it->second.second);
                const auto& other = entries_[it->second.first];
                e.kind = Kind::hardlink;
                e.digest = other.digest;
                e.link = other.path;
                return;
            }
        }
        e.kind = Kind::file;
        Publication blob(store_);
        e.digest = transfer(fd, blob.fd(), e.size);
        unchanged(st, info(fd));
        blob.commit("blob-", e.digest);
    }

    void visit(int dir, const std::string& path, const Stat& st, unsigned depth) {
        unchanged(st, info(dir));
        auto entry = metadata(path, st);
        entry.kind = Kind::directory;
        entries_.push_back(std::move(entry));
        for (const auto& name : names(dir)) {
            const auto rel = path == "." ? name : path + "/" + name;
            if (rel.size() >= PATH_MAX || depth >= max_depth || entries_.size() >= max_entries)
                throw std::length_error("Snapshot path or entry limit exceeded");
            const auto current = lookup(dir, name);
            if (S_ISDIR(current.st_mode)) {
                auto sub = child(dir, name);
                visit(sub, rel, current, depth + 1);
            } else {
                auto e = metadata(rel, current);
                if (S_ISREG(current.st_mode)) {
                    file(dir, name, current, e);
                } else if (S_ISLNK(current.st_mode)) {
                    std::string target(PATH_MAX, '\0');
                    auto n = readlinkat(dir, name.c_str(), target.data(), target.size());
                    if (n < 0) fail("read symbolic link");
                    valid(n > 0 && n < PATH_MAX);
                    target.resize(static_cast<std::size_t>(n));
                    e.kind = Kind::symlink;
                    e.link = std::move(target);
                    e.size = e.link.size();
                } else {
                    throw std::invalid_argument("Unsupported workspace file type at " + rel);
                }
                entries_.push_back(std::move(e));
            }
            unchanged(current, lookup(dir, name));
        }
        unchanged(st, info(dir));
    }

public:
    explicit Capture(int store) : store_(store) {}
    std::string execute(int dir) {
        visit(dir, ".", info(dir), 0);
        const auto manifest = encode(entries_);
        const auto root = hash(manifest);
        flush(store_); // Durable dependencies before publishing the root.
        {
            Publication output(store_);
            write_all(output.fd(), manifest);
            output.commit("root-", root);
        }
        flush(store_);
        return root;
    }
};

void set_metadata(int fd, const Entry& e) {
    const timespec times[2] = {{0, UTIME_OMIT}, {e.mtime_sec, e.mtime_nsec}};
    checked(fchmod(fd, e.mode), "set snapshot permissions");
    checked(futimens(fd, times), "set snapshot mtime");
    flush(fd);
}

void materialize(int store, int tree, const Entries& entries) {
    for (const auto& e : entries) {
        if (e.path == ".") continue;
        const auto parent = child(tree, parent_of(e.path));
        const auto leaf = leaf_of(e.path);
        switch (e.kind) {
        case Kind::directory:
            checked(mkdirat(parent, leaf.c_str(), 0700), "create workspace directory");
            break;
        case Kind::hardlink:
            checked(linkat(tree, e.link.c_str(), parent, leaf.c_str(), 0), "restore hard link");
            break;
        case Kind::symlink: {
            checked(symlinkat(e.link.c_str(), parent, leaf.c_str()), "restore symbolic link");
            const timespec times[2] = {{0, UTIME_OMIT}, {e.mtime_sec, e.mtime_nsec}};
            checked(utimensat(parent, leaf.c_str(), times, AT_SYMLINK_NOFOLLOW), "set link mtime");
            break;
        }
        case Kind::file: {
            auto blob = object(store, "blob-" + e.digest);
            Fd result(openat(parent, leaf.c_str(), O_RDWR | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC, 0600));
            // Clone extents when supported. Always give the workspace its
            // own inode so subsequent writes cannot mutate a stored blob.
            if (ioctl(result, FICLONE, static_cast<int>(blob)) == 0) {
                valid(transfer(result, -1, e.size) == e.digest);
            } else {
                checked(ftruncate(result, 0), "prepare snapshot copy");
                valid(transfer(blob, result, e.size) == e.digest);
            }
            set_metadata(result, e);
            break;
        }
        }
    }
    // Parents are encountered first in the manifest. Apply final permissions
    // and timestamps only once their entire subtree is complete.
    for (auto it = entries.rbegin(); it != entries.rend(); ++it) {
        if (it->kind == Kind::directory) {
            auto dir = child(tree, it->path);
            set_metadata(dir, *it);
        }
    }
}

void erase_tree(int parent, const std::string& name, unsigned depth) {
    if (depth > max_depth) throw std::length_error("Retired tree exceeds cleanup depth");
    auto fd = child(parent, name);
    checked(fchmod(fd, 0700), "open retired directory for cleanup");
    for (const auto& item : names(fd)) {
        if (S_ISDIR(lookup(fd, item).st_mode)) {
            erase_tree(fd, item, depth + 1);
        } else {
            checked(unlinkat(fd, item.c_str(), 0), "retire workspace file");
        }
    }
    checked(unlinkat(parent, name.c_str(), AT_REMOVEDIR), "retire workspace directory");
}

class StagingTree {
    int store_;
    std::string name_;
public:
    explicit StagingTree(int store) : store_(store), name_(unique_name()) {
        checked(mkdirat(store_, name_.c_str(), 0700), "create private restore tree");
    }
    ~StagingTree() {
        // If cleanup fails, retain the unreferenced private tree. Never
        // report an already committed exchange as an uncommitted operation.
        try { erase_tree(store_, name_, 0); } catch (...) {}
    }
    Fd open_tree() const { return child(store_, name_); }
    void publish(int parent, const std::string& name) const {
        flush(store_);
        checked(static_cast<int>(syscall(SYS_renameat2, store_, name_.c_str(), parent,
                                         name.c_str(), RENAME_EXCHANGE)), "exchange workspace");
        flush(parent);
        flush(store_);
    }
};

fs::path absolute_entry(const fs::path& path) {
    if (path.empty() || path.native().find('\0') != std::string::npos)
        throw std::invalid_argument("Invalid workspace or store path");
    auto result = fs::absolute(path);
    while (result != result.root_path() && result.filename().empty()) result = result.parent_path();
    if (result.filename() == "." || result.filename() == "..")
        result = fs::canonical(result);
    if (result == result.root_path()) throw std::invalid_argument("Cannot snapshot a filesystem root");
    return fs::canonical(result.parent_path()) / result.filename();
}

bool contains(const fs::path& ancestor, const fs::path& path) {
    const auto match = std::mismatch(ancestor.begin(), ancestor.end(), path.begin(), path.end());
    return match.first == ancestor.end();
}

} // namespace

CowFs::CowFs(const fs::path& workspace, const fs::path& store)
    : workspace_(absolute_entry(workspace)),
      store_(store.empty() ? workspace_.parent_path() / (".swarmos-" + hash(workspace_.filename().native()))
                           : absolute_entry(store)) {
    if (contains(workspace_, store_) || contains(store_, workspace_))
        throw std::invalid_argument("Snapshot store and workspace must be disjoint");
    Fd parent(open(workspace_.parent_path().c_str(), dir_flags));
    auto current = child(parent, workspace_.filename().native());
    Fd storage(open(store_.parent_path().c_str(), dir_flags));
    if (info(storage).st_dev != info(current).st_dev)
        throw std::invalid_argument("Atomic restore requires a same-filesystem store");
    if (mkdirat(storage, store_.filename().c_str(), 0700) < 0) {
        if (errno != EEXIST) fail("create snapshot store");
    } else {
        flush(storage);
    }
    auto locked = lock_store(store_, LOCK_SH);
    if (info(locked).st_dev != info(current).st_dev)
        throw std::invalid_argument("Snapshot store is on another filesystem");
}

std::string CowFs::snapshot() const {
    auto locked = lock_store(store_, LOCK_EX);
    Fd parent(open(workspace_.parent_path().c_str(), dir_flags));
    auto tree = child(parent, workspace_.filename().native());
    return Capture(locked).execute(tree);
}

void CowFs::restore(std::string_view root) const {
    auto locked = lock_store(store_, LOCK_EX);
    const auto entries = load(locked, root);
    Fd parent(open(workspace_.parent_path().c_str(), dir_flags));
    const auto name = workspace_.filename().native();
    auto current = child(parent, name);
    const auto initial = info(current);
    StagingTree stage(locked);
    auto destination = stage.open_tree();
    materialize(locked, destination, entries);
    unchanged(initial, lookup(parent, name));
    stage.publish(parent, name);
}

void CowFs::verify(std::string_view root) const {
    auto locked = lock_store(store_, LOCK_SH);
    std::set<std::string> verified;
    for (const auto& e : load(locked, root)) {
        if (e.kind != Kind::file) continue;
        auto blob = object(locked, "blob-" + e.digest);
        valid(static_cast<std::uint64_t>(info(blob).st_size) == e.size);
        if (verified.insert(e.digest).second)
            valid(transfer(blob, -1, e.size) == e.digest);
    }
}

std::vector<SnapshotEntry> CowFs::list(std::string_view root) const {
    auto locked = lock_store(store_, LOCK_SH);
    return load(locked, root);
}

std::vector<SnapshotChange> CowFs::diff(std::string_view before, std::string_view after) const {
    auto locked = lock_store(store_, LOCK_SH);
    const auto left = load(locked, before);
    const auto right = load(locked, after);
    std::map<std::string, SnapshotChange> rows;
    for (const auto& entry : left) rows[entry.path].before = entry;
    for (const auto& entry : right) rows[entry.path].after = entry;
    std::vector<SnapshotChange> result;
    for (auto& [path, row] : rows) {
        if (row.before == row.after) continue;
        row.path = path;
        result.push_back(std::move(row));
    }
    return result;
}

} // namespace swarmos
