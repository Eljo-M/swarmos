// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "sandbox/jail.hpp"

#include <algorithm>
#include <array>
#include <cerrno>
#include <chrono>
#include <climits>
#include <csignal>
#include <cstring>
#include <fcntl.h>
#include <filesystem>
#include <limits>
#include <linux/filter.h>
#include <linux/landlock.h>
#include <linux/memfd.h>
#include <linux/seccomp.h>
#include <memory>
#include <openssl/evp.h>
#include <poll.h>
#include <pthread.h>
#include <seccomp.h>
#include <stdexcept>
#include <string_view>
#include <system_error>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>
#include <utility>

namespace swarmos {
namespace {
using Clock = std::chrono::steady_clock;
constexpr std::uint64_t max_executable_size = 128 * 1024 * 1024;
constexpr int max_descriptors = 32;
// Lower RLIMIT_NOFILE after reserving this descriptor. It cannot be
// re-opened once the initial exec closes it.
constexpr int image_fd = max_descriptors;
constexpr int launch_fd = 3;
constexpr char profile[] = "swarmos-linux-elf-1";
constexpr char locale[] = "LC_ALL=C.UTF-8";
constexpr char timezone[] = "TZ=UTC0";

[[noreturn]] void fail(const char* operation, int code = errno) {
    throw std::system_error(code, std::generic_category(), operation);
}

int checked(int value, const char* operation) {
    if (value < 0) fail(operation);
    return value;
}

struct Fd {
    int value;
    explicit Fd(int fd = -1) : value(fd) {}
    ~Fd() { reset(); }
    Fd(const Fd&) = delete;
    Fd& operator=(const Fd&) = delete;
    Fd(Fd&& other) noexcept : value(std::exchange(other.value, -1)) {}
    void reset() noexcept {
        if (value >= 0) ::close(std::exchange(value, -1));
    }
    // Keep all launch descriptors outside the fixed child descriptor range.
    void lift() {
        if (value > image_fd) return;
        const int moved = checked(::fcntl(value, F_DUPFD_CLOEXEC, image_fd + 1), "move jail fd");
        reset();
        value = moved;
    }
};

struct Pipe {
    Fd reader, writer;
    Pipe() {
        int raw[2];
        checked(::pipe2(raw, O_CLOEXEC), "create capture pipe");
        reader.value = raw[0];
        writer.value = raw[1];
        reader.lift();
        writer.lift();
        checked(::fcntl(reader.value, F_SETFL, O_NONBLOCK), "configure capture pipe");
    }
};

class Digest {
    std::unique_ptr<EVP_MD_CTX, decltype(&EVP_MD_CTX_free)> state_{
        EVP_MD_CTX_new(), EVP_MD_CTX_free};
public:
    Digest() {
        if (!state_ || EVP_DigestInit_ex(state_.get(), EVP_sha256(), nullptr) != 1)
            throw std::runtime_error("SHA-256 initialization failed");
    }
    void bytes(const void* data, std::size_t size) {
        if (size && EVP_DigestUpdate(state_.get(), data, size) != 1)
            throw std::runtime_error("SHA-256 update failed");
    }
    void number(std::uint64_t value) {
        std::array<unsigned char, 8> raw{};
        for (auto& part : raw) {
            part = static_cast<unsigned char>(value & 0xff);
            value >>= 8;
        }
        bytes(raw.data(), raw.size());
    }
    void field(std::string_view value) {
        number(value.size());
        bytes(value.data(), value.size());
    }
    std::string finish() {
        std::array<unsigned char, EVP_MAX_MD_SIZE> raw{};
        unsigned length = 0;
        if (EVP_DigestFinal_ex(state_.get(), raw.data(), &length) != 1 || length != 32)
            throw std::runtime_error("SHA-256 finalization failed");
        constexpr char hex[] = "0123456789abcdef";
        std::string out;
        out.reserve(64);
        for (unsigned i = 0; i < length; ++i) {
            out.push_back(hex[raw[i] >> 4]);
            out.push_back(hex[raw[i] & 15]);
        }
        return out;
    }
};

std::string transcript(const std::vector<std::string>& argv, std::uint32_t ms,
                       const JailResult& result) {
    Digest digest;
    digest.field(profile);
    digest.field(result.executable_sha256);
    digest.field(result.policy_sha256);
    digest.number(argv.size());
    for (const auto& arg : argv) digest.field(arg);
    digest.number(ms);
    digest.number(static_cast<unsigned>(result.status));
    digest.number(static_cast<std::uint64_t>(result.exit_code));
    digest.number(static_cast<unsigned>(result.signal_number));
    digest.field(result.stdout_bytes);
    digest.field(result.stderr_bytes);
    return digest.finish();
}

void validate(const std::vector<std::string>& argv, std::uint32_t timeout) {
    if (!timeout || timeout > 60000 || argv.empty() || argv.size() > 128 ||
        !argv.front().starts_with('/')) {
        throw std::invalid_argument("Invalid jail timeout or command");
    }
    std::size_t total = 0;
    for (const auto& arg : argv) {
        if (arg.find('\0') != std::string::npos) throw std::invalid_argument("NUL in argument");
        if (arg.size() >= 131072 || (total += arg.size() + 1) > 1024 * 1024)
            throw std::length_error("Command exceeds jail argument limit");
    }
}

struct Image {
    Fd file;
    struct stat original{};

