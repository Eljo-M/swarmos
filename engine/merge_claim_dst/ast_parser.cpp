// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/ast_parser.hpp"

#include <algorithm>
#include <initializer_list>
#include <stdexcept>
#include <utility>

namespace swarmos {
namespace {

using Text = std::string_view;
using TK = TokenKind;
using AK = AstKind;
enum class Language { cpp, go, python, js };

constexpr std::size_t source_limit = 16 * 1024 * 1024;
constexpr std::size_t token_limit = 1024 * 1024;
constexpr std::size_t node_limit = 256 * 1024;
constexpr std::size_t max_depth = 128;
constexpr std::size_t symbol_limit = 4096;

[[noreturn]] void malformed(std::size_t pos, Text problem) {
    throw std::invalid_argument("At byte " + std::to_string(pos) + ": " + std::string(problem));
}

Language dialect(Text input) {
    if (input == "cpp") return Language::cpp;
    if (input == "go") return Language::go;
    if (input == "python") return Language::python;
    if (input == "js") return Language::js;
    throw std::invalid_argument("Unknown structural language");
}

bool among(Text value, std::initializer_list<Text> choices) {
    return std::find(choices.begin(), choices.end(), value) != choices.end();
}

bool newline(char c) { return c == '\n' || c == '\r'; }
bool horizontal(char c) { return c == ' ' || c == '\t' || c == '\f' || c == '\v'; }
bool digit(char c) { return c >= '0' && c <= '9'; }

bool letter(char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
           c == '_' || static_cast<unsigned char>(c) >= 128;
}

void validate_source(Text source) {
    if (source.size() > source_limit) throw std::length_error("Source exceeds byte budget");
    for (std::size_t i = 0; i < source.size();) {
        const auto c = static_cast<unsigned char>(source[i]);
        if (c == 0) malformed(i, "embedded NUL");
        if (c < 128) {
            ++i;
            continue;
        }
        if (c < 0xc2 || c > 0xf4) malformed(i, "invalid UTF-8 leading byte");
        const unsigned count = c <= 0xdf ? 2 : (c <= 0xef ? 3 : 4);
        if (source.size() - i < count) malformed(i, "truncated UTF-8");
        for (unsigned j = 1; j < count; ++j) {
            const auto tail = static_cast<unsigned char>(source[i + j]);
            if ((tail & 0xc0) != 0x80) malformed(i + j, "invalid UTF-8 continuation");
        }
        const auto second = static_cast<unsigned char>(source[i + 1]);
        if ((c == 0xe0 && second < 0xa0) || (c == 0xed && second > 0x9f) ||
            (c == 0xf0 && second < 0x90) || (c == 0xf4 && second > 0x8f)) {
            malformed(i, "invalid Unicode scalar");
        }
        i += count;
    }
}

class Lexer {
    Language lang_;
    Text source_;
    std::size_t pos_ = 0;
    std::vector<AstToken> out_;
    bool at_line_start_ = true;
    bool expect_operand_ = true;

