// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "core/wire_json.hpp"
#include "swarmos_abi.h"

#include <nlohmann/json.hpp>
#include <charconv>
#include <map>
#include <set>
#include <stdexcept>
#include <vector>

namespace swarmos {
namespace {
using Json = nlohmann::json;

[[noreturn]] void invalid() {
    // Never attach request fragments to exceptions. Fragments can contain secrets.
    throw std::invalid_argument("Invalid JSON request");
}

bool digit(char ch) { return ch >= '0' && ch <= '9'; }

class Canonicalizer {
    std::string_view input_;
    std::size_t nodes_ = 0;

    char peek() const { return input_.empty() ? '\0' : input_.front(); }
    bool consume(char ch) {
        if (peek() != ch) return false;
        input_.remove_prefix(1);
        return true;
    }
    void spaces() {
        while (consume(' ') || consume('\n') || consume('\r') || consume('\t')) {}
    }

    std::string string_value() {
        auto begin = input_;
        if (!consume('"')) invalid();
        while (!input_.empty()) {
            if (consume('"')) {
                const auto literal = begin.substr(0, begin.size() - input_.size());
                Json decoded = Json::parse(literal, nullptr, false);
                if (!decoded.is_string()) invalid();
                return std::move(decoded.get_ref<std::string&>());
            }
            if (consume('\\') && input_.empty()) invalid();
            input_.remove_prefix(1);
        }
        invalid();
    }

    std::string_view digits() {
        if (!digit(peek())) invalid();
        auto begin = input_;
        while (digit(peek())) input_.remove_prefix(1);
        return begin.substr(0, begin.size() - input_.size());
    }

    // Normalize in decimal. Converting through double could alias distinct
    // tool parameters, particularly identifiers longer than 53 bits.
    std::string number() {
        const bool negative = consume('-');
        const auto whole = digits();
        if (whole.size() > 1 && whole.front() == '0') invalid();
        const bool point = consume('.');
        const auto fraction = point ? digits() : std::string_view{};
        const bool scientific = consume('e') || consume('E');
        std::string sign = negative ? "-" : "";
        if (!point && !scientific) return sign + std::string(whole);
        int exponent = 0;
        if (scientific) {
            const bool minus = consume('-');
            if (!minus) consume('+');
            const auto text = digits();
            auto parsed = std::from_chars(text.data(), text.data() + text.size(), exponent);
            if (parsed.ec != std::errc{} || exponent > 1000000) invalid();
            if (minus) exponent = -exponent;
        }
        std::string coefficient(whole);
        coefficient.append(fraction);
        exponent -= static_cast<int>(fraction.size());
        const auto first = coefficient.find_first_not_of('0');
        if (first == std::string::npos) return sign + "0.0";
        coefficient.erase(0, first);
        while (coefficient.back() == '0') {
            coefficient.pop_back();
            ++exponent;
        }
        exponent += static_cast<int>(coefficient.size()) - 1;
        if (exponent < -1000000 || exponent > 1000000) invalid();
        if (coefficient.size() > 1) coefficient.insert(1, 1, '.');
        return sign + coefficient + "e" + std::to_string(exponent);
    }

    std::string object(unsigned level) {
        spaces();
        if (consume('}')) return "{}";
        std::map<std::string, std::string> fields;
        do {
            spaces();
            auto name = string_value();
            spaces();
            if (!consume(':')) invalid();
            if (!fields.emplace(std::move(name), value(level + 1)).second) invalid();
            spaces();
        } while (consume(','));
        if (!consume('}')) invalid();
        std::string result("{");
        for (const auto& [name, item] : fields) {
            if (result.size() > 1) result.push_back(',');
            result += Json(name).dump();
            result.push_back(':');
            result += item;
        }
        result.push_back('}');
        return result;
    }

    std::string array(unsigned level) {
        spaces();
        if (consume(']')) return "[]";
        std::string result("[");
        do {
            if (result.size() > 1) result.push_back(',');
            result += value(level + 1);
            spaces();
        } while (consume(','));
        if (!consume(']')) invalid();
        result.push_back(']');
        return result;
    }

    std::string value(unsigned level) {
        if (level > 64 || ++nodes_ > 1048576 + 65536) {
            throw std::length_error("JSON structural limit");
        }
        spaces();
        if (consume('{')) return object(level);
        if (consume('[')) return array(level);
        if (peek() == '"') return Json(string_value()).dump();
        for (const std::string_view token : {"null", "true", "false"}) {
            if (input_.starts_with(token)) {
                input_.remove_prefix(token.size());
                return std::string(token);
            }
        }
        return number();
    }

public:
    explicit Canonicalizer(std::string_view input) : input_(input) {}
    std::string run() {
        if (input_.size() > SWARMOS_MAX_REQUEST_BYTES) throw std::length_error("JSON size limit");
        spaces();
        if (peek() != '{') invalid();
        auto out = value(0);
        spaces();
        if (!input_.empty()) invalid();
        return out;
    }
};
} // namespace

std::string canonical_arguments(std::string_view source) {
    return Canonicalizer(source).run();
}

Json parse_wire_object(std::string_view source) {
    if (source.size() > SWARMOS_MAX_REQUEST_BYTES) throw std::length_error("JSON size limit");
    const auto first = source.find_first_not_of(" \t\r\n");
    if (first == source.npos || source[first] != '{' || source.find('\0') != source.npos) invalid();
    std::size_t values = 0;
    using Event = Json::parse_event_t;
    // The SAX parser checks encoding and grammar. Detect duplicates before
    // insertion into the JSON library's associative object container.
    std::vector<std::set<std::string>> keys;
    auto result = Json::parse(source, [&](int depth, Event event, Json& parsed) {
        if (depth > 64) throw std::length_error("JSON nesting limit");
        if (event != Event::object_end && event != Event::array_end && ++values > 2097152) {
            throw std::length_error("JSON value limit");
        }
        if (event == Event::object_start) keys.emplace_back();
        if (event == Event::object_end) keys.pop_back();
        if (event == Event::key && !keys.back().insert(parsed.get<std::string>()).second) invalid();
        return true;
    }, false);
    if (!result.is_object()) invalid();
    return result;
}
} // namespace swarmos
