// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/claim_dag.hpp"
#include "merge_claim_dst/mus_solver.hpp"

#include <nlohmann/json.hpp>
#include <openssl/evp.h>
#include <arpa/inet.h>
#include <algorithm>
#include <array>
#include <chrono>
#include <initializer_list>
#include <stdexcept>
#include <utility>

namespace swarmos {
namespace {

using Json = nlohmann::json;
using View = std::string_view;
constexpr std::size_t max_nodes = 4096;
constexpr std::size_t max_ids = 2 * max_nodes;
constexpr std::size_t max_bytes = 16777216;

void require(bool condition, const char* reason) {
    if (!condition) throw std::invalid_argument(reason);
}

bool digit(char c) { return '0' <= c && c <= '9'; }
bool alpha(char c) { return ('a' <= c && c <= 'z') || ('A' <= c && c <= 'Z'); }
bool alnum(char c) { return digit(c) || alpha(c); }
bool hex(char c) { return digit(c) || ('a' <= c && c <= 'f') || ('A' <= c && c <= 'F'); }

void identifier(View name) {
    require(!name.empty() && name.size() <= 128 && alnum(name.front()) &&
            std::all_of(name.begin(), name.end(), [](char c) {
                return alnum(c) || c == '_' || c == '.' || c == ':' || c == '-';
            }), "Invalid claim graph identifier");
}

bool continuation(unsigned char byte) { return (byte & 0xc0) == 0x80; }

// Validate UTF-8 without normalizing, including overlong encodings,
// surrogate code points and encodings outside the Unicode range.
std::size_t codepoints(View s) {
    std::size_t length = 0;
    for (std::size_t pos = 0; pos < s.size(); ++length) {
        const auto first = static_cast<unsigned char>(s[pos++]);
        if (first <= 0x7f) continue;
        require(first >= 0xc2 && first <= 0xf4, "Invalid UTF-8 lead byte");
        const unsigned width = first < 0xe0 ? 1 : first < 0xf0 ? 2 : 3;
        require(width <= s.size() - pos, "Truncated UTF-8");
        const auto second = static_cast<unsigned char>(s[pos]);
        require(!((first == 0xe0 && second < 0xa0) ||
                  (first == 0xed && second >= 0xa0) ||
                  (first == 0xf0 && second < 0x90) ||
                  (first == 0xf4 && second >= 0x90)), "Invalid Unicode scalar");
        for (unsigned n = 0; n < width; ++n) {
            require(continuation(s[pos++]), "Invalid UTF-8 continuation byte");
        }
    }
    return length;
}

void timestamp(View stamp) {
    using namespace std::chrono;
    require(stamp.size() == 20 && stamp[4] == '-' && stamp[7] == '-' &&
            stamp[10] == 'T' && stamp[13] == ':' && stamp[16] == ':' &&
            stamp[19] == 'Z', "Expected UTC timestamp to the second");
    auto extract = [&](std::size_t start, std::size_t length = 2) {
        unsigned value = 0;
        for (char c : stamp.substr(start, length)) {
            require(digit(c), "Invalid timestamp digit");
            value = 10 * value + static_cast<unsigned>(c - '0');
        }
        return value;
    };
    const year_month_day date{year(static_cast<int>(extract(0, 4))),
                              month(extract(5)), day(extract(8))};
    require(date.ok() && extract(11) < 24 && extract(14) < 60 && extract(17) < 60,
            "Invalid UTC calendar date or time");
}

// URI syntax validation is deliberately separate from network authorization.
// Retain the exact source identifier, including percent escapes and fragment.
void component(View part, View permitted) {
    constexpr View punctuation = "-._~!$&'()*+,;=";
    for (std::size_t i = 0; i < part.size(); ++i) {
        const char c = part[i];
        if (c == '%') {
            require(i + 2 < part.size() && hex(part[i + 1]) && hex(part[i + 2]),
                    "Invalid source URL escape");
            i += 2;
        } else {
            require(alnum(c) || punctuation.find(c) != View::npos ||
                    permitted.find(c) != View::npos, "Invalid source URL character");
        }
    }
}

void address_literal(View literal) {
    require(!literal.empty(), "Empty IP literal");
    if (literal.front() == 'v' || literal.front() == 'V') {
        const auto period = literal.find('.');
        require(period != View::npos && period > 1 && period + 1 < literal.size() &&
                std::all_of(literal.begin() + 1, literal.begin() + period, hex) &&
                literal.find('%') == View::npos, "Invalid IPvFuture address");
        component(literal.substr(period + 1), ":");
        return;
    }
    in6_addr address{};
    require(literal.find('\0') == View::npos &&
            ::inet_pton(AF_INET6, std::string(literal).c_str(), &address) == 1,
            "Invalid IPv6 address");
}

void url(View source) {
    require(source.size() <= 4096 && (source.starts_with("https://") ||
            source.starts_with("http://")), "Invalid evidence URI scheme or length");
    source.remove_prefix(source.starts_with("https://") ? 8 : 7);
    View authority = source.substr(0, source.find_first_of("/?#"));
    source.remove_prefix(authority.size());
    if (const auto at = authority.find('@'); at != View::npos) {
        component(authority.substr(0, at), ":");
        authority.remove_prefix(at + 1);
    }
    require(!authority.empty(), "Missing source hostname");
    if (authority.front() == '[') {
        const auto end = authority.find(']');
        require(end != View::npos, "Unclosed source IP literal");
        address_literal(authority.substr(1, end - 1));
        authority.remove_prefix(end + 1);
    } else {
        const auto host = authority.substr(0, authority.find(':'));
        require(!host.empty(), "Empty source hostname");
        component(host, {});
        authority.remove_prefix(host.size());
    }
    if (!authority.empty()) {
        require(authority.front() == ':' &&
                std::all_of(authority.begin() + 1, authority.end(), digit),
                "Invalid source port");
    }
    const auto fragment = source.find('#');
    component(source.substr(0, fragment), ":@/?");
    if (fragment != View::npos) component(source.substr(fragment + 1), ":@/?");
}

void keys(const Json& object, std::initializer_list<const char*> fields) {
    require(object.is_object() && object.size() == fields.size(), "Invalid claim graph object");
    for (const char* key : fields) require(object.contains(key), "Missing claim graph field");
}

const Json& array(const Json& value, std::size_t minimum, std::size_t maximum) {
    require(value.is_array() && value.size() >= minimum && value.size() <= maximum,
            "Invalid claim graph array");
    return value;
}

const std::string& text(const Json& object, const char* key) {
    const auto& value = object.at(key);
    require(value.is_string(), "Expected claim graph string");
    return value.get_ref<const std::string&>();
}

std::size_t offset(const Json& value) {
    require(value.is_number_integer(), "Expected integer evidence offset");
    if (value.is_number_unsigned()) {
        const auto n = value.get<std::uint64_t>();
        require(n <= max_bytes, "Evidence offset too large");
        return static_cast<std::size_t>(n);
    }
    const auto n = value.get<std::int64_t>();
    require(n >= 0 && n <= static_cast<std::int64_t>(max_bytes), "Invalid evidence offset");
    return static_cast<std::size_t>(n);
}

std::vector<std::string> references(const Json& value) {
    std::vector<std::string> names;
    names.reserve(array(value, 0, max_ids).size());
    for (const auto& entry : value) {
        require(entry.is_string(), "Expected graph identifier");
        const auto& id = entry.get_ref<const std::string&>();
        identifier(id);
        names.push_back(id);
    }
    return names;
}

} // namespace

std::string Evidence::digest(std::string_view source) {
    std::array<unsigned char, 32> binary{};
    unsigned int length = 0;
    if (EVP_Digest(source.data(), source.size(), binary.data(), &length,
                   EVP_sha256(), nullptr) != 1 || length != binary.size()) {
        throw std::runtime_error("Evidence digest unavailable");
    }
    constexpr char alphabet[] = "0123456789abcdef";
    std::string result;
    result.reserve(binary.size() * 2);
    for (unsigned char byte : binary) {
        result.push_back(alphabet[byte >> 4]);
        result.push_back(alphabet[byte & 15]);
    }
    return result;
}

void Evidence::verify() const {
    identifier(id);
    timestamp(fetch_timestamp);
    url(source_url);
    require(!source.empty() && source.size() <= max_bytes, "Invalid evidence source length");
    require(byte_start < byte_end && byte_end <= source.size(), "Invalid evidence interval");
    require(sha256.size() == 64 && sha256 == digest(source), "Evidence digest mismatch");
    codepoints(source);
    require(!continuation(source[byte_start]) &&
            (byte_end == source.size() || !continuation(source[byte_end])),
            "Evidence interval splits a UTF-8 scalar");
    require(std::string_view(source).substr(byte_start, byte_end - byte_start) == quote,
            "Evidence quote mismatch");
}

ClaimDag::ClaimDag(std::vector<Evidence> evidence, std::vector<Claim> claims)
    : sources_(std::move(evidence)), claims_(std::move(claims)) {
    require(!sources_.empty() && sources_.size() <= max_nodes &&
            !claims_.empty() && claims_.size() <= max_nodes, "Invalid claim graph size");
    const Index first = sources_.size();
    auto register_id = [&](const std::string& id) {
        identifier(id);
        require(ids_.emplace(id, ids_.size()).second, "Duplicate graph identifier");
    };
    for (const auto& source : sources_) {
        register_id(source.id);
        source.verify();
    }
    for (const auto& assertion : claims_) {
        register_id(assertion.id);
        require(!assertion.text.empty() && codepoints(assertion.text) <= 65536,
                "Invalid claim text");
        require(!assertion.evidence.empty() || !assertion.dependencies.empty(),
                "Claim without support");
    }

    // Index all IDs before resolving references. Dependency declarations may
    // be forward references and cycles must be rejected even in dead branches.
    const auto count = ids_.size();
    dependents_.resize(count);
    support_.resize(count);
    conflicts_.resize(count);
    std::vector<Index> indegree(count);
    std::vector<Index> seen(count);
    Index generation = 0;
    for (Index child = first; child < count; ++child) {
        const auto& node = claims_[child - first];
        auto connect = [&](const auto& names, bool expect_claim, bool conflict) {
            require(names.size() <= max_ids, "Too many references");
            ++generation;
            for (const auto& id : names) {
                const auto parent = find(id);
                require((parent >= first) == expect_claim, "Wrong reference kind");
                require(parent != child, "Self-reference");
                require(seen[parent] != generation, "Duplicate reference");
                seen[parent] = generation;
                if (conflict) {
                    conflicts_[child].push_back(parent);
                } else {
                    support_[child].push_back(parent);
                    dependents_[parent].push_back(child);
                    if (expect_claim) ++indegree[child];
                }
            }
        };
        connect(node.evidence, false, false);
        connect(node.dependencies, true, false);
        connect(node.contradicts, true, true);
        if (!indegree[child]) order_.push_back(child);
    }
    for (Index cursor = 0; cursor < order_.size(); ++cursor) {
        for (auto child : dependents_[order_[cursor]]) {
            if (--indegree[child] == 0) order_.push_back(child);
        }
    }
    require(order_.size() == claims_.size(), "Circular support relation");
}

ClaimDag::Index ClaimDag::find(std::string_view id) const {
    const auto found = ids_.find(id);
    require(found != ids_.end(), "Missing claim graph reference");
    return found->second;
}

const std::string& ClaimDag::name(Index index) const {
    if (index < sources_.size()) return sources_[index].id;
    return claims_[index - sources_.size()].id;
}

const Evidence& ClaimDag::evidence(std::string_view id) const {
    const auto index = find(id);
    require(index < sources_.size(), "Expected evidence identifier");
    return sources_[index];
}

const Claim& ClaimDag::claim(std::string_view id) const {
    const auto index = find(id);
    require(index >= sources_.size(), "Expected claim identifier");
    return claims_[index - sources_.size()];
}

ClaimDag::Closure ClaimDag::propagate(std::span<const std::string> invalidated) const {
    const auto none = ids_.size();
    require(invalidated.size() <= none, "Too many invalidation seeds");
    Closure state;
    state.predecessor.assign(none, none);
    state.queue.reserve(none);
    for (const auto& seed : invalidated) {
        const auto i = find(seed);
        require(state.predecessor[i] == none, "Duplicate invalidation seed");
        state.predecessor[i] = i;
        state.queue.push_back(i);
    }
    for (Index cursor = 0; cursor < state.queue.size(); ++cursor) {
        const auto parent = state.queue[cursor];
        for (const auto child : dependents_[parent]) {
            if (state.predecessor[child] != none) continue;
            state.predecessor[child] = parent;
            state.queue.push_back(child);
        }
    }
    return state;
}

ClaimEvaluation ClaimDag::evaluate(std::span<const std::string> invalidated) const {
    const auto state = propagate(invalidated);
    const auto none = ids_.size();
    ClaimEvaluation result;
    result.invalidated.reserve(state.queue.size());
    for (const auto i : state.queue) result.invalidated.push_back(name(i));

    // Stream one live vertex's outgoing contradictions at a time. This bounds
    // additional witness storage by the vertex count even for dense cycles.
    std::vector<std::pair<View, View>> row;
    for (Index i = sources_.size(); i < none; ++i) {
        if (state.predecessor[i] != none) continue;
        for (const auto j : conflicts_[i]) {
            if (state.predecessor[j] == none) row.emplace_back(name(i), name(j));
        }
        if (!row.empty()) {
            result.mus = minimal_conflict(row);
            break;
        }
    }
    return result;
}

std::vector<std::string> ClaimDag::explain(
        std::string_view id, std::span<const std::string> invalidated) const {
    auto index = find(id);
    const auto state = propagate(invalidated);
    if (state.predecessor[index] == ids_.size()) return {};
    std::vector<std::string> path;
    for (;;) {
        path.push_back(name(index));
        if (state.predecessor[index] == index) break;
        index = state.predecessor[index];
    }
    std::reverse(path.begin(), path.end());
    return path;
}

std::vector<std::string> ClaimDag::trace(std::string_view claim_id) const {
    const auto index = find(claim_id);
    require(index >= sources_.size(), "Expected claim identifier");
    std::vector<bool> reached(ids_.size());
    reached[index] = true;
    for (auto it = order_.rbegin(); it != order_.rend(); ++it) {
        if (!reached[*it]) continue;
        for (auto parent : support_[*it]) reached[parent] = true;
    }
    std::vector<std::string> result;
    for (Index i = 0; i < sources_.size(); ++i) {
        if (reached[i]) result.push_back(name(i));
    }
    return result;
}

std::vector<std::string> ClaimDag::topological_order() const {
    std::vector<std::string> result;
    result.reserve(order_.size());
    for (const auto i : order_) result.push_back(name(i));
    return result;
}

nlohmann::json evaluate_claims(const nlohmann::json& request) {
    keys(request, {"evidence", "claims", "invalidated"});
    const auto& sources = array(request.at("evidence"), 1, max_nodes);
    const auto& nodes = array(request.at("claims"), 1, max_nodes);
    auto seeds = references(request.at("invalidated"));
    std::vector<Evidence> evidence;
    evidence.reserve(sources.size());
    for (const auto& e : sources) {
        keys(e, {"id", "source_url", "fetch_timestamp", "source", "sha256",
                 "byte_start", "byte_end", "quote"});
        evidence.push_back({text(e, "id"), text(e, "source_url"), text(e, "fetch_timestamp"),
            text(e, "source"), text(e, "sha256"), offset(e.at("byte_start")),
            offset(e.at("byte_end")), text(e, "quote")});
    }
    std::vector<Claim> claims;
    claims.reserve(nodes.size());
    for (const auto& c : nodes) {
        keys(c, {"id", "text", "evidence", "requires", "contradicts"});
        claims.push_back({text(c, "id"), text(c, "text"), references(c.at("evidence")),
            references(c.at("requires")), references(c.at("contradicts"))});
    }
    const auto result = ClaimDag(std::move(evidence), std::move(claims)).evaluate(seeds);
    return Json{{"invalidated", result.invalidated}, {"mus", result.mus}};
}

} // namespace swarmos