    bool starts(Text word) const {
        return source_.substr(pos_).starts_with(word);
    }
    char peek(std::size_t offset = 0) const {
        return pos_ + offset < source_.size() ? source_[pos_ + offset] : '\0';
    }
    bool word_start() const {
        return letter(peek()) || (lang_ == Language::js && peek() == '$');
    }
    void line_break() {
        pos_ += starts("\r\n") ? 2 : 1;
    }
    void rest_of_line(bool splice) {
        while (peek()) {
            if (splice && peek() == '\\' && newline(peek(1))) {
                ++pos_;
                line_break();
            } else if (newline(peek())) {
                break;
            } else {
                ++pos_;
            }
        }
    }
    void block_comment() {
        const auto close = source_.find("*/", pos_ + 2);
        if (close == Text::npos) malformed(pos_, "unclosed block comment");
        pos_ = close + 2;
    }
    void escaped() {
        const auto start = pos_++;
        if (!peek()) malformed(start, "trailing escape");
        if (newline(peek())) line_break();
        else ++pos_;
    }
    void quoted() {
        const auto begin = pos_;
        const char quote = peek();
        const bool triple = lang_ == Language::python && peek(1) == quote && peek(2) == quote;
        const bool raw_go = lang_ == Language::go && quote == 96;
        pos_ += triple ? 3 : 1;
        while (peek()) {
            if (!raw_go && peek() == '\\') {
                escaped();
            } else if (peek() == quote && (!triple || (peek(1) == quote && peek(2) == quote))) {
                pos_ += triple ? 3 : 1;
                return;
            } else {
                if (!triple && !raw_go && newline(peek())) malformed(begin, "newline in literal");
                ++pos_;
            }
        }
        malformed(begin, "unclosed literal");
    }
    void raw_cpp(Text prefix) {
        const auto begin = pos_;
        pos_ += prefix.size();
        const auto delim = pos_;
        while (peek() != '(') {
            if (!peek() || peek() == ')' || peek() == '\\' || horizontal(peek()) ||
                newline(peek()) || pos_ - delim >= 16) {
                malformed(begin, "invalid raw string delimiter");
            }
            ++pos_;
        }
        std::string terminator(")");
        terminator.append(source_.substr(delim, pos_ - delim));
        terminator.push_back('"');
        const auto close = source_.find(terminator, pos_ + 1);
        if (close == Text::npos) malformed(begin, "unclosed raw string");
        pos_ = close + terminator.size();
    }
    void regex_literal() {
        const auto start = pos_++;
        bool bracket = false;
        while (peek() && !newline(peek())) {
            if (peek() == '\\') {
                escaped();
                continue;
            }
            const char ch = source_[pos_++];
            if (ch == '/' && !bracket) {
                while (letter(peek())) ++pos_;
                return;
            }
            if (ch == '[') bracket = true;
            if (ch == ']') bracket = false;
        }
        malformed(start, "unclosed regular expression");
    }

    // A template remains one token even with nested templates in expressions.
    // Reuse literal and comment scanning while looking for the closing brace.
    void template_string(std::size_t depth) {
        if (depth >= max_depth) throw std::length_error("Template nesting exceeds limit");
        const auto start = pos_++;
        while (peek()) {
            if (peek() == 96) {
                ++pos_;
                return;
            }
            if (peek() == '\\') {
                escaped();
                continue;
            }
            if (!starts("${")) {
                ++pos_;
                continue;
            }
            pos_ += 2;
            std::size_t balance = 1;
            bool operand = true;
            while (balance) {
                if (!peek()) malformed(start, "unclosed template expression");
                const auto at = pos_;
                const auto kind = scan(operand, depth + 1);
                const auto piece = source_.substr(at, pos_ - at);
                if (piece == "{") ++balance;
                if (piece == "}") --balance;
                if (kind != TK::comment && kind != TK::whitespace && kind != TK::newline)
                    operand = needs_operand(piece, kind);
            }
        }
        malformed(start, "unclosed template string");
    }
    static bool needs_operand(Text value, TK kind) {
        if (kind == TK::identifier)
            return among(value, {"return", "if", "case", "throw", "yield", "await", "new",
                                 "delete", "void", "typeof", "instanceof", "in", "of", "else"});
        return kind == TK::punctuation && !among(value, {")", "]", "}", "++", "--", "."});
    }

