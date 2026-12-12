// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "merge_claim_dst/ast_merge.hpp"

#include <nlohmann/json.hpp>
#include <algorithm>
#include <random>
#include <stdexcept>
#include <thread>

namespace {
using namespace swarmos;
using Branches = std::vector<MergeVariant>;
using Json = nlohmann::json;

template<class F> void invalid(F operation) {
    try {
        operation();
        assert(false);
    } catch (const std::invalid_argument&) {}
}

void merged(std::string_view language, std::string_view base, Branches edits, std::string_view expected) {
    const auto result = merge_ast(language, base, edits);
    assert(result.merged && result.conflicts.empty());
    assert(*result.merged == expected);
    std::reverse(edits.begin(), edits.end());
    assert(merge_ast(language, base, edits) == result);
    assert(merge_ast(language, expected, Branches{{"a", *result.merged}, {"b", *result.merged}}) == result);
}

void conflict(std::string_view language, std::string_view base, Branches edits) {
    const auto result = merge_ast(language, base, edits);
    assert(!result.merged && !result.conflicts.empty());
    for (const auto& issue : result.conflicts) {
        assert(!issue.reason.empty() && !issue.symbol.empty());
        assert(issue.variants.size() > 1);
        assert(std::is_sorted(issue.variants.begin(), issue.variants.end()));
        assert(std::adjacent_find(issue.variants.begin(), issue.variants.end()) == issue.variants.end());
    }
    std::reverse(edits.begin(), edits.end());
    assert(merge_ast(language, base, edits) == result);
}

void examples() {
    merged("python", "x = 1\ny = 2\n", {{"left", "x = 3\ny = 2\n"}, {"right", "x = 1\ny = 4\n"}},
           "x = 3\ny = 4\n");
    merged("python", "", {{"right", "r = 2\n"}, {"left", "l = 1\n"}}, "l = 1\nr = 2\n");
    merged("cpp", "", {{"right", "int r = 2;\n"}, {"left", "int l = 1;\n"}}, "int l = 1;\nint r = 2;\n");
    merged("js", "const x = 1;\n", {{"a", ""}, {"b", ""}}, "");
    merged("python", "# header\nx=1\ny=2\n", {{"a", "# header\nz=1\ny=2\n"},
           {"b", "# header\nx=1\ny=3\n"}}, "# header\nz=1\ny=3\n");
    merged("python", "x=1\ny=2\nz=3\n", {{"a", "x=1\nz=3\n"}, {"b", "x=1\ny=2\nz=4\n"}}, "x=1\nz=4\n");
    merged("python", "x=1\ny=2\n", {{"a", "x=1\nz=4\ny=2\n"}, {"b", "x=3\ny=2\n"},
           {"c", "x=1\nz=4\ny=2\n"}}, "x=3\nz=4\ny=2\n");
    merged("python", "# one\n", {{"a", "# one\n"}, {"b", "# two\n"}}, "# two\n");
    merged("cpp", "int x = 0;\n", {{"a", "int x = 1;\n"}, {"b", "int x = 1;\n"}}, "int x = 1;\n");
    merged("go", "package p\nfunc f() { x := 1; y := 2 }\n",
           {{"a", "package p\nfunc f() { x := 3; y := 2 }\n"},
            {"b", "package p\nfunc f() { x := 1; y := 4 }\n"}},
           "package p\nfunc f() { x := 3; y := 4 }\n");
    merged("js", "function f(){ let a=1; let b=2; }\n",
           {{"a", "function f(){ let a=3; let b=2; }\n"},
            {"b", "function f(){ let a=1; let b=4; }\n"}},
           "function f(){ let a=3; let b=4; }\n");
    merged("cpp", "struct T { int f(){ int x=1; int y=2; return x+y; } };\n",
           {{"a", "struct T { int f(){ int x=3; int y=2; return x+y; } };\n"},
            {"b", "struct T { int f(){ int x=1; int y=4; return x+y; } };\n"}},
           "struct T { int f(){ int x=3; int y=4; return x+y; } };\n");
    merged("python", "def f():\r\n    x=1 # hi\r\n    y=2\r\n    return x+y\r\n",
           {{"b", "def f():\r\n    x=1 # hi\r\n    y=4\r\n    return x+y\r\n"},
            {"a", "def f():\r\n    x=3 # hi\r\n    y=2\r\n    return x+y\r\n"}},
           "def f():\r\n    x=3 # hi\r\n    y=4\r\n    return x+y\r\n");
}

void overlaps() {
    conflict("python", "x=0\n", {{"a","x=1\n"},{"b","x=2\n"}});
    conflict("python", "x=0\n", {{"a",""},{"b","x=2\n"}});
    conflict("python", "x=0\n", {{"a","y=0\n"},{"b","z=0\n"}});
    conflict("python", "x=0\ny=1\n", {{"a","y=1\n"},{"b","x=0\ny=x\n"}});
    conflict("python", "x=0\ny=1\n", {{"a","y=1\nx=0\n"},{"b","x=0\ny=2\n"}});
    conflict("python", "x=0\ny=1\n", {{"a","x=0\nz=3\ny=1\n"},{"b","x=0\ny=1\nz=3\n"}});
    conflict("python", "", {{"a","x=1"},{"b","y=2"}});
    conflict("js", "", {{"a","send();\n"},{"b","receive();\n"}});
    conflict("python", "", {{"a","x=1\n"},{"b","y=x\n"}});
    conflict("python", "", {{"a","x=1\n"},{"b","x=2\n"}});
    conflict("cpp", "void f() { int x = 0; }\n",
             {{"a", "void f(int a) { int x = 0; }\n"}, {"b", "void f() { int x = 1; }\n"}});
    const auto r = merge_ast("python", "x=0\ny=0\n",
        Branches{{"c", "x=1\ny=0\n"},{"b","x=0\ny=3\n"},{"a","x=2\ny=0\n"},{"d","x=0\ny=4\n"}});
    assert(r.conflicts.size() == 2);
    assert(r.conflicts[0].symbol == "x");
    assert((r.conflicts[0].variants == std::vector<std::string>{"a","c"}));
    assert((r.conflicts[1].variants == std::vector<std::string>{"b","d"}));
}

void validation() {
    const Branches empty{{"left", ""}, {"right", ""}};
    invalid([&] { (void)merge_ast("ruby", "", empty); });
    invalid([&] { (void)merge_ast("python", "(", empty); });
    invalid([&] { (void)merge_ast("python", "", {}); });
    invalid([&] { (void)merge_ast("cpp", "", Branches{{"a",""},{"a","x;"}}); });
    invalid([&] { (void)merge_ast("js", "", Branches{{"a",""},{"a\n",""}}); });
    invalid([&] { (void)merge_ast("cpp", "", Branches{{"a",""},{"b","{"}}); });
    invalid([&] { (void)merge_ast("go", "", Branches(65)); });
    const Json input = Json::parse(R"({"language":"python","base":"a=1\n","variants":[{"id":"x","source":"a=2\n"},{"id":"y","source":"a=3\n"}]})");
    const auto result = evaluate_merge(input);
    assert(result.at("merged").is_null());
    assert(result.at("conflicts").at(0).at("symbol") == "a");
    for (const auto& key : {"variants", "language", "base"}) {
        auto broken = input;
        broken.erase(key);
        invalid([&] { (void)evaluate_merge(broken); });
    }
    auto bad = input;
    bad["variants"][0]["id"] = 1;
    invalid([&] { (void)evaluate_merge(bad); });
    bad = input;
    bad["variants"][1]["unused"] = true;
    invalid([&] { (void)evaluate_merge(bad); });
    bad = input;
    bad["variants"][0]["source"] = "a=1\n";
    assert(evaluate_merge(bad).at("merged") == "a=3\n");
}

void independent_edits(unsigned seed) {
    std::mt19937 rng(seed);
    for (unsigned iteration = 0; iteration < 40; ++iteration) {
        unsigned writers = iteration == 0 ? 64 : 2 + rng() % 10;
        Branches branches;
        for (unsigned i = 0; i < writers; ++i) branches.push_back({"r" + std::to_string(i), ""});
        std::string base, expected;
        for (unsigned i = 0; i < writers * 2; ++i) {
            const auto assignment = "a" + std::to_string(i) + " = ";
            const auto line = assignment + "0\n";
            const auto owner = rng() % writers;
            const auto update = assignment + std::to_string(1 + rng() % 100) + "\n";
            base += line;
            for (unsigned j = 0; j < writers; ++j) branches[j].source += owner == j ? update : line;
            expected += update;
        }
        std::shuffle(branches.begin(), branches.end(), rng);
        merged("python", base, branches, expected);
    }
}
} // namespace

int main() {
    examples();
    overlaps();
    validation();
    std::vector<std::jthread> workers;
    for (unsigned seed = 0; seed < 4; ++seed) workers.emplace_back(independent_edits, seed);
}
