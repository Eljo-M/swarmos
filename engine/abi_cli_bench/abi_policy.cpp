// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "abi_cli_bench/abi_policy.hpp"
#include "memory/egress_guard.hpp"
#include "sandbox/jail.hpp"

#include <nlohmann/json.hpp>
#include <cmath>
#include <stdexcept>
#include <string>
#include <system_error>
#include <vector>

namespace swarmos {
namespace {
using Json = nlohmann::json;

void exact(const Json& object, std::initializer_list<const char*> names) {
    if (!object.is_object() || object.size() != names.size()) {
        throw std::invalid_argument("Unexpected policy request shape");
    }
    for (const auto name : names) {
        if (!object.contains(name)) throw std::invalid_argument("Missing policy field");
    }
}

const std::string& text(const Json& item) {
    if (!item.is_string()) throw std::invalid_argument("Expected string");
    return item.get_ref<const std::string&>();
}

std::vector<std::string> strings(const Json& items, std::size_t maximum) {
    if (!items.is_array() || items.size() > maximum) {
        throw std::invalid_argument("Expected bounded array of strings");
    }
    std::vector<std::string> out;
    out.reserve(items.size());
    for (const auto& item : items) out.push_back(text(item));
    return out;
}

Integrity integrity(const std::string& value) {
    if (value == "trusted") return Integrity::trusted;
    if (value == "untrusted") return Integrity::untrusted;
    throw std::invalid_argument("Unknown integrity");
}

Confidentiality confidentiality(const std::string& value) {
    if (value == "public") return Confidentiality::public_;
    if (value == "internal") return Confidentiality::internal;
    if (value == "secret") return Confidentiality::secret;
    throw std::invalid_argument("Unknown confidentiality");
}
} // namespace

Json evaluate_ifc(const Json& request) {
    exact(request, {"principal", "domain", "allow", "delegated", "labels"});
    const auto& actor = text(request.at("principal"));
    const auto& destination = text(request.at("domain"));
    const auto root = Capability(actor, strings(request.at("allow"), 256));
    const auto grant = root.attenuate(actor, strings(request.at("delegated"), 256));
    const auto& items = request.at("labels");
    if (!items.is_array() || items.empty() || items.size() > EgressGuard::max_labels) {
        throw std::invalid_argument("Expected bounded label set");
    }
    std::vector<Label> labels;
    labels.reserve(items.size());
    // Validate even labels following a denial. A malformed request is
    // distinguishable from a well-formed request with insufficient authority.
    for (const auto& item : items) {
        exact(item, {"principal", "integrity", "confidentiality"});
        labels.emplace_back(text(item.at("principal")), integrity(text(item.at("integrity"))),
                            confidentiality(text(item.at("confidentiality"))));
    }
    const auto decision = EgressGuard(grant).evaluate(destination, labels);
    return {{"allowed", decision.allowed}, {"reason", decision.reason}};
}

swarmos_status evaluate_exec(const Json& request, Json& response) {
    exact(request, {"argv", "timeout_ms"});
    auto argv = strings(request.at("argv"), 128);
    const auto& duration = request.at("timeout_ms");
    if (!duration.is_number()) return SWARMOS_INVALID;
    const double ms = duration.get<double>();
    if (!std::isfinite(ms) || ms < 1 || ms > 60000 || std::floor(ms) != ms) {
        return SWARMOS_INVALID;
    }
    const auto timeout = static_cast<std::uint32_t>(ms);
    try {
        auto result = run_jailed(argv, timeout);
        switch (result.status) {
        case JailStatus::timed_out:
        case JailStatus::output_limit:
            return SWARMOS_LIMIT;
        case JailStatus::signaled:
            return SWARMOS_DENIED;
        case JailStatus::exited:
            if (!verify_jail_receipt(argv, timeout, result)) return SWARMOS_INTERNAL;
            response = {{"exit_code", result.exit_code}, {"receipt", result.receipt}};
            return SWARMOS_OK;
        }
    } catch (const std::system_error& error) {
        const auto code = error.code();
        if (code == std::errc::no_such_file_or_directory) return SWARMOS_NOT_FOUND;
        if (code == std::errc::permission_denied || code == std::errc::operation_not_permitted ||
            code == std::errc::operation_not_supported || code == std::errc::executable_format_error) {
            return SWARMOS_DENIED;
        }
        return SWARMOS_IO;
    }
    return SWARMOS_INTERNAL;
}
} // namespace swarmos