    void numeric() {
        const auto begin = pos_++;
        while (peek()) {
            const auto previous = source_[pos_ - 1];
            if (letter(peek()) || digit(peek()) || peek() == '.') ++pos_;
            else if (lang_ == Language::cpp && peek() == '\'' && (digit(peek(1)) || letter(peek(1))))
                ++pos_;
            else if (pos_ > begin && (peek() == '+' || peek() == '-') &&
                     (previous == 'e' || previous == 'E' || previous == 'p' || previous == 'P'))
                ++pos_;
            else break;
        }
    }
    void punctuation() {
        for (const Text op : {">>>=", "<<=", ">>=", "**=", "&&=", "||=", "?" "?=", "!==",
                              "===", "...", "->*", "<=>", "=>", "->", "::", ":=", "==", "!=",
                              "<=", ">=", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=",
                              "^=", "&&", "||", "??", "?.", "**", "<<", ">>", "<-"}) {
            if (starts(op)) {
                pos_ += op.size();
                return;
            }
        }
        if (lang_ == Language::python && starts("//")) {
            pos_ += starts("//=") ? 3 : 2;
            return;
        }
        ++pos_;
    }
    TK scan(bool operand, std::size_t depth) {
        const char c = peek();
        const bool cpp = lang_ == Language::cpp;
        const bool js = lang_ == Language::js;
        const bool python = lang_ == Language::python;
        if (newline(c)) {
            line_break();
            return TK::newline;
        }
        if (horizontal(c)) {
            while (horizontal(peek())) ++pos_;
            return TK::whitespace;
        }
        if (cpp && at_line_start_ && c == '#') {
            rest_of_line(true);
            return TK::directive;
        }
        if ((python && c == '#') || (!python && starts("//")) ||
            (js && pos_ == 0 && starts("#!"))) {
            rest_of_line(cpp);
            return TK::comment;
        }
        if (!python && starts("/*")) {
            block_comment();
            return TK::comment;
        }
        if (cpp) {
            for (const Text prefix : {"R\"", "u8R\"", "uR\"", "UR\"", "LR\""}) {
                if (starts(prefix)) {
                    raw_cpp(prefix);
                    return TK::literal;
                }
            }
        }
        if (c == '\'' || c == '"' || (lang_ == Language::go && c == 96)) {
            quoted();
            return TK::literal;
        }
        if (js && c == 96) {
            template_string(depth);
            return TK::literal;
        }
        if (js && c == '/' && operand) {
            regex_literal();
            return TK::literal;
        }
        if (word_start()) {
            const auto begin = pos_;
            while (word_start() || digit(peek())) ++pos_;
            if (python && (peek() == '\'' || peek() == '"') && pos_ - begin <= 2) {
                auto prefix = source_.substr(begin, pos_ - begin);
                if (prefix.find_first_not_of("bBfFuUrR") == Text::npos) {
                    quoted();
                    return TK::literal;
                }
            }
            return TK::identifier;
        }
        if (digit(c) || (c == '.' && digit(peek(1)))) {
            numeric();
            return TK::number;
        }
        punctuation();
        return TK::punctuation;
    }

public:
    Lexer(Language lang, Text source) : lang_(lang), source_(source) {}
    std::vector<AstToken> run() {
        if (starts("\xef\xbb\xbf")) {
            pos_ = 3;
            out_.push_back({TK::whitespace, 0, 3});
        }
        while (peek()) {
            const auto begin = pos_;
            const auto kind = scan(expect_operand_, 0);
            if (out_.size() == token_limit) throw std::length_error("Token limit exceeded");
            out_.push_back({kind, begin, pos_});
            const auto value = source_.substr(begin, pos_ - begin);
            if (!out_.back().trivia()) {
                expect_operand_ = needs_operand(value, kind);
                at_line_start_ = false;
            } else if (kind == TK::newline ||
                       (kind == TK::comment && value.find_first_of("\r\n") != Text::npos)) {
                at_line_start_ = true;
            }
        }
        return std::move(out_);
    }
};

struct Site {
    std::size_t token;
    std::size_t mate;
    std::size_t trailing;
    bool line_start;
};

class Parser {
    Language lang_;
    Text source_;
    const std::vector<AstToken>& tokens_;
    std::vector<Site> sites_;
    std::size_t nodes_ = 0;
    mutable std::size_t inspected_ = 0;