    explicit Image(const std::string& path)
        : file(checked(::open(path.c_str(), O_RDONLY | O_CLOEXEC | O_NONBLOCK), "open executable")) {
        file.lift();
        checked(::fstat(file.value, &original), "stat executable");
        if (!S_ISREG(original.st_mode) || !(original.st_mode & 0111) ||
            (original.st_mode & (S_ISUID | S_ISGID))) fail("unsupported executable", EACCES);
        if (original.st_size < 4) fail("truncated executable", ENOEXEC);
        if (static_cast<std::uint64_t>(original.st_size) > max_executable_size)
            throw std::length_error("Executable exceeds jail limit");
    }

    void verify_identity() const {
        struct stat now{};
        checked(::fstat(file.value, &now), "verify executable");
        if (now.st_size != original.st_size || now.st_ctim.tv_sec != original.st_ctim.tv_sec ||
            now.st_ctim.tv_nsec != original.st_ctim.tv_nsec)
            fail("Executable changed during execution", ESTALE);
    }

    std::string sha256() const {
        std::array<char, 65536> buf;
        Digest digest;
        for (off_t at = 0; at < original.st_size;) {
            const auto got = ::pread(file.value, buf.data(), buf.size(), at);
            if (got < 0 && errno == EINTR) continue;
            if (got < 0) fail("read executable");
            if (!got) fail("executable changed length", ESTALE);
            if (at == 0 && (got < 4 || std::memcmp(buf.data(), "\177ELF", 4) != 0))
                fail("Direct execution requires an ELF image", ENOEXEC);
            digest.bytes(buf.data(), static_cast<std::size_t>(got));
            at += got;
        }
        verify_identity();
        return digest.finish();
    }
};

constexpr std::uint64_t fs_rights =
    LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_WRITE_FILE |
    LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR |
    LANDLOCK_ACCESS_FS_REMOVE_DIR | LANDLOCK_ACCESS_FS_REMOVE_FILE |
    LANDLOCK_ACCESS_FS_MAKE_CHAR | LANDLOCK_ACCESS_FS_MAKE_DIR |
    LANDLOCK_ACCESS_FS_MAKE_REG | LANDLOCK_ACCESS_FS_MAKE_SOCK |
    LANDLOCK_ACCESS_FS_MAKE_FIFO | LANDLOCK_ACCESS_FS_MAKE_BLOCK |
    LANDLOCK_ACCESS_FS_MAKE_SYM | LANDLOCK_ACCESS_FS_REFER |
    LANDLOCK_ACCESS_FS_TRUNCATE;

void grant(int rules, int fd, std::uint64_t access) {
    landlock_path_beneath_attr rule{};
    rule.allowed_access = access;
    rule.parent_fd = fd;
    checked(static_cast<int>(::syscall(SYS_landlock_add_rule, rules, LANDLOCK_RULE_PATH_BENEATH,
                                       &rule, 0)), "add Landlock rule");
}

Fd filesystem_policy(const Image& image, const std::string& executable, Digest& digest) {
    const long abi = ::syscall(SYS_landlock_create_ruleset, nullptr, 0, LANDLOCK_CREATE_RULESET_VERSION);
    if (abi < 3) fail("Landlock ABI 3 required", EOPNOTSUPP);
    landlock_ruleset_attr attr{};
    attr.handled_access_fs = fs_rights;
    Fd rules(checked(static_cast<int>(::syscall(SYS_landlock_create_ruleset, &attr,
                                               sizeof(attr), 0)), "create Landlock rules"));
    rules.lift();
    digest.number(fs_rights);
    constexpr auto read = LANDLOCK_ACCESS_FS_READ_FILE;
    constexpr auto library = read | LANDLOCK_ACCESS_FS_READ_DIR;
    constexpr auto run = read | LANDLOCK_ACCESS_FS_EXECUTE;
    grant(rules.value, image.file.value, run);
    digest.number(run);
    auto install = [&](const std::string& path, std::uint64_t rights) {
        Fd fd(::open(path.c_str(), O_PATH | O_CLOEXEC));
        if (fd.value < 0 && errno == ENOENT) return;
        checked(fd.value, "open runtime dependency");
        grant(rules.value, fd.value, rights);
        digest.field(path);
        digest.number(rights);
    };
#if defined(__x86_64__)
    install("/lib64/ld-linux-x86-64.so.2", run);
    install("/usr/lib/x86_64-linux-gnu", library);
    install("/lib/x86_64-linux-gnu", library);
#elif defined(__aarch64__)
    install("/lib/ld-linux-aarch64.so.1", run);
    install("/usr/lib/aarch64-linux-gnu", library);
    install("/lib/aarch64-linux-gnu", library);
#else
    fail("Unsupported ELF runtime", EOPNOTSUPP);
#endif
    install("/etc/ld.so.cache", read);
    const auto actual = std::filesystem::canonical(executable);
    const auto filename = actual.filename().string();
    constexpr std::string_view prefix = "python3.";
    if (actual.parent_path() == "/usr/bin" && filename.starts_with(prefix) &&
        filename.size() > prefix.size() &&
        filename.find_first_not_of("0123456789", prefix.size()) == std::string::npos) {
        install("/usr/lib/" + filename, library);
    }
    image.verify_identity();
    return rules;
}

// libseccomp compiles the native architecture filter entirely in the parent.
// The child only installs already generated classic BPF instructions.
std::vector<sock_filter> syscall_policy(Digest& digest) {
    auto release = [](void* ctx) { ::seccomp_release(ctx); };
    std::unique_ptr<void, decltype(release)> policy(
        ::seccomp_init(SCMP_ACT_ERRNO(EPERM)), release);
    if (!policy) fail("allocate seccomp context", ENOMEM);
    auto rule = [](int rc) {
        if (rc < 0) fail("compile seccomp policy", -rc);
    };
    constexpr int allowed[] = {
        SCMP_SYS(read), SCMP_SYS(readv), SCMP_SYS(pread64), SCMP_SYS(close),
        SCMP_SYS(lseek), SCMP_SYS(fstat), SCMP_SYS(newfstatat), SCMP_SYS(statx),
        SCMP_SYS(getdents64), SCMP_SYS(getcwd), SCMP_SYS(fadvise64),
        SCMP_SYS(mmap), SCMP_SYS(munmap), SCMP_SYS(mremap), SCMP_SYS(brk),
        SCMP_SYS(mprotect), SCMP_SYS(madvise), SCMP_SYS(rt_sigaction),
        SCMP_SYS(rt_sigprocmask), SCMP_SYS(rt_sigreturn), SCMP_SYS(sigaltstack),
        SCMP_SYS(exit), SCMP_SYS(exit_group), SCMP_SYS(set_tid_address),
        SCMP_SYS(set_robust_list), SCMP_SYS(futex), SCMP_SYS(rseq),
        SCMP_SYS(clock_gettime), SCMP_SYS(clock_getres), SCMP_SYS(clock_nanosleep),
        SCMP_SYS(gettimeofday), SCMP_SYS(getpid), SCMP_SYS(getppid), SCMP_SYS(gettid),
        SCMP_SYS(getuid), SCMP_SYS(getgid), SCMP_SYS(geteuid), SCMP_SYS(getegid),
        SCMP_SYS(getrandom), SCMP_SYS(getrusage), SCMP_SYS(sched_yield),
        SCMP_SYS(sched_getaffinity), SCMP_SYS(poll), SCMP_SYS(ppoll),
        SCMP_SYS(select), SCMP_SYS(pselect6), SCMP_SYS(nanosleep),
#if defined(__x86_64__)
        SCMP_SYS(arch_prctl), SCMP_SYS(time), SCMP_SYS(getrlimit),
#endif
    };
    for (auto id : allowed) {
        if (id >= 0) rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, id, 0));
    }
    for (auto fd : {STDOUT_FILENO, STDERR_FILENO}) {
        for (auto id : {SCMP_SYS(write), SCMP_SYS(writev)}) {
            rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, id, 1,
                                    SCMP_A0(SCMP_CMP_EQ, static_cast<unsigned>(fd))));
        }
    }
    // Only the close-on-exec error channel is writable during the final launch.
    rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, SCMP_SYS(write), 1,
                            SCMP_A0(SCMP_CMP_EQ, launch_fd)));
    rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, SCMP_SYS(execveat), 2,
                            SCMP_A0(SCMP_CMP_EQ, image_fd),
                            SCMP_A4(SCMP_CMP_EQ, AT_EMPTY_PATH)));
    // O_TMPFILE incorporates O_DIRECTORY. Read-only directory enumeration is
    // required by module loaders and remains subject to Landlock path rules.
    constexpr unsigned forbidden = O_ACCMODE | O_CREAT | O_TRUNC | O_APPEND |
                                   (O_TMPFILE & ~O_DIRECTORY);
    rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, SCMP_SYS(openat), 1,
                            SCMP_A2(SCMP_CMP_MASKED_EQ, forbidden, 0)));
    for (const int command : {F_GETFD, F_GETFL, F_SETFD}) {
        rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, SCMP_SYS(fcntl), 1,
                                SCMP_A1(SCMP_CMP_EQ, static_cast<unsigned>(command))));
    }
    rule(::seccomp_rule_add(policy.get(), SCMP_ACT_ALLOW, SCMP_SYS(prlimit64), 2,
                            SCMP_A0(SCMP_CMP_EQ, 0), SCMP_A2(SCMP_CMP_EQ, 0)));
    Fd fd(checked(static_cast<int>(::syscall(SYS_memfd_create, "policy", MFD_CLOEXEC)),
                  "create seccomp buffer"));
    rule(::seccomp_export_bpf(policy.get(), fd.value));
    const auto bytes = ::lseek(fd.value, 0, SEEK_END);
    if (bytes <= 0 || bytes % sizeof(sock_filter) ||
        bytes > static_cast<off_t>(BPF_MAXINSNS * sizeof(sock_filter)))
        fail("Invalid seccomp program", EINVAL);
    std::vector<sock_filter> code(bytes / sizeof(sock_filter));
    if (::pread(fd.value, code.data(), bytes, 0) != bytes) fail("read seccomp program", EIO);
    digest.number(bytes);
    digest.bytes(code.data(), bytes);
    return code;
}

