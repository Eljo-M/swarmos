// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "swarmos_abi.h"

#include <algorithm>
#include <array>
#include <cstdlib>
#include <filesystem>
#include <iostream>
#include <nlohmann/json.hpp>
#include <string>

namespace {
using Json = nlohmann::json;

struct Program {
    std::string language;
    std::string source;
};

const std::array<Program, 4> examples{{
    {"cpp", R"(int width() { return 101; }
int height() { return 202; }
int offset() { return 303; }
int main() {
    return width() * height() + offset() == 37 ? 0 : 1;
}
)"},
    {"go", R"(package main

func width() int { return 101 }
func height() int { return 202 }
func offset() int { return 303 }
func main() {
    if width() * height() + offset() != 37 {
        panic("invalid merge")
    }
}
)"},
    {"python", R"(def width():
    return 101

def height():
    return 202

def offset():
    return 303

assert width() * height() + offset() == 37
)"},
    {"js", R"(function width() { return 101; }
function height() { return 202; }
function offset() { return 303; }
if (width() * height() + offset() !== 37) {
    throw new Error("invalid merge");
}
)"}
}};

std::string change(std::string source, const std::string& from, const std::string& to) {
    const auto position = source.find(from);
    assert(position != source.npos);
    source.replace(position, from.size(), to);
    return source;
}

Json merge(swarmos_kernel* handle, const Program& p, const Json& variants) {
    const auto request = Json{{"language", p.language}, {"base", p.source},
                              {"variants", variants}}.dump();
    swarmos_buffer out{};
    const auto input = reinterpret_cast<const std::uint8_t*>(request.data());
    const auto status = swarmos_call(handle, SWARMOS_MERGE, input, request.size(), &out);
    assert(status == SWARMOS_OK && out.data && out.size);
    auto result = Json::parse(out.data, out.data + out.size);
    swarmos_buffer_free(&out);
    return result;
}

std::string exercise(swarmos_kernel* handle, const Program& p) {
    const auto expected = change(change(change(p.source, "101", "5"), "202", "6"), "303", "7");
    std::array<Json, 3> edits{{
        {{"id","x"}, {"source",change(p.source, "101", "5")}},
        {{"id","y"}, {"source",change(p.source, "202", "6")}},
        {{"id","z"}, {"source",change(p.source, "303", "7")}}
    }};
    std::array<int, 3> order{0, 1, 2};
    do {
        const auto result = merge(handle, p, Json::array({edits[order[0]], edits[order[1]], edits[order[2]]}));
        assert(result.at("conflicts").empty());
        assert(result.at("merged") == expected);
    } while (std::next_permutation(order.begin(), order.end()));
    auto overlap = edits[0];
    overlap["id"] = "other";
    overlap["source"] = change(p.source, "101", "8");
    const auto conflict = merge(handle, p, Json::array({edits[0], edits[1], overlap}));
    assert(conflict.at("merged").is_null());
    assert(!conflict.at("conflicts").empty());
    for (const auto& item : conflict.at("conflicts")) {
        assert(!item.at("symbol").get<std::string>().empty());
        assert(!item.at("reason").get<std::string>().empty());
        assert(item.at("variants").size() >= 2);
    }
    return merge(handle, p, edits).at("merged").get<std::string>();
}
} // namespace

int main() {
    char path[] = "/tmp/swarmos-languages-XXXXXX";
    assert(::mkdtemp(path));
    const auto workspace = std::filesystem::path(path) / "src";
    assert(std::filesystem::create_directory(workspace));
    swarmos_kernel* kernel = nullptr;
    const auto bytes = reinterpret_cast<const std::uint8_t*>(workspace.c_str());
    assert(swarmos_open(SWARMOS_ABI_VERSION, bytes, workspace.native().size(), &kernel) == SWARMOS_OK);
    Json sources = Json::object();
    for (const auto& example : examples) {
        sources[example.language] = exercise(kernel, example);
    }
    swarmos_close(kernel);
    std::filesystem::remove_all(path);
    std::cout << sources.dump() << '\n';
}