    // Consecutive ambiguous initializers can force repeated lookahead over
    // the same header. Bound those visits independently of recursion depth.
    void inspect() const {
        if (++inspected_ > 8 * sites_.size() + 1024)
            throw std::length_error("Ambiguous declaration exceeds inspection budget");
    }

    const AstToken& token(std::size_t i) const { return tokens_[sites_[i].token]; }
    Text text(std::size_t i) const {
        const auto& t = token(i);
        return source_.substr(t.begin, t.end - t.begin);
    }
    bool identifier(std::size_t i) const { return token(i).kind == TK::identifier; }
    bool opening(std::size_t i) const { return sites_[i].mate > i; }

    void index_tokens() {
        std::vector<std::size_t> stack;
        bool was_line_break = true;
        for (std::size_t k = 0; k < tokens_.size(); ++k) {
            const auto& item = tokens_[k];
            if (item.trivia()) {
                if (!was_line_break) {
                    auto& previous = sites_.back();
                    if (item.kind == TK::newline) {
                        previous.trailing = item.end;
                        was_line_break = true;
                    } else if (item.kind == TK::comment) {
                        previous.trailing = item.end;
                        auto s = source_.substr(item.begin, item.end - item.begin);
                        was_line_break = s.find_first_of("\r\n") != Text::npos;
                    }
                }
                continue;
            }
            const auto i = sites_.size();
            sites_.push_back({k, i, item.end, was_line_break});
            was_line_break = false;
            if (item.kind != TK::punctuation) continue;
            const auto part = text(i);
            if (among(part, {"(", "[", "{"})) {
                if (stack.size() >= max_depth) throw std::length_error("Delimiter nesting exceeds limit");
                stack.push_back(i);
            } else if (among(part, {")", "]", "}"})) {
                const auto wanted = part == ")" ? "(" : part == "]" ? "[" : "{";
                if (stack.empty() || text(stack.back()) != wanted) {
                    malformed(item.begin, "unmatched closing delimiter");
                }
                sites_[i].mate = stack.back();
                sites_[stack.back()].mate = i;
                stack.pop_back();
            }
        }
        if (!stack.empty()) malformed(token(stack.back()).begin, "unclosed delimiter");
    }

    AstNode node(std::size_t begin, std::size_t end) {
        if (++nodes_ > node_limit) throw std::length_error("AST node limit exceeded");
        AstNode n;
        n.begin = begin;
        n.end = n.body_begin = n.body_end = end;
        return n;
    }

    void name(AstNode& n, AK kind, Text value) const {
        if (value.size() > symbol_limit) throw std::length_error("Symbol length exceeds limit");
        n.kind = kind;
        n.symbol = value;
    }

    static bool control(Text s) {
        return among(s, {"if", "else", "elif", "for", "while", "do", "switch", "case",
                         "default", "try", "except", "catch", "finally", "match", "with",
                         "select", "synchronized"});
    }
    static bool assignment(Text s) {
        return among(s, {"=", ":=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=",
                         "<<=", ">>=", "**=", "//=", "?" "?=", "&&=", "||="});
    }
    static bool qualifier(Text s) {
        return among(s, {"export", "async", "static", "inline", "constexpr", "consteval",
                         "pub", "virtual", "friend", "extern", "mutable", "typename"});
    }
    std::size_t start(std::size_t first, std::size_t last) const {
        while (first < last) {
            inspect();
            if (qualifier(text(first))) ++first;
            else if (text(first) == "default" && lang_ == Language::js) ++first;
            else if (lang_ == Language::cpp && text(first) == "template" &&
                     first + 1 < last && text(first + 1) == "<") {
                // Scope detection must see the declaration after a template
                // parameter list. Parenthesized comparisons remain opaque.
                std::size_t level = 1;
                auto j = first + 2;
                for (; j < last && level; ++j) {
                    inspect();
                    if (opening(j)) j = sites_[j].mate;
                    else if (text(j) == "<") ++level;
                    else if (text(j) == ">") --level;
                    else if (text(j) == ">>") level = level > 1 ? level - 2 : 0;
                }
                if (level) break;
                first = j;
            }
            else if (lang_ == Language::cpp && text(first) == "[" &&
                     first + 1 < last && text(first + 1) == "[") {
                first = sites_[first].mate + 1;
            } else break;
        }
        return first;
    }

