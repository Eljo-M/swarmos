// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "merge_claim_dst/ast_parser.hpp"

#include <algorithm>
#include <array>
#include <random>
#include <stdexcept>

namespace {
using namespace swarmos;
using Text = std::string_view;
using AK = AstKind;
using TK = TokenKind;

Text slice(Text source, const AstNode& item) {
    return source.substr(item.begin, item.end - item.begin);
}

std::string assemble(Text source, const AstNode& item) {
    assert(item.begin <= item.body_begin && item.body_begin <= item.body_end);
    assert(item.body_end <= item.end && item.end <= source.size());
    assert(item.children.empty() || item.has_body());
    if (!item.has_body()) assert(item.body_begin == item.end && item.body_end == item.end);
    std::string result(source.substr(item.begin, item.body_begin - item.begin));
    auto cursor = item.body_begin;
    for (const auto& child : item.children) {
        assert(child.begin == cursor && child.end > child.begin && child.end <= item.body_end);
        result += assemble(source, child);
        cursor = child.end;
    }
    result += source.substr(cursor, item.end - cursor);
    return result;
}

AstTree check(Text lang, Text source) {
    auto result = parse_ast(lang, source);
    assert(result.root.begin == 0 && result.root.end == source.size());
    assert(result.root.kind == AK::module && result.root.has_body());
    assert(assemble(source, result.root) == source);
    std::size_t cursor = 0;
    for (const auto& token : result.tokens) {
        assert(token.begin == cursor && token.end > token.begin && token.end <= source.size());
        cursor = token.end;
    }
    assert(cursor == source.size());
    assert(parse_ast(lang, source) == result);
    return result;
}

const AstNode& child(const AstNode& parent, std::size_t index, AK kind, Text symbol) {
    const auto& found = parent.children.at(index);
    assert(found.kind == kind);
    assert(found.symbol == symbol);
    return found;
}

std::size_t count(const AstTree& tree, TK kind) {
    return std::count_if(tree.tokens.begin(), tree.tokens.end(),
                         [=](const auto& token) { return token.kind == kind; });
}

template<class Error = std::invalid_argument>
void reject(Text lang, Text source) {
    try {
        (void)parse_ast(lang, source);
        assert(false);
    } catch (const Error&) {}
}

void python() {
    const std::string source = R"PY(# interface
@register(key=":")
async def load(
    name: str,
    count: int = 2
):
    """Triple quoted
    # not a comment
    {)}"""
    data = {
       'α': f'{name}',
       'β': (count // 2)
    }
    if count > 0:
        return data
    else:
        raise ValueError('x')

class Runner:
    @staticmethod
    def start(x):
        return x
)PY";
    const auto doc = check("python", source);
    assert(count(doc, TK::comment) == 1);
    assert(doc.root.children.size() == 2);
    const auto& load = child(doc.root, 0, AK::function, "load");
    assert(slice(source, load).starts_with("# interface\n@register"));
    assert(load.children.size() == 4);
    child(load, 0, AK::statement, "");
    child(load, 1, AK::assignment, "data");
    const auto& condition = child(load, 2, AK::control, "if");
    assert(condition.children.size() == 1);
    child(condition, 0, AK::statement, "");
    child(load, 3, AK::control, "else");
    const auto& type = child(doc.root, 1, AK::type, "Runner");
    child(type, 0, AK::function, "start");
    const auto continued = check("python", "x = 1 + \\\n  2 + 3\ny: bool = False\n");
    assert(continued.root.children.size() == 2);
    child(continued.root, 1, AK::assignment, "y");
    const auto tabs = check("python", "\xef\xbb\xbf" "if 1:\r\n\tα = 2\r\n\tβ = 3\r\n");
    assert(tabs.root.children.at(0).children.size() == 2);
    child(tabs.root.children.front(), 1, AK::assignment, "β");
    const auto blanks = check("python", "x = 1\n# doc\ny = 2  # trailing\n\n# end\n");
    assert(blanks.root.children.size() == 2);
    assert(slice("x = 1\n# doc\ny = 2  # trailing\n\n# end\n", blanks.root.children[1])
           == "# doc\ny = 2  # trailing\n");
}

void cpp() {
    const std::string source = R"CPP(#define JOIN(a, b) \
    { a; b; }
namespace lib {
    template<class T>
    struct Box {
    public:
        T value;
        [[nodiscard]] T get() const {
            if (value > 0) { return value; }
            return T{};
        }
    };
    static int run() {
        constexpr int cost = 1'234;
        const auto message = u8R"raw(; { \" ) // )raw";
        auto identity = [](int x) { return x; };
        return identity(cost);
    }
}
)CPP";
    const auto doc = check("cpp", source);
    assert(count(doc, TK::directive) == 1 && count(doc, TK::literal) == 1);
    child(doc.root, 0, AK::directive, "");
    const auto& space = child(doc.root, 1, AK::type, "lib");
    assert(space.children.size() == 2);
    const auto& box = child(space, 0, AK::type, "Box");
    assert(box.children.size() == 3);
    child(box, 1, AK::declaration, "value");
    const auto& getter = child(box, 2, AK::function, "get");
    assert(getter.children.size() == 2);
    child(getter, 0, AK::control, "if");
    const auto& run = child(space, 1, AK::function, "run");
    assert(run.children.size() == 4);
    child(run, 0, AK::declaration, "cost");
    child(run, 1, AK::declaration, "message");
    child(run, 2, AK::function, "identity");
    auto headers = check("cpp", "#include <x>\nint f(int);\nint f(float);\n");
    child(headers.root, 1, AK::function, "f");
    child(headers.root, 2, AK::function, "f");
    const auto one = check("cpp", "int f(){ int x=1;int y=2;return x+y; }");
    assert(one.root.children.at(0).children.size() == 3);
}

