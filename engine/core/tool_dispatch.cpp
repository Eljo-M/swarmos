// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "core/tool_dispatch.hpp"
#include "core/wire_json.hpp"

#include <algorithm>
#include <set>
#include <stdexcept>
#include <utility>

namespace swarmos {

ToolDispatch::ToolDispatch(std::string principal, std::uint64_t subject,
                           std::string workspace, std::string environment,
                           std::vector<Binding> bindings, PolicyVm policy)
    : principal_(std::move(principal)), subject_(subject),
      workspace_(std::move(workspace)), environment_(std::move(environment)),
      policy_(std::move(policy)) {
    if (!valid_principal(principal_) || bindings.empty()) {
        throw std::invalid_argument("Missing actor or operations");
    }
    std::set<std::string> names;
    for (auto& item : bindings) {
        if (!item.invoke || !item.cost || !names.insert(item.versioned_name).second) {
            throw std::invalid_argument("Invalid or duplicate tool binding");
        }
        // Check the same version and dependency identifiers as the cache.
        (void)ToolCache::digest({item.versioned_name, "{}", workspace_, environment_,
            Label(principal_, Integrity::trusted, Confidentiality::public_), item.pure});
        if (!bindings_.emplace(item.operation, std::move(item)).second) {
            throw std::invalid_argument("Duplicate operation number");
        }
    }
}

std::optional<Speculator::Candidate> ToolDispatch::prepare(
        const Input& input, const PolicyGrant& grant, std::uint64_t now, bool warming) const {
    const auto pos = bindings_.find(input.operation);
    if (pos == bindings_.end()) return std::nullopt;
    const auto& tool = pos->second;
    auto label = input.arguments.label().join(input.control);
    if (!label.owned_by(principal_)) return std::nullopt;
    const bool low = label.integrity() == Integrity::trusted &&
                     label.confidentiality() == Confidentiality::public_;
    if (!low && (!tool.pure || warming)) return std::nullopt;
    if (warming && !tool.pure) return std::nullopt;
    PolicyRequest request{PolicyKind::tool, tool.operation, subject_, now, tool.cost};
    request.args[0] = input.arguments.value().size();
    request.args[1] = static_cast<std::uint64_t>(label.integrity());
    request.args[2] = static_cast<std::uint64_t>(label.confidentiality());
    request.args[3] = warming;
    if (!policy_.evaluate(request, grant).allowed) return std::nullopt;

    auto args = canonical_arguments(input.arguments.value());
    ToolCall call{tool.versioned_name, args, workspace_, environment_, std::move(label), tool.pure};
    auto compute = [args = std::move(args), invoke = tool.invoke] { return invoke(args); };
    return Speculator::Candidate{std::move(call), tool.cost, std::move(compute)};
}

std::optional<CacheReply> ToolDispatch::execute(
        const Input& input, const PolicyGrant& grant, std::uint64_t now,
        ToolCache& cache, Speculator* history) const {
    auto candidate = prepare(input, grant, now, false);
    if (!candidate) return std::nullopt;
    auto reply = cache.execute(candidate->call, candidate->execute);
    if (history && reply.output.exit_code == 0) {
        history->observe(candidate->call, reply.source == CacheSource::hit);
    }
    return reply;
}

Speculator::Report ToolDispatch::warm(
        std::span<const Input> catalog, const PolicyGrant& grant, std::uint64_t now,
        ToolCache& cache, Speculator& history, std::uint64_t budget) const {
    if (catalog.size() > bindings_.size()) throw std::invalid_argument("Oversize warm set");
    std::vector<Speculator::Candidate> pending;
    std::set<Operation> seen;
    for (const auto& input : catalog) {
        if (!seen.insert(input.operation).second) {
            throw std::invalid_argument("Duplicate warm operation");
        }
        if (auto candidate = prepare(input, grant, now, true)) {
            pending.push_back(std::move(*candidate));
        }
    }
    return history.prewarm(cache, pending, budget);
}

} // namespace swarmos
