// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "swarmos_abi.h"

#include <nlohmann/json.hpp>

#include <atomic>
#include <barrier>
#include <cstdlib>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <memory>
#include <string>
#include <string_view>
#include <thread>
#include <vector>

namespace {
namespace fs = std::filesystem;
using Json = nlohmann::json;
using Handle = std::unique_ptr<swarmos_kernel, decltype(&swarmos_close)>;

struct Scratch {
    fs::path parent;
    fs::path work;

    Scratch() {
        char path[] = "/tmp/swarmos-runtime-XXXXXX";
        assert(::mkdtemp(path));
        parent = path;
        work = parent / "workspace-\xc3\xa9";
        assert(fs::create_directory(work));
    }
    ~Scratch() { fs::remove_all(parent); }
};

const uint8_t* bytes(std::string_view input) {
    return reinterpret_cast<const uint8_t*>(input.data());
}

Handle open_workspace(std::string_view path, swarmos_status expected = SWARMOS_OK) {
    swarmos_kernel* handle = nullptr;
    const auto status = swarmos_open(SWARMOS_ABI_VERSION, bytes(path), path.size(), &handle);
    assert(status == expected);
    assert((handle != nullptr) == (status == SWARMOS_OK));
    return {handle, &swarmos_close};
}

Json invoke(const Handle& handle, uint32_t op, std::string_view input,
            swarmos_status expected = SWARMOS_OK) {
    swarmos_buffer result{};
    const auto status = swarmos_call(handle.get(), op, bytes(input), input.size(), &result);
    assert(status == expected);
    if (status != SWARMOS_OK) {
        assert(!result.size && !result.data);
        return nullptr;
    }
    assert(result.size && result.data);
    auto response = Json::parse(result.data, result.data + result.size);
    swarmos_buffer_free(&result);
    assert(response.is_object());
    return response;
}

bool hex_digest(const Json& item) {
    const auto& text = item.get_ref<const std::string&>();
    return text.size() == 64 && text.find_first_not_of("0123456789abcdef") == text.npos;
}

void workspace_identity() {
    Scratch dir;
    const auto path = dir.work.string();
    open_workspace("", SWARMOS_INVALID);
    open_workspace("/", SWARMOS_INVALID);
    open_workspace(path + '\0' + "suffix", SWARMOS_INVALID);
    open_workspace(path + "\xc0\x80", SWARMOS_INVALID);
    open_workspace(path + "\xed\xa0\x80", SWARMOS_INVALID);
    open_workspace(path + "/missing", SWARMOS_NOT_FOUND);
    std::ofstream(dir.work / "file") << "regular file";
    open_workspace(path + "/file", SWARMOS_INVALID);
    const auto link = dir.parent / "link";
    fs::create_directory_symlink(dir.work, link);
    open_workspace(link.string(), SWARMOS_INVALID);
    open_workspace(link.string() + "/", SWARMOS_INVALID);
    auto owner = open_workspace(path);
    open_workspace(path + "/.", SWARMOS_DENIED);
    open_workspace(path + "/../" + dir.work.filename().string(), SWARMOS_DENIED);
    open_workspace(path + "/", SWARMOS_DENIED);
    owner.reset();
    open_workspace(path);

    // All handles stay live through the second barrier. Exactly one thread
    // may claim this pathname even if the other open calls arrive late.
    constexpr int count = 8;
    std::barrier start(count);
    std::atomic<unsigned> acquired = 0;
    {
        std::vector<std::jthread> workers;
        for (int i = 0; i < count; ++i) {
            workers.emplace_back([&] {
                swarmos_kernel* handle = nullptr;
                start.arrive_and_wait();
                const auto status = swarmos_open(SWARMOS_ABI_VERSION, bytes(path), path.size(), &handle);
                if (status == SWARMOS_OK) {
                    assert(handle);
                    ++acquired;
                } else {
                    assert(status == SWARMOS_DENIED && !handle);
                }
                start.arrive_and_wait();
                swarmos_close(handle);
            });
        }
    }
    assert(acquired == 1);
    open_workspace(path);
    assert(std::distance(fs::directory_iterator(dir.parent), fs::directory_iterator{}) == 2);
}

void invalid_requests() {
    Scratch dir;
    auto owner = open_workspace(dir.work.string());
    swarmos_buffer out{};
    std::string oversized(SWARMOS_MAX_REQUEST_BYTES + 1, 'x');
    assert(swarmos_call(owner.get(), SWARMOS_IFC, bytes(oversized), oversized.size(), &out)
           == SWARMOS_LIMIT);
    assert(!out.data && !out.size);
    invoke(owner, SWARMOS_SNAPSHOT, R"({"root":null})", SWARMOS_INVALID);
    for (const auto& input : {
            "{}", R"({"root":1})", R"({"root":""})", R"({"root":"../invalid"})",
            R"({"root":"abc","extra":true})", R"({"root":"abc","root":"abc"})"}) {
        invoke(owner, SWARMOS_RESTORE, input, SWARMOS_INVALID);
    }
    invoke(owner, SWARMOS_RESTORE, Json{{"root", std::string(64, 'A')}}.dump(), SWARMOS_INVALID);
    assert(std::distance(fs::directory_iterator(dir.parent), fs::directory_iterator{}) == 1);
    invoke(owner, SWARMOS_RESTORE, Json{{"root", std::string(64, '0')}}.dump(), SWARMOS_NOT_FOUND);
    assert(fs::is_empty(dir.work));
}

void round_trip() {
    Scratch dir;
    auto owner = open_workspace(dir.work.string());
    const auto source = dir.work / "input";
    std::ofstream(source) << "alpha";
    const auto first = invoke(owner, SWARMOS_SNAPSHOT, "{}");
    assert(first.size() == 1 && hex_digest(first.at("root")));
    std::ofstream(source) << "beta";
    std::ofstream(dir.work / "extra") << "later";
    const auto second = invoke(owner, SWARMOS_SNAPSHOT, "{}");
    assert(second.size() == 1 && hex_digest(second.at("root")) && first != second);
    owner.reset();
    owner = open_workspace(dir.work.string());
    assert(invoke(owner, SWARMOS_RESTORE, first.dump()).empty());
    assert(!fs::exists(dir.work / "extra"));
    std::string value;
    std::ifstream(source) >> value;
    assert(value == "alpha");
    open_workspace(dir.work.string(), SWARMOS_DENIED);
    {
        std::vector<std::jthread> workers;
        for (int n = 0; n < 6; ++n) {
            workers.emplace_back([&, n] {
                for (int i = 0; i < 6; ++i) {
                    if (n < 2) {
                        const auto& target = (n + i) % 2 == 0 ? first : second;
                        assert(invoke(owner, SWARMOS_RESTORE, target.dump()).empty());
                    } else {
                        const auto observed = invoke(owner, SWARMOS_SNAPSHOT, "{}");
                        assert(observed == first || observed == second);
                    }
                }
            });
        }
    }
    assert(invoke(owner, SWARMOS_RESTORE, second.dump()).empty());
    assert(invoke(owner, SWARMOS_SNAPSHOT, "{}") == second);
    std::ifstream(source) >> value;
    assert(value == "beta");
    assert(fs::exists(dir.work / "extra"));

    const auto other = dir.parent / "other";
    assert(fs::create_directory(other));
    auto independent = open_workspace(other.string());
    invoke(independent, SWARMOS_RESTORE, first.dump(), SWARMOS_NOT_FOUND);
    assert(fs::is_empty(other));
}

void execution() {
    Scratch dir;
    const auto owner = open_workspace(dir.work.string());
    for (const auto& input : {
            R"({"argv":[],"timeout_ms":1})",
            R"({"argv":["relative"],"timeout_ms":1})",
            R"({"argv":["/bin/true","\u0000"],"timeout_ms":1})",
            R"({"argv":["/bin/true"],"timeout_ms":0})",
            R"({"argv":["/bin/true"],"timeout_ms":60001})",
            R"({"argv":["/bin/true"],"timeout_ms":1.5})",
            R"({"argv":["/bin/true"],"timeout_ms":true})",
            R"({"argv":["/bin/true"],"timeout_ms":10,"extra":1})"}) {
        invoke(owner, SWARMOS_EXEC, input, SWARMOS_INVALID);
    }
    invoke(owner, SWARMOS_EXEC, R"({"argv":["/nonexistent/swarmos"],"timeout_ms":1000})",
           SWARMOS_NOT_FOUND);
    const auto python = [](std::string code, int timeout = 4000) {
        return Json{{"argv", {"/usr/bin/python3", "-I", "-B", "-S", "-c", std::move(code)}},
                    {"timeout_ms", timeout}}.dump();
    };
    const auto command = python("print('private output'); raise SystemExit(42)");
    const auto result = invoke(owner, SWARMOS_EXEC, command);
    assert(result.size() == 2 && result.at("exit_code") == 42 && hex_digest(result.at("receipt")));
    assert(result == invoke(owner, SWARMOS_EXEC, command));
    const auto success = invoke(owner, SWARMOS_EXEC, python("print(7 * 6)"));
    assert(success.at("exit_code") == 0 && success.at("receipt") != result.at("receipt"));
    invoke(owner, SWARMOS_EXEC, python("while True: pass", 100), SWARMOS_LIMIT);
    assert(fs::is_empty(dir.work));
}
} // namespace

int main() {
    workspace_identity();
    invalid_requests();
    round_trip();
    execution();
}