    // Return the outermost name before the function's argument list.
    // Skip type parameter lists, receiver groups and qualified prefixes.
    std::size_t function_name(std::size_t first, std::size_t last) const {
        for (std::size_t i = first; i < last; ++i) {
            if (text(i) == "(" && i > first && identifier(i - 1) &&
                !among(text(i - 1), {"noexcept", "requires", "decltype", "alignas",
                                     "sizeof", "static_assert", "typeid", "operator"})) {
                return i - 1;
            }
            if (opening(i)) i = sites_[i].mate;
        }
        return last;
    }

    void classify(AstNode& n, std::size_t first, std::size_t last, bool block) const {
        if (first >= last) return;
        if (token(first).kind == TK::directive) {
            n.kind = AK::directive;
            return;
        }
        const auto i = start(first, last);
        if (i == last) return;
        const auto lead = text(i);
        if (control(lead)) {
            name(n, AK::control, lead);
            return;
        }
        if (among(lead, {"return", "break", "continue", "raise", "throw", "yield",
                         "goto", "pass", "defer", "delete", "assert", "panic", "co_return"})) {
            return;
        }
        if (among(lead, {"package", "import", "from", "include", "using"})) {
            n.kind = AK::directive;
            if (lead == "using" && i + 2 < last && text(i + 2) == "=")
                name(n, AK::declaration, text(i + 1));
            return;
        }
        if (among(lead, {"class", "struct", "union", "enum", "namespace", "interface", "type"})) {
            auto j = i + 1;
            if (lead == "enum" && j < last && among(text(j), {"class", "struct"})) ++j;
            n.kind = AK::type;
            if (j < last && identifier(j)) name(n, AK::type, text(j));
            return;
        }
        if (among(lead, {"def", "function", "func"})) {
            auto j = i + 1;
            if (j < last && lead == "func" && text(j) == "(") j = sites_[j].mate + 1;
            if (j < last && text(j) == "*") ++j;
            n.kind = AK::function;
            if (j < last && identifier(j)) name(n, AK::function, text(j));
            return;
        }
        bool declared = among(lead, {"var", "let", "const"});
        if (declared && lang_ != Language::cpp) {
            if (i + 1 < last && identifier(i + 1))
                name(n, block ? AK::function : AK::declaration, text(i + 1));
            else n.kind = AK::declaration;
            return;
        }
        std::size_t candidate = last;
        for (auto j = i; j < last; ++j) {
            const auto s = text(j);
            if (assignment(s) || (lang_ == Language::python && s == ":")) {
                if (candidate == last) return;
                if (candidate == i) {
                    name(n, block ? AK::function : AK::assignment, text(candidate));
                } else if (lang_ == Language::cpp && identifier(i) &&
                           !among(text(candidate - 1), {".", "->", "::", ","})) {
                    name(n, block ? AK::function : AK::declaration, text(candidate));
                }
                return;
            }
            if (identifier(j)) candidate = j;
            if (opening(j)) j = sites_[j].mate;
        }
        if (block || lang_ == Language::cpp) {
            const auto id = function_name(i, last);
            if (id < last && (block || (id > i && text(id - 1) != "." && text(id - 1) != "->"))) {
                name(n, AK::function, text(id));
                return;
            }
            if (lang_ == Language::cpp && candidate < last && candidate > i &&
                identifier(i) && !among(text(candidate - 1), {".", "->", "::"})) {
                name(n, AK::declaration, text(candidate));
            }
        }
    }

