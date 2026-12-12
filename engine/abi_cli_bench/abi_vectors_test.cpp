// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "swarmos_abi.h"
#include "core/wire_json.hpp"

#include <array>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <nlohmann/json.hpp>
#include <string>
#include <thread>
#include <vector>
#include <cstdlib>

namespace {
using Json = nlohmann::json;
namespace fs = std::filesystem;

class Fixture {
    fs::path parent_;
    swarmos_kernel* handle_ = nullptr;
public:
    Fixture() {
        char path[] = "/tmp/swarmos-vectors-XXXXXX";
        const auto made = ::mkdtemp(path);
        assert(made);
        parent_ = path;
        const auto workspace = parent_ / "source";
        assert(fs::create_directory(workspace));
        const auto bytes = reinterpret_cast<const std::uint8_t*>(workspace.c_str());
        assert(swarmos_open(SWARMOS_ABI_VERSION, bytes, workspace.native().size(), &handle_) == SWARMOS_OK);
        assert(handle_);
    }
    ~Fixture() {
        swarmos_close(handle_);
        fs::remove_all(parent_);
    }
    Fixture(const Fixture&) = delete;
    Fixture& operator=(const Fixture&) = delete;

    // Raw input for differential verification. One line contains a single
    // pure operation number, a space, and the unmodified JSON bytes. Never
    // expose filesystem or process operations through this test interface.
    void probe(std::string_view line) const {
        if (line.size() < 2 || line[1] != ' ' || line[0] < '1' || line[0] > '4') {
            throw std::invalid_argument("Expected policy, claim, merge or calibration operation");
        }
        const auto op = static_cast<std::uint32_t>(line[0] - '0');
        line.remove_prefix(2);
        swarmos_buffer result{};
        const auto bytes = reinterpret_cast<const std::uint8_t*>(line.data());
        const auto status = swarmos_call(handle_, op, bytes, line.size(), &result);
        Json response{{"status", status}};
        if (status == SWARMOS_OK) {
            assert(result.data && result.size);
            const auto* raw = reinterpret_cast<const char*>(result.data);
            response["result"] = swarmos::parse_wire_object({raw, result.size});
        } else {
            assert(!result.data && !result.size);
        }
        swarmos_buffer_free(&result);
        std::cout << response.dump() << '\n' << std::flush;
    }

    Json invoke(std::uint32_t op, std::string_view input, bool accept = true) const {
        swarmos_buffer result{};
        auto data = reinterpret_cast<const std::uint8_t*>(input.data());
        auto status = swarmos_call(handle_, op, data, input.size(), &result);
        if (!accept) {
            assert(status == SWARMOS_INVALID || status == SWARMOS_LIMIT);
            assert(result.data == nullptr && result.size == 0);
            return nullptr;
        }
        assert(status == SWARMOS_OK && result.data && result.size);
        const auto bytes = reinterpret_cast<const char*>(result.data);
        auto decoded = swarmos::parse_wire_object({bytes, result.size});
        swarmos_buffer_free(&result);
        assert(!result.data && !result.size);
        return decoded;
    }
};

struct Operation {
    std::uint32_t id;
    const char* name;
};
constexpr std::array<Operation, 4> operations{{
    {SWARMOS_IFC, "ifc_policy"}, {SWARMOS_CLAIMS, "claim_dag"},
    {SWARMOS_MERGE, "ast_merge"}, {SWARMOS_CONFORMAL, "conformal_gate"}
}};

void check_wire(const Fixture& fixture, const Json& vectors) {
    for (const auto& [id, name] : operations) {
        const auto& cases = vectors.at(name);
        const auto& request = cases.at("request");
        const auto output = fixture.invoke(id, request.dump());
        assert(output == cases.at("response"));
        for (const auto& row : cases.at("reject")) {
            if (row.at(0) != "request") continue;
            auto invalid = request;
            auto location = Json::json_pointer(row.at(1).get<std::string>());
            invalid.at(location) = row.at(2);
            fixture.invoke(id, invalid.dump(), false);
        }
        for (const auto& field : request.items()) {
            auto missing = request;
            missing.erase(field.key());
            fixture.invoke(id, missing.dump(), false);
        }
        auto extras = request;
        extras["unexpected"] = 1;
        fixture.invoke(id, extras.dump(), false);
        fixture.invoke(id, "{\"q\":1,\"\\u0071\":2}", false);
        std::string nul = request.dump();
        nul.push_back('\0');
        fixture.invoke(id, nul, false);
        fixture.invoke(id, "[]", false);
        fixture.invoke(id, "true", false);
        fixture.invoke(id, "{\"invalid\":\"\xff\"}", false);
        auto truncated = request.dump();
        truncated.pop_back();
        fixture.invoke(id, truncated, false);
    }
}

void check_calibration(const Fixture& fixture) {
    auto result = fixture.invoke(SWARMOS_CONFORMAL,
        R"({"alpha":0.7,"calibration":[0.1,0.2,0.3,0.4,0.5,0.6,0.7,0.8,0.9],"score":0.35})");
    assert(result.at("rank") == 3 && result.at("threshold") == 0.3 && result.at("accepted") == true);
    result = fixture.invoke(SWARMOS_CONFORMAL,
        R"({"alpha":0.1,"calibration":[0.1],"score":1})");
    assert(result.at("rank") == 2 && result.at("threshold").is_null() && result.at("accepted") == false);
}

void check_parallel(const Fixture& fixture, const Json& vectors) {
    std::vector<std::jthread> threads;
    for (std::size_t worker = 0; worker < 8; ++worker) {
        threads.emplace_back([&, worker] {
            for (std::size_t i = 0; i < 100; ++i) {
                const auto& [op, name] = operations.at((worker + i) % operations.size());
                const auto& item = vectors.at(name);
                const auto valid = item.at("request").dump();
                const auto decision = fixture.invoke(op, valid);
                assert(decision == item.at("response"));
                fixture.invoke(op, valid + valid, false);
            }
        });
    }
}
} // namespace

int main(int argc, char** argv) {
    Fixture fixture;
    if (argc == 2 && std::string_view(argv[1]) == "--probe") {
        std::string line;
        while (std::getline(std::cin, line)) fixture.probe(line);
        return std::cin.eof() && std::cout.good() ? 0 : 1;
    }
    if (argc != 1) return 2;
    std::ifstream file(SWARMOS_VECTORS);
    assert(file.good());
    const auto vectors = Json::parse(file);
    check_wire(fixture, vectors);
    check_calibration(fixture);
    check_parallel(fixture, vectors);
}