struct Launch {
    int executable;
    int rules;
    int in;
    int out;
    int err;
    int control;
    char* const* argv;
    char* const* envp;
    sock_fprog code;
    std::uint64_t cpu;
    pid_t parent;
    bool drop_root;
    sigset_t empty;
    struct sigaction defaults;
};

[[noreturn]] void failed_launch(int fd) {
    const int code = errno;
    while (::write(fd, &code, sizeof(code)) < 0 && errno == EINTR) {}
    ::_exit(126);
}

// Nothing here allocates or consults a process-wide library lock. Every
// descriptor transition happens before installing the syscall filter.
[[noreturn]] void launch(const Launch& p) {
    if (::dup3(p.control, launch_fd, O_CLOEXEC) < 0) failed_launch(p.control);
    if (::syscall(SYS_close_range, 3u, UINT_MAX, CLOSE_RANGE_CLOEXEC) < 0 ||
        ::dup3(p.executable, image_fd, O_CLOEXEC) < 0 ||
        ::dup2(p.in, STDIN_FILENO) < 0 || ::dup2(p.out, STDOUT_FILENO) < 0 ||
        ::dup2(p.err, STDERR_FILENO) < 0 || ::chdir("/") < 0)
        failed_launch(launch_fd);
    if (p.drop_root) {
        if (::syscall(SYS_setgroups, 0, nullptr) < 0 ||
            ::syscall(SYS_setresgid, 65534, 65534, 65534) < 0 ||
            ::syscall(SYS_setresuid, 65534, 65534, 65534) < 0)
            failed_launch(launch_fd);
    }
    if (::prctl(PR_SET_PDEATHSIG, SIGKILL, 0, 0, 0) < 0 ||
        ::prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0)
        failed_launch(launch_fd);
    if (::getppid() != p.parent) ::_exit(126);
    auto limit = [](int which, rlim_t value) {
        const rlimit lim{value, value};
        if (::syscall(SYS_prlimit64, 0, which, &lim, nullptr) < 0) failed_launch(launch_fd);
    };
    limit(RLIMIT_CPU, p.cpu);
    limit(RLIMIT_NOFILE, max_descriptors);
    limit(RLIMIT_CORE, 0);
    limit(RLIMIT_FSIZE, 0);
    limit(RLIMIT_STACK, 8 * 1024 * 1024);
    limit(RLIMIT_AS, jail_address_space);
    if (::syscall(SYS_landlock_restrict_self, p.rules, 0) < 0)
        failed_launch(launch_fd);
    for (int sig = 1; sig < NSIG; ++sig) {
        if (sig != SIGKILL && sig != SIGSTOP &&
            ::sigaction(sig, &p.defaults, nullptr) < 0 && errno != EINVAL)
            failed_launch(launch_fd);
    }
    if (::sigprocmask(SIG_SETMASK, &p.empty, nullptr) < 0 ||
        ::syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, 0, &p.code) < 0)
        failed_launch(launch_fd);
    ::syscall(SYS_execveat, image_fd, "", p.argv, p.envp, AT_EMPTY_PATH);
    failed_launch(launch_fd);
}

