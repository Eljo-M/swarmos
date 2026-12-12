// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "sandbox/policy_vm.hpp"
#include "storage/speculator.hpp"

#include <map>

namespace swarmos {

// Construct one immutable table for a fixed workspace snapshot, environment
// and principal. Tool implementations and grants are supplied by the host.
// Callers can select operations and submit data, never select a callback,
// declare purity, supply costs, or choose a cache namespace.
class ToolDispatch {
public:
    using Operation = std::uint32_t;
    using Invoke = std::function<ToolOutput(std::string_view)>;
    struct Binding {
        Operation operation;
        std::string versioned_name;
        bool pure;
        std::uint64_t cost;
        Invoke invoke;
    };
    struct Input {
        Operation operation;
        Labeled<std::string> arguments;
        Label control;
    };

    ToolDispatch(std::string principal, std::uint64_t subject,
                 std::string workspace, std::string environment,
                 std::vector<Binding> bindings, PolicyVm policy);

    // Every lookup passes through policy even if a less restricted request
    // already populated this cache. Denial reveals no cache hit information.
    [[nodiscard]] std::optional<CacheReply> execute(
        const Input& input, const PolicyGrant& grant, std::uint64_t now,
        ToolCache& cache, Speculator* history = nullptr) const;

    // The scheduler supplies a fixed virtual tick and a bounded reservation.
    // Only trusted public inputs to eligible pure tools enter the warm set.
    [[nodiscard]] Speculator::Report warm(
        std::span<const Input> catalog, const PolicyGrant& grant, std::uint64_t now,
        ToolCache& cache, Speculator& history, std::uint64_t budget) const;

private:
    std::string principal_;
    std::uint64_t subject_;
    std::string workspace_;
    std::string environment_;
    std::map<Operation, Binding> bindings_;
    PolicyVm policy_;
    [[nodiscard]] std::optional<Speculator::Candidate> prepare(
        const Input& input, const PolicyGrant& grant, std::uint64_t now, bool warming) const;
};

} // namespace swarmos
