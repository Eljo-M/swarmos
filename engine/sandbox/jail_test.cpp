// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "sandbox/jail.hpp"

#include <algorithm>
#include <cerrno>
#include <chrono>
#include <fcntl.h>
#include <iostream>
#include <stdexcept>
#include <system_error>
#include <thread>
#include <unistd.h>

namespace {
using namespace swarmos;
using Command = std::vector<std::string>;

template<typename Error, class F>
void throws(F&& test) {
    try {
        test();
    } catch (const Error&) {
        return;
    }
    assert(false && "expected exception");
}

Command python(std::string source) {
    return {"/usr/bin/python3", "-I", "-B", "-S", "-c", std::move(source)};
}

JailResult execute(const Command& command, int expected = 0) {
    const auto result = run_jailed(command, 4000);
    if (result.status != JailStatus::exited || result.exit_code != expected) {
        std::cerr << "Expected " << expected << ", got " << result.exit_code
                  << " signal " << result.signal_number << '\n' << result.stderr_bytes;
    }
    assert(result.status == JailStatus::exited && result.exit_code == expected);
    assert(result.signal_number == 0);
    assert(verify_jail_receipt(command, 4000, result));
    return result;
}

void validation() {
    for (const Command& invalid : std::vector<Command>{
             {}, {""}, {"echo"}, {"/bin/true", std::string("x\0x", 3)}, Command(129, "/bin/true")}) {
        throws<std::invalid_argument>([&] { (void)run_jailed(invalid, 500); });
    }
    throws<std::invalid_argument>([] { (void)run_jailed({"/usr/bin/true"}, 0); });
    throws<std::invalid_argument>([] { (void)run_jailed({"/usr/bin/true"}, 60001); });
    throws<std::length_error>([] {
        (void)run_jailed({"/usr/bin/echo", std::string(131072, 'x')}, 500);
    });
    for (auto file : {"/nonexistent/swarmos", "/dev/null", "/usr/bin", "/etc/passwd"}) {
        throws<std::system_error>([&] { (void)run_jailed({file}, 500); });
    }
}

void receipts() {
    const auto command = python(
        "import sys\n"
        "sys.stdout.buffer.write(b'pass\\x00end')\n"
        "sys.stderr.write('refuted')\n"
        "sys.exit(42)");
    const auto original = execute(command, 42);
    assert(original.stdout_bytes == std::string("pass\0end", 8));
    assert(original.stderr_bytes == "refuted");
    assert(original.receipt == execute(command, 42).receipt);
    assert(original.receipt.find_first_not_of("abcdef0123456789") == std::string::npos);
    assert(!verify_jail_receipt(command, 4001, original));
    auto changed = command;
    changed.push_back("");
    assert(!verify_jail_receipt(changed, 4000, original));
    const auto tamper = [&](auto mutation) {
        auto modified = original;
        mutation(modified);
        assert(!verify_jail_receipt(command, 4000, modified));
    };
    tamper([](auto& r) { r.exit_code = 0; });
    tamper([](auto& r) { r.signal_number = 1; });
    tamper([](auto& r) { r.stdout_bytes[0] ^= 1; });
    tamper([](auto& r) { r.stderr_bytes.clear(); });
    tamper([](auto& r) { r.status = JailStatus::timed_out; });
    tamper([](auto& r) { r.executable_sha256[0] ^= 1; });
    tamper([](auto& r) { r.policy_sha256[0] ^= 1; });
    tamper([](auto& r) { r.receipt[0] ^= 1; });
    assert(execute({"/usr/bin/echo", "$HOME", ";", "literal"}).stdout_bytes == "$HOME ; literal\n");
    assert(execute(python("raise SystemExit(126)"), 126).exit_code == 126);
}

void isolation() {
    // Deliberately leave a readable non-CLOEXEC descriptor in the parent.
    const int source = ::open("/dev/null", O_RDONLY);
    assert(source >= 0);
    const int sentinel = ::fcntl(source, F_DUPFD, 73);
    assert(sentinel >= 73);
    auto command = python(R"PY(
import errno, os, resource, socket, sys
assert os.getcwd() == '/'
assert not set(os.environ) - {'LC_ALL','TZ'}
assert sys.stdin.buffer.read() == b''
assert resource.getrlimit(resource.RLIMIT_AS) == (268435456, 268435456)
assert resource.getrlimit(resource.RLIMIT_NOFILE) == (32, 32)
assert resource.getrlimit(resource.RLIMIT_FSIZE) == (0, 0)
assert resource.getrlimit(resource.RLIMIT_CORE) == (0, 0)
assert 0 < resource.getrlimit(resource.RLIMIT_CPU)[0] <= 5
try:
    os.fstat(int(sys.argv[1]))
except OSError as e:
    assert e.errno == errno.EBADF
else:
    raise AssertionError('inherited descriptor')
def forbidden(call):
    try:
        call()
    except OSError as e:
        assert e.errno in (errno.EPERM, errno.EACCES), e
    else:
        raise AssertionError('denied operation succeeded')
for family in (socket.AF_INET, socket.AF_INET6, socket.AF_UNIX):
    forbidden(lambda: socket.socket(family, socket.SOCK_STREAM))
forbidden(lambda: open('/etc/passwd', 'rb'))
forbidden(lambda: open('/proc/self/status', 'rb'))
forbidden(lambda: os.open('/tmp', os.O_TMPFILE | os.O_RDWR))
forbidden(lambda: os.listdir('/'))
forbidden(lambda: os.execv('/usr/bin/true', ['true']))
print('isolated')
)PY");
    command.push_back(std::to_string(sentinel));
    const auto r = execute(command);
    assert(r.stdout_bytes == "isolated\n");
    assert(::fcntl(sentinel, F_GETFD) == 0);
    assert(::close(sentinel) == 0);
    assert(::close(source) == 0);
}

void budgets() {
    const auto limit = python("import sys; sys.stdout.buffer.write(b'a' * 1048576)");
    assert(execute(limit).stdout_bytes.size() == jail_output_limit);
    const auto overflow = python("import sys; sys.stderr.buffer.write(b'z' * 1048577)");
    const auto truncated = run_jailed(overflow, 4000);
    assert(truncated.status == JailStatus::output_limit);
    assert(truncated.stderr_bytes.size() == jail_output_limit);
    assert(verify_jail_receipt(overflow, 4000, truncated));
    const auto sleep = python("import time; time.sleep(10)");
    const auto start = std::chrono::steady_clock::now();
    const auto timeout = run_jailed(sleep, 100);
    assert(timeout.status == JailStatus::timed_out);
    assert(verify_jail_receipt(sleep, 100, timeout));
    assert(std::chrono::steady_clock::now() - start < std::chrono::seconds(5));
    const auto busy = python("while True: pass");
    assert(run_jailed(busy, 100).status == JailStatus::timed_out);
    assert(execute(python("try:\n b=bytearray(300*1024*1024)\nexcept MemoryError:\n print('bounded')"))
           .stdout_bytes == "bounded\n");
}

void concurrent_launch() {
    std::vector<std::jthread> threads;
    for (int i = 0; i < 4; ++i) {
        threads.emplace_back([i] {
            const auto text = std::to_string(i);
            for (int n = 0; n < 4; ++n) {
                const auto r = execute({"/usr/bin/echo", text});
                assert(r.stdout_bytes == text + "\n" && r.stderr_bytes.empty());
            }
        });
    }
}
} // namespace

int main() {
    validation();
    receipts();
    isolation();
    budgets();
    concurrent_launch();
}
