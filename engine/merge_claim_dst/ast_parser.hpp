// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstddef>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

enum class TokenKind {
    identifier, number, literal, punctuation, directive, comment, whitespace, newline
};

struct AstToken {
    TokenKind kind;
    std::size_t begin;
    std::size_t end;
    [[nodiscard]] bool trivia() const noexcept {
        return kind == TokenKind::comment || kind == TokenKind::whitespace ||
               kind == TokenKind::newline;
    }
    bool operator==(const AstToken&) const = default;
};

enum class AstKind {
    module, function, type, declaration, assignment, control, statement, directive
};

struct AstNode {
    AstKind kind = AstKind::statement;
    // A local syntactic identity. It is not unique in the presence of
    // overloads, shadowing or repeated assignments. Resolve it in context.
    std::string symbol;
    std::size_t begin = 0;
    std::size_t end = 0;
    std::size_t body_begin = 0;
    std::size_t body_end = 0;
    std::vector<AstNode> children;
    [[nodiscard]] bool has_body() const noexcept {
        return kind == AstKind::module || body_begin != end;
    }
    bool operator==(const AstNode&) const = default;
};

struct AstTree {
    std::vector<AstToken> tokens;
    AstNode root;
    bool operator==(const AstTree&) const = default;
};

// All ranges are half-open UTF-8 byte offsets into the original source.
// Tokens partition the input exactly, including comments, CRLF and BOM.
// Nested declarations and statements own leading trivia and the remainder
// of their final line up to the first newline. Children partition the body
// except for trailing trivia. Braces and suite headers stay with the parent.
// This parser bounds structural edits. Language compilers remain authoritative
// for expression semantics, overload resolution and complete syntax checks.
[[nodiscard]] AstTree parse_ast(std::string_view language, std::string_view source);

} // namespace swarmos