void go() {
    const auto doc = check("go", R"GO(package worker
import (
    "fmt"
    "math"
)
type Node struct {
    ID int
    Value string
}
func (n *Node) Render(x int) string {
    t := `first {"
        }`
    items := []int{1, 2, 3}
    for _, item := range items {
        x += item
    }
    return fmt.Sprintf("%d%s", x, t)
}
)GO");
    assert(doc.root.children.size() == 4);
    child(doc.root, 0, AK::directive, "");
    child(doc.root, 1, AK::directive, "");
    const auto& type = child(doc.root, 2, AK::type, "Node");
    assert(type.children.size() == 2);
    const auto& render = child(doc.root, 3, AK::function, "Render");
    assert(render.children.size() == 4);
    child(render, 0, AK::assignment, "t");
    child(render, 1, AK::assignment, "items");
    const auto& loop = child(render, 2, AK::control, "for");
    child(loop, 0, AK::assignment, "x");
    assert(count(doc, TK::literal) == 4);
}

void js() {
    const auto doc = check("js", R"JS(#!/usr/bin/env node
export class Runner {
    async run(x) {
        const slash = /[}/;]+\/abc/i;
        const title = `message: ${x ? `${x}` : "{"}...`;
        if (x) { return x / 2; }
        return title;
    }
}
// A second operation.
const outer = (a) => {
    let state = {x: "}", y: [1, 2]};
    return state.x;
};
)JS");
    assert(doc.root.children.size() == 2);
    const auto& cls = child(doc.root, 0, AK::type, "Runner");
    const auto& method = child(cls, 0, AK::function, "run");
    assert(method.children.size() == 4);
    child(method, 0, AK::declaration, "slash");
    child(method, 1, AK::declaration, "title");
    child(method, 2, AK::control, "if");
    const auto& arrow = child(doc.root, 1, AK::function, "outer");
    child(arrow, 0, AK::declaration, "state");
    assert(count(doc, TK::comment) == 2);
    assert(count(doc, TK::literal) == 3);
    const auto no_semis = check("js", "let n = 2\nn +=\n  3\nconst a = n\n  .toString()\n");
    assert(no_semis.root.children.size() == 3);
    child(no_semis.root, 1, AK::assignment, "n");
    const auto empty = check("js", "function noop(){}");
    assert(empty.root.children.front().has_body());
}

void adversarial() {
    reject("rust", "fn f() {}");
    reject("cpp", "/*");
    reject("cpp", "int f( { ) }");
    reject("cpp", "R\"delim(hello)bad\"");
    reject("cpp", "R\"0123456789abcdefg(hi)0123456789abcdefg\"");
    reject("python", "def f():\n");
    reject("python", "if p:\n    x = 2\n   y = 3\n");
    reject("python", "if p:\n\tpass\n        pass");
    reject("python", "if p:\n    # only a comment");
    reject("python", "@tag\nx = 3");
    reject("python", "x = '''abc'");
    reject("python", "broken = 2 + \\");
    reject("js", "const t = `bad ${ foo(`str`); `;");
    reject("js", "const r = /[abc;/;");
    reject("go", "var x = `unclosed");
    reject("go", "a = (");
    reject("go", "a = )");
    reject("go", "a = '\n'");
    for (auto lang : {"cpp", "js", "go", "python"}) {
        assert(check(lang, "").root.children.empty());
        assert(check(lang, "\r\n   \t").root.children.empty());
        reject(lang, std::string("x\0y", 3));
        reject(lang, "\x80");
        reject(lang, "\xed\xa0\x80");
        reject(lang, "\xc0\xaf");
        reject(lang, "\xf0\x80\x80\x80");
        reject(lang, "\xf4\x90\x80\x80");
        reject(lang, "\xe2\x80");
        reject<std::length_error>(lang, std::string(129, '(') + std::string(129, ')'));
        reject<std::length_error>(lang, std::string(4097, 'a') + " = 1;");
    }
    std::string expansion;
    for (int i = 0; i < 150; ++i) expansion += "`${";
    reject<std::length_error>("js", expansion);
    reject<std::length_error>("js", std::string(16 * 1024 * 1024 + 1, ' '));
    std::string ambiguous("int a");
    for (unsigned i = 0; i < 2048; ++i) ambiguous += "{}";
    reject<std::length_error>("cpp", ambiguous);
}

void generated() {
    std::mt19937 random(0xd4a67c);
    constexpr Text alphabet = "x=;#\n \t<({}])[/\\\"'~`:%?*&>0129";
    for (auto lang : {"cpp", "go", "python", "js"}) {
        for (unsigned i = 0; i < 1200; ++i) {
            std::string input;
            const auto length = random() % 128;
            for (unsigned j = 0; j < length; ++j)
                input.push_back(alphabet[random() % alphabet.size()]);
            try {
                (void)check(lang, input);
            } catch (const std::invalid_argument&) {
                reject(lang, input);
            }
        }
    }
}
} // namespace

int main() {
    python();
    cpp();
    go();
    js();
    adversarial();
    generated();
}