struct Child {
    pid_t pid = -1;
    int status = 0;
    Child(const Child&) = delete;
    Child& operator=(const Child&) = delete;

    explicit Child(const Launch& request) {
        sigset_t all, saved;
        ::sigfillset(&all);
        const int rc = ::pthread_sigmask(SIG_SETMASK, &all, &saved);
        if (rc) fail("mask signals for jail launch", rc);
        pid = ::fork();
        if (!pid) launch(request);
        const int error = errno;
        const int restore = ::pthread_sigmask(SIG_SETMASK, &saved, nullptr);
        if (restore) {
            terminate();
            fail("restore signal mask", restore);
        }
        if (pid < 0) fail("fork jail", error);
    }

    bool reap() {
        if (pid < 0) return true;
        const auto got = ::waitpid(pid, &status, WNOHANG);
        if (!got || (got < 0 && errno == EINTR)) return false;
        if (got < 0) {
            if (errno == ECHILD) pid = -1;
            fail("reap jailed process");
        }
        pid = -1;
        return true;
    }

    void terminate() noexcept {
        if (pid < 0) return;
        ::kill(pid, SIGKILL);
        while (::waitpid(pid, &status, 0) < 0 && errno == EINTR) {}
        pid = -1;
    }
    ~Child() { terminate(); }
};

