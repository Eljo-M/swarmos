// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "storage/cow_fs.hpp"
#include "storage/wal.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <cerrno>
#include <cstdlib>
#include <fcntl.h>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>
#include <sys/wait.h>
#include <unistd.h>
#include <vector>

namespace {
using namespace swarmos;
using Json = nlohmann::json;
namespace fs = std::filesystem;

std::string bytes(const fs::path& path) {
    std::ifstream input(path, std::ios::binary);
    assert(input.good());
    return {std::istreambuf_iterator<char>(input), {}};
}

void write_file(const fs::path& path, const std::string& data) {
    std::ofstream stream(path, std::ios::binary);
    stream << data;
    stream.close();
    assert(stream.good());
}

struct Fixture {
    fs::path dir;
    Fixture() {
        char name[] = "/tmp/swarmos-inspect-XXXXXX";
        assert(::mkdtemp(name));
        dir = name;
    }
    ~Fixture() { fs::remove_all(dir); }

    Json inspect(std::vector<std::string> args, int expected = 0, const std::string& input = {}) const {
        const auto cli = fs::read_symlink("/proc/self/exe").parent_path() / "swarmos-kernel-cli";
        args.insert(args.begin(), cli.string());
        std::vector<char*> argv;
        for (auto& arg : args) argv.push_back(arg.data());
        argv.push_back(nullptr);
        write_file(dir / "input", input);
        const auto child = ::fork();
        assert(child >= 0);
        if (child == 0) {
            if (::chdir(dir.c_str())) ::_exit(125);
            const auto in = ::open("input", O_RDONLY);
            const auto out = ::open("out", O_WRONLY | O_CREAT | O_TRUNC, 0600);
            const auto err = ::open("err", O_WRONLY | O_CREAT | O_TRUNC, 0600);
            if (::dup2(in, 0) < 0 || ::dup2(out, 1) < 0 || ::dup2(err, 2) < 0) ::_exit(126);
            ::close(in);
            ::close(out);
            ::close(err);
            ::execv(argv[0], argv.data());
            ::_exit(127);
        }
        int status = 0;
        pid_t result;
        do { result = ::waitpid(child, &status, 0); } while (result < 0 && errno == EINTR);
        assert(result == child && WIFEXITED(status) && WEXITSTATUS(status) == expected);
        assert(bytes(dir / (expected ? "out" : "err")).empty());
        return Json::parse(bytes(dir / (expected ? "err" : "out")));
    }
};

void journal(const Fixture& f) {
    const auto file = f.dir / "log";
    f.inspect({"wal", "log"}, 3);
    assert(!fs::exists(file));
    {
        Wal log(file);
        assert(log.append("one") == 1);
        assert(log.append(std::string("\0\xff\x07", 3)) == 2);
        assert(log.append("three") == 3);
    }
    const auto original = bytes(file);
    const auto hidden = f.inspect({"wal", "log"});
    assert(hidden.at("summary").at("records") == 3);
    assert(hidden.at("summary").at("shown") == 3);
    for (const auto& row : hidden.at("frames")) assert(!row.contains("payload_hex"));
    const auto visible = f.inspect({"wal", "log", "--from", "2", "--limit", "1", "--payload"});
    assert(visible.at("frames").size() == 1);
    const auto& second = visible.at("frames").at(0);
    assert(second.at("payload_hex") == "00ff07" && second.at("offset") == 35);
    assert(second.at("sequence") == 2);
    assert(f.inspect({"wal", "log", "--limit", "0"}).at("frames").empty());
    f.inspect({"wal", "log", "--from", "0"}, 2);
    f.inspect({"wal", "log", "--from", "-1"}, 2);
    f.inspect({"wal", "log", "--payload", "--payload"}, 2);
    auto shortened = original.substr(0, original.size() - 1);
    write_file(file, shortened);
    const auto tail = f.inspect({"wal", "log"}).at("summary");
    assert(tail.at("records") == 2 && tail.at("valid_bytes") == 70);
    assert(tail.at("torn_bytes") == shortened.size() - 70);
    assert(bytes(file) == shortened);
    auto damaged = original;
    damaged[25] ^= 1;
    write_file(file, damaged);
    f.inspect({"wal", "log"}, 4);
    assert(bytes(file) == damaged);
}

void formulas(const Fixture& f) {
    const auto unsat = f.inspect({"mus", "-"}, 0, "c case\np cnf 3 3\n1 0\n-1 0 3 0\n");
    assert(unsat.at("status") == "unsat");
    assert(unsat.at("core").size() == 2);
    assert(unsat.at("core").at(0).at("clause") == 1);
    assert(unsat.at("core").at(1).at("clause") == 2);
    write_file(f.dir / "problem", "p cnf 4 2\n2\n-1 0\n1 0\n");
    const auto sat = f.inspect({"mus", "problem"});
    assert(sat.at("status") == "sat" && sat.at("model") == Json::array({1, 2, -3, -4}));
    const auto empty = f.inspect({"mus", "-"}, 0, "p cnf 0 1\n0\n");
    assert(empty.at("core").at(0).at("literals").empty());
    for (const auto& bad : {"", "1 0", "p cnf 1 1\n2 0", "p cnf 1 1\n1",
                            "p cnf 1 1\n1 0 0", "p cnf 1 0\np cnf 2 0", "p cnf 1 1\n-2147483648 0"}) {
        assert(f.inspect({"mus", "-"}, 2, bad).contains("error"));
    }
    f.inspect({"mus", "-"}, 5, "p cnf 1000000 0\n");
    assert(f.inspect({"mus", "problem", "--work", "0"}, 5).at("status") == "limit");
}

void snapshots(const Fixture& f) {
    const auto workspace = f.dir / "workspace";
    assert(fs::create_directory(workspace));
    const std::string id(64, '0');
    f.inspect({"diff", "workspace", id, id, "--store", "absent"}, 3);
    assert(!fs::exists(f.dir / "absent"));
    CowFs snapshots(workspace);
    write_file(workspace / "a", "first");
    write_file(workspace / "gone", "removed");
    const auto first = snapshots.snapshot();
    write_file(workspace / "a", "second");
    fs::remove(workspace / "gone");
    write_file(workspace / std::string("b\xff"), "binary path");
    const auto second = snapshots.snapshot();
    auto diff = f.inspect({"diff", "workspace", first, second, "--verify"});
    assert(diff.at("verified") == true);
    const auto& entries = diff.at("changes");
    assert(entries.size() == diff.at("count"));
    auto find = [&](const std::string& key, const std::string& action) {
        return std::any_of(entries.begin(), entries.end(), [&](const auto& row) {
            return row.at("path_hex") == key && row.at("change") == action;
        });
    };
    assert(find("61", "modified") && find("62ff", "added") && find("676f6e65", "removed"));
    assert(bytes(workspace / "a") == "second" && !fs::exists(workspace / "gone"));
    const auto same = f.inspect({"diff", "workspace", first, first, "--store", snapshots.store().string()});
    assert(same.at("count") == 0);
    f.inspect({"diff", "workspace", "invalid", first}, 2);
    assert(snapshots.snapshot() == second);
}
} // namespace

int main() {
    const Fixture fixture;
    fixture.inspect({}, 2);
    fixture.inspect({"unknown"}, 2);
    journal(fixture);
    formulas(fixture);
    snapshots(fixture);
}