    bool statement_boundary(std::size_t first, std::size_t next) const {
        if (lang_ == Language::cpp || !sites_[next].line_start) return false;
        const auto prev = text(next - 1);
        const auto after = text(next);
        if (among(prev, {"return", "break", "continue", "throw", "fallthrough", "yield"}))
            return true;
        if (lang_ == Language::js) {
            if (among(prev, {"const", "let", "var", "function", "class", "extends", "new",
                             "else", "do", "instanceof", "in", "of", "await", "typeof",
                             "delete", "case", "implements", "import", "export", "default"}))
                return false;
            if (among(after, {"(", "[", ".", "?.", "+", "-", "*", "/", "&&", "||", "??",
                              "?", ":", "=>", ",", ";", "instanceof", "in", "of", "=", "==",
                              "===", "!==", "!=", "<", ">", "<=", ">="})) return false;
            if (after == "{" && (prev == ")" || prev == "=>" || text(first) == "class"))
                return false;
            if (prev == ")" && control(text(first))) return false;
        }
        return token(next - 1).kind != TK::punctuation || among(prev, {")", "]", "}", "++", "--"});
    }

    bool scope_brace(std::size_t first, std::size_t brace) const {
        if (first == brace) return true;
        const auto lead = start(first, brace);
        if (lead == brace) return false;
        const auto s = text(lead);
        if (among(s, {"class", "struct", "type", "namespace", "union", "interface",
                      "func", "function", "enum", "extern"})) return true;
        if (control(s)) return true;
        if (lang_ == Language::js && text(brace - 1) == "=>") return true;
        if (lang_ == Language::cpp && text(brace - 1) == "]") return true;
        if (lang_ == Language::cpp && text(brace - 1) == ")") {
            const auto args = sites_[brace - 1].mate;
            if (args > first && text(args - 1) == "]") return true;
        }
        if (among(s, {"return", "throw", "co_return"})) return false;
        // An initialiser containing a call is not a function definition.
        for (auto i = lead; i < brace; ++i) {
            inspect();
            if (assignment(text(i))) return false;
            if (text(i) == "(") return true;
            if (opening(i)) i = sites_[i].mate;
        }
        return false;
    }

    void braced(AstNode& owner, std::size_t first, std::size_t last, std::size_t depth) {
        if (depth > max_depth) throw std::length_error("Block nesting exceeds limit");
        auto begin = owner.body_begin;
        while (first < last) {
            std::size_t brace = last;
            auto i = first;
            while (i < last) {
                if (i != first && (token(i).kind == TK::directive || statement_boundary(first, i)))
                    break;
                if (token(i).kind == TK::directive || text(i) == ";") {
                    ++i;
                    break;
                }
                if (lang_ == Language::cpp && i == first + 1 && text(i) == ":" &&
                    among(text(first), {"public", "private", "protected"})) {
                    ++i;
                    break;
                }
                if (opening(i)) {
                    const auto close = sites_[i].mate;
                    if (text(i) == "{" && scope_brace(first, i)) {
                        brace = i;
                        i = close + 1;
                        if (i < last && text(i) == ";") ++i;
                        break;
                    }
                    i = close + 1;
                } else {
                    ++i;
                }
            }
            auto result = node(begin, sites_[i - 1].trailing);
            classify(result, first, brace == last ? i : brace, brace != last);
            if (brace != last) {
                const auto close = sites_[brace].mate;
                // The opening line stays with the enclosing scope. Otherwise
                // removing the first child gives the next one a new leading
                // newline, indistinguishable from an overlapping edit.
                result.body_begin = sites_[brace].trailing;
                result.body_end = token(close).begin;
                braced(result, brace + 1, close, depth + 1);
            }
            begin = result.end;
            owner.children.push_back(std::move(result));
            first = i;
        }
    }

