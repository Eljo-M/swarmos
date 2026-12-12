// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "core/wire_json.hpp"
#include <nlohmann/json.hpp>
#include <stdexcept>
#include <vector>

using namespace swarmos;

template<class F>
void reject(F parse, const std::string& input) {
    try {
        (void)parse(input);
        assert(false);
    } catch (const std::invalid_argument&) {
    } catch (const std::length_error&) {
    }
}

int main() {
    const std::string a = R"({ "q" : "\u0061", "a": [false,{"z":true, "m":null},2.1500e+1] })";
    const std::string b = R"({"a":[false,{"m":null,"z":true},21.50],"q":"a"})";
    const std::string canonical = R"({"a":[false,{"m":null,"z":true},2.15e1],"q":"a"})";
    assert(canonical_arguments(a) == canonical);
    assert(canonical_arguments(b) == canonical);
    assert(canonical_arguments(canonical) == canonical);
    assert(parse_wire_object(a) == parse_wire_object(b));
    assert(canonical_arguments(R"({"n":9007199254740992.0})") !=
           canonical_arguments(R"({"n":9007199254740993.0})"));
    assert(canonical_arguments(R"({"n":-0.00})") != canonical_arguments(R"({"n":0.00})"));
    assert(canonical_arguments(R"({"a":1})") != canonical_arguments(R"({"a":1.0})"));
    assert(canonical_arguments(R"({"a":1e2})") == canonical_arguments(R"({"a":100.00})"));
    std::vector<std::string> bad{
        "", " { ", "null", "[]", "{}{}", "{}x", R"({"q":01})", R"({"q":1.})",
        R"({"q":1e})", R"({"q":--2})", R"({"q":+1})", R"({"q":[1,]})",
        R"({"a":1,"a":2})", R"({"a":{"q":[],"\u0071":false}})",
        R"({"nested":[{"a":null,"a":1}]})", R"({"a":"\uD800"})",
        std::string("{}\0x", 4), "{\"a\":\"\xff\"}", "\xef\xbb\xbf{}",
        "{\"a\":" + std::string(70, '[') + "0" + std::string(70, ']') + "}"
    };
    for (const auto& input : bad) {
        reject(parse_wire_object, input);
        reject(canonical_arguments, input);
    }
    for (int i = -300; i <= 300; ++i) {
        auto doc = "{\"n\":12.30e" + std::to_string(i) + "}";
        auto key = canonical_arguments(doc);
        assert(key == canonical_arguments(key));
        assert(parse_wire_object(doc) == parse_wire_object(key));
    }
}
