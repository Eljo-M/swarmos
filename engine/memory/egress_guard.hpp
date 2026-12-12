// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "memory/ifc_lattice.hpp"

#include <cstddef>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace swarmos {

struct EgressDecision {
    bool allowed;
    std::string_view reason; // Stable literals only. Never return the rejected bytes.
    bool operator==(const EgressDecision&) const = default;
};

using OutboundText = Labeled<std::string>;

struct OutboundHeader {
    OutboundText name;
    OutboundText value;
};

// The host must carry dependencies that selected this action, even when
// the action's literal payload is public. Include tool outputs that chose
// whether to issue a request and values used to select parameters.
struct ToolRequest {
    Label control;
    OutboundText domain;
    OutboundText method;
    OutboundText target;
    std::vector<OutboundHeader> headers;
    OutboundText body;
};

class EgressGuard;

// The adapter receives only the checked request, detached from caller-owned
// buffers. Use the domain for HTTPS authority and certificate validation.
// No ambient credentials, automatic redirects or alternate routing headers.
// A redirect requires a new decision including the response's control label.
class PreparedRequest final {
public:
    [[nodiscard]] const std::string& principal() const noexcept { return principal_; }
    [[nodiscard]] const std::string& domain() const noexcept { return domain_; }
    [[nodiscard]] const std::string& method() const noexcept { return method_; }
    [[nodiscard]] const std::string& target() const noexcept { return target_; }
    [[nodiscard]] const auto& headers() const noexcept { return headers_; }
    [[nodiscard]] const std::string& body() const noexcept { return body_; }

private:
    friend class EgressGuard;
    PreparedRequest(const std::string& holder, const ToolRequest& request);

    std::string principal_;
    std::string domain_;
    std::string method_;
    std::string target_;
    std::vector<std::pair<std::string, std::string>> headers_;
    std::string body_;
};

struct EgressResult {
    EgressDecision decision;
    std::optional<PreparedRequest> request;
};

class EgressGuard final {
public:
    static constexpr std::size_t max_labels = 4096;
    static constexpr std::size_t max_headers = 64;
    static constexpr std::size_t max_header_bytes = 32768;
    static constexpr std::size_t max_target_bytes = 8192;
    static constexpr std::size_t max_body_bytes = 16 * 1024 * 1024;

    // Only a trusted host supplies the effective capability. Payloads and
    // metadata cannot grant authority or change the calling principal.
    explicit EgressGuard(Capability authority) : authority_(std::move(authority)) {}

    [[nodiscard]] EgressGuard delegate(std::string holder,
                                       std::vector<std::string> requested) const;

    // Wire decision for ifc_policy.schema.json. Invalid shape throws
    // invalid_argument, denial of a well-formed request returns a reason.
    [[nodiscard]] EgressDecision evaluate(std::string_view domain,
                                          std::span<const Label> labels) const;

    // Concrete outgoing tool boundary. The caller must keep its request
    // stable during this call. Only a successful result contains bytes.
    [[nodiscard]] EgressResult prepare(const ToolRequest& request) const;

private:
    Capability authority_;
    [[nodiscard]] EgressDecision inspect(const Label& label) const;
};

} // namespace swarmos
