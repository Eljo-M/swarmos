// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "memory/egress_guard.hpp"

#include <algorithm>
#include <stdexcept>

namespace swarmos {
namespace {

constexpr EgressDecision permit{true, "allowed"};

bool is_hex(char c) {
    return ('0' <= c && c <= '9') || ('a' <= c && c <= 'f') || ('A' <= c && c <= 'F');
}

// Origin form only. The transport must preserve the path, rather than
// interpreting it as an absolute URL or resolving it against a base URL.
bool valid_target(std::string_view target) {
    if (target.empty() || target.size() > EgressGuard::max_target_bytes ||
        target.front() != '/' || target.starts_with("//")) {
        return false;
    }
    for (std::size_t i = 0; i < target.size(); ++i) {
        const auto c = static_cast<unsigned char>(target[i]);
        if (c < 0x21 || c > 0x7e || c == '#' || c == '\\') return false;
        if (c == '%') {
            if (target.size() - i < 3 || !is_hex(target[i + 1]) || !is_hex(target[i + 2])) {
                return false;
            }
            i += 2;
        }
    }
    return true;
}

// The adapter owns all framing, routing, authentication and hop headers.
// Permit bounded application metadata in one canonical case only.
bool safe_name(std::string_view name) {
    if (name == "accept" || name == "content-type") return true;
    constexpr std::string_view prefix = "x-swarm-meta-";
    if (name.size() > 128 || name.size() <= prefix.size() || !name.starts_with(prefix)) {
        return false;
    }
    name.remove_prefix(prefix.size());
    return std::all_of(name.begin(), name.end(), [](char c) {
        return (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-';
    });
}

bool valid_headers(std::span<const OutboundHeader> fields) {
    std::size_t available = EgressGuard::max_header_bytes;
    for (std::size_t i = 0; i < fields.size(); ++i) {
        const auto& name = fields[i].name.value();
        const auto& value = fields[i].value.value();
        if (!safe_name(name) || available < name.size() + 4) return false;
        available -= name.size() + 4;
        if (value.size() > available) return false;
        available -= value.size();
        if (!std::all_of(value.begin(), value.end(), [](unsigned char c) {
            return c >= 0x20 && c <= 0x7e;
        })) return false;
        // A short linear scan avoids an attacker-controlled hash table.
        for (std::size_t j = 0; j < i; ++j) {
            if (fields[j].name.value() == name) return false;
        }
    }
    return true;
}

} // namespace

PreparedRequest::PreparedRequest(const std::string& holder, const ToolRequest& request)
    : principal_(holder), domain_(request.domain.value()), method_(request.method.value()),
      target_(request.target.value()), body_(request.body.value()) {
    headers_.reserve(request.headers.size());
    for (const auto& header : request.headers) {
        headers_.emplace_back(header.name.value(), header.value.value());
    }
}

EgressGuard EgressGuard::delegate(std::string holder,
                                  std::vector<std::string> requested) const {
    return EgressGuard(authority_.attenuate(std::move(holder), std::move(requested)));
}

EgressDecision EgressGuard::inspect(const Label& label) const {
    if (!label.owned_by(authority_.holder())) return {false, "principal"};
    if (label.integrity() != Integrity::trusted) return {false, "untrusted"};
    if (label.confidentiality() != Confidentiality::public_) return {false, "confidential"};
    return permit;
}

EgressDecision EgressGuard::evaluate(std::string_view domain,
                                     std::span<const Label> labels) const {
    if (!valid_domain(domain) || labels.empty() || labels.size() > max_labels) {
        throw std::invalid_argument("Invalid egress policy fields");
    }
    if (!authority_.allows(domain)) return {false, "domain"};
    for (const auto& label : labels) {
        const auto decision = inspect(label);
        if (!decision.allowed) return decision;
    }
    return permit;
}

EgressResult EgressGuard::prepare(const ToolRequest& request) const {
    // Never consult destination policy for a tainted domain. In contrast
    // to the wire-level policy check, the domain itself carries a label.
    if (request.headers.size() > max_headers) return {{false, "headers"}, std::nullopt};
    for (const auto* label : {&request.control, &request.domain.label(),
                              &request.method.label(), &request.target.label(),
                              &request.body.label()}) {
        const auto decision = inspect(*label);
        if (!decision.allowed) return {decision, std::nullopt};
    }
    for (const auto& header : request.headers) {
        for (const auto* label : {&header.name.label(), &header.value.label()}) {
            const auto decision = inspect(*label);
            if (!decision.allowed) return {decision, std::nullopt};
        }
    }
    if (!valid_domain(request.domain.value()) || !authority_.allows(request.domain.value())) {
        return {{false, "domain"}, std::nullopt};
    }
    const auto& method = request.method.value();
    if (method != "GET" && method != "POST" && method != "PUT" && method != "HEAD") {
        return {{false, "method"}, std::nullopt};
    }
    if (!valid_target(request.target.value())) return {{false, "target"}, std::nullopt};
    if (!valid_headers(request.headers)) return {{false, "headers"}, std::nullopt};
    if (request.body.value().size() > max_body_bytes ||
        ((method == "GET" || method == "HEAD") && !request.body.value().empty())) {
        return {{false, "body"}, std::nullopt};
    }
    return {permit, PreparedRequest(authority_.holder(), request)};
}

} // namespace swarmos