    // Python physical lines become logical lines after skipping paired
    // delimiters and explicit continuations. Blank lines and comments neither
    // increase nor decrease indentation. Tabs advance to multiples of eight.
    struct Line {
        std::size_t first;
        std::size_t last;
        std::size_t columns;
        std::size_t alternate;
    };

    std::vector<Line> logical_lines() const {
        std::vector<Line> result;
        for (std::size_t first = 0; first < sites_.size();) {
            const auto pos = token(first).begin;
            std::size_t start_of_line = pos;
            while (start_of_line && horizontal(source_[start_of_line - 1])) --start_of_line;
            std::size_t columns = 0;
            std::size_t alternate = 0;
            for (auto j = start_of_line; j < pos; ++j) {
                if (source_[j] == '\f') {
                    columns = alternate = 0;
                } else {
                    ++alternate;
                    columns = source_[j] == '\t' ? (columns / 8 + 1) * 8 : columns + 1;
                }
            }
            auto last = first;
            while (last < sites_.size()) {
                if (last != first && sites_[last].line_start && text(last - 1) != "\\") break;
                last = sites_[last].mate + 1;
            }
            if (text(last - 1) == "\\") malformed(token(last - 1).begin, "dangling continuation");
            result.push_back({first, last, columns, alternate});
            first = last;
        }
        return result;
    }

    static bool same_indent(const Line& a, const Line& b) {
        return a.columns == b.columns && a.alternate == b.alternate;
    }

    void suite(AstNode& owner, const std::vector<Line>& lines, std::size_t& at,
               std::size_t depth) {
        if (depth > max_depth) throw std::length_error("Python suite nesting exceeds limit");
        const auto& indent = lines[at];
        auto begin = owner.body_begin;
        while (at < lines.size()) {
            const auto& row = lines[at];
            if (row.columns < indent.columns) break;
            if (!same_indent(row, indent)) malformed(token(row.first).begin, "inconsistent indentation");
            bool decorated = false;
            while (text(lines[at].first) == "@") {
                decorated = true;
                if (++at == lines.size() || !same_indent(lines[at], row))
                    malformed(token(row.first).begin, "orphan decorator");
            }
            const auto& line = lines[at++];
            const auto lead = start(line.first, line.last);
            const auto first_word = lead < line.last ? text(lead) : Text{};
            const bool declaration = first_word == "def" || first_word == "class";
            if (decorated && !declaration) malformed(token(row.first).begin, "invalid decorator target");
            const bool header = (declaration || control(first_word)) && text(line.last - 1) == ":";
            auto result = node(begin, sites_[line.last - 1].trailing);
            classify(result, line.first, line.last, header);
            if (header) {
                if (at == lines.size() || lines[at].columns <= indent.columns ||
                    lines[at].alternate <= indent.alternate)
                    malformed(token(line.last - 1).end, "expected indented suite");
                result.body_begin = result.end;
                suite(result, lines, at, depth + 1);
                result.body_end = result.end = result.children.back().end;
            }
            begin = result.end;
            owner.children.push_back(std::move(result));
        }
    }

public:
    Parser(Language lang, Text source, const std::vector<AstToken>& tokens)
        : lang_(lang), source_(source), tokens_(tokens) {}

    AstNode run() {
        index_tokens();
        AstNode root = node(0, source_.size());
        root.kind = AK::module;
        root.body_begin = 0;
        if (sites_.empty()) return root;
        if (lang_ == Language::python) {
            auto lines = logical_lines();
            if (lines.front().columns) malformed(token(0).begin, "unexpected initial indentation");
            std::size_t at = 0;
            suite(root, lines, at, 0);
        } else {
            braced(root, 0, sites_.size(), 0);
        }
        return root;
    }
};
} // namespace

AstTree parse_ast(std::string_view language, std::string_view source) {
    const auto lang = dialect(language);
    validate_source(source);
    auto tokens = Lexer(lang, source).run();
    auto root = Parser(lang, source, tokens).run();
    return {std::move(tokens), std::move(root)};
}
} // namespace swarmos