int milliseconds_left(Clock::time_point deadline) {
    return static_cast<int>(std::chrono::ceil<std::chrono::milliseconds>(
                                deadline - Clock::now()).count());
}

void supervise(Child& child, Pipe& out, Pipe& err, Pipe& control, Clock::time_point deadline,
               JailResult& result) {
    out.writer.reset();
    err.writer.reset();
    control.writer.reset();
    std::array<char, 16384> buffer;
    std::size_t remaining = jail_output_limit;
    for (;;) {
        const bool reaped = child.reap();
        int error = 0;
        if (control.reader.value >= 0) {
            const auto n = ::read(control.reader.value, &error, sizeof(error));
            if (n > 0) fail("launch isolated executable", n == sizeof(error) ? error : EIO);
            if (n == 0) control.reader.reset();
            if (n < 0 && errno != EINTR && errno != EAGAIN) fail("read launch state");
        }
        auto drain = [&](Fd& fd, std::string& target) {
            if (fd.value < 0) return true;
            const auto n = ::read(fd.value, buffer.data(), buffer.size());
            if (n == 0) fd.reset();
            if (n < 0 && errno != EINTR && errno != EAGAIN) fail("read jail output");
            if (n <= 0) return true;
            const auto count = static_cast<std::size_t>(n);
            target.append(buffer.data(), std::min(count, remaining));
            if (count > remaining) return false;
            remaining -= count;
            return true;
        };
        if (!drain(out.reader, result.stdout_bytes) || !drain(err.reader, result.stderr_bytes)) {
            child.terminate();
            result.status = JailStatus::output_limit;
            return;
        }
        if (reaped && out.reader.value < 0 && err.reader.value < 0 && control.reader.value < 0)
            break;
        const int left = milliseconds_left(deadline);
        if (left <= 0) {
            child.terminate();
            result.status = JailStatus::timed_out;
            return;
        }
        pollfd channels[] = {{control.reader.value, POLLIN, 0}, {out.reader.value, POLLIN, 0},
                             {err.reader.value, POLLIN, 0}};
        const bool closed = std::all_of(std::begin(channels), std::end(channels),
                                        [](const pollfd& item) { return item.fd < 0; });
        if (closed && child.reap()) break;
        if (::poll(channels, 3, closed ? std::min(1, left) : left) < 0 && errno != EINTR)
            fail("poll jail output");
    }
    if (WIFEXITED(child.status)) {
        result.exit_code = WEXITSTATUS(child.status);
    } else if (WIFSIGNALED(child.status)) {
        result.status = JailStatus::signaled;
        result.signal_number = WTERMSIG(child.status);
    } else {
        fail("Unknown process status", ECHILD);
    }
}
} // namespace

JailResult run_jailed(const std::vector<std::string>& argv, std::uint32_t timeout_ms) {
    validate(argv, timeout_ms);
    struct sigaction action{};
    checked(::sigaction(SIGCHLD, nullptr, &action), "check child reaper");
    if (action.sa_handler == SIG_IGN || (action.sa_flags & SA_NOCLDWAIT))
        fail("Jail requires waitable child processes", ECHILD);
    Image image(argv.front());
    JailResult result;
    result.executable_sha256 = image.sha256();
    Digest policy;
    policy.field(profile);
    policy.field(locale);
    policy.field(timezone);
    policy.number(jail_output_limit);
    policy.number(jail_address_space);
    policy.number(max_descriptors);
    auto rules = filesystem_policy(image, argv.front(), policy);
    auto code = syscall_policy(policy);
    result.policy_sha256 = policy.finish();

    std::vector<char*> args;
    args.reserve(argv.size() + 1);
    for (const auto& value : argv) args.push_back(const_cast<char*>(value.c_str()));
    args.push_back(nullptr);
    char* env[] = {const_cast<char*>(locale), const_cast<char*>(timezone), nullptr};
    Pipe out, err, control;
    Fd input(checked(::open("/dev/null", O_RDONLY | O_CLOEXEC), "open null input"));
    input.lift();
    Launch request{};
    request.executable = image.file.value;
    request.rules = rules.value;
    request.in = input.value;
    request.out = out.writer.value;
    request.err = err.writer.value;
    request.control = control.writer.value;
    request.argv = args.data();
    request.envp = env;
    request.code = {static_cast<unsigned short>(code.size()), code.data()};
    request.cpu = (timeout_ms + 999) / 1000 + 1;
    request.parent = ::getpid();
    request.drop_root = ::geteuid() == 0;
    ::sigemptyset(&request.empty);
    ::sigemptyset(&request.defaults.sa_mask);
    request.defaults.sa_handler = SIG_DFL;
    const auto deadline = Clock::now() + std::chrono::milliseconds(timeout_ms);
    Child child(request);
    supervise(child, out, err, control, deadline, result);
    image.verify_identity();
    result.receipt = transcript(argv, timeout_ms, result);
    return result;
}

bool verify_jail_receipt(const std::vector<std::string>& argv, std::uint32_t timeout_ms,
                         const JailResult& result) {
    return result.receipt.size() == 64 && result.executable_sha256.size() == 64 &&
           result.policy_sha256.size() == 64 &&
           transcript(argv, timeout_ms, result) == result.receipt;
}
} // namespace swarmos
