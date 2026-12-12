// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstddef>
#include <cstdint>
#include <span>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace swarmos {

// A directed declaration represents an undirected incompatibility. The host
// supplies only surviving edges, ordered by claim then declaration position.
// Every edge is already an inclusion-minimal witness, including in cycles.
[[nodiscard]] std::vector<std::string> minimal_conflict(
    std::span<const std::pair<std::string_view, std::string_view>> edges);
[[nodiscard]] std::vector<std::string> minimal_conflict(
    std::span<const std::pair<std::string, std::string>> edges);

enum class MusStatus : std::uint8_t { satisfiable, unsatisfiable, limit };

struct MusLimits {
    // Cumulative across all subset queries in one solve. Work includes
    // literal inspections, watch maintenance, proof walks and oracle setup.
    std::uint64_t work = 64'000'000;
    std::uint64_t decisions = 500'000;
    std::uint64_t queries = 65'537;
};

struct MusStats {
    std::uint64_t work{};
    std::uint64_t decisions{};
    std::uint64_t queries{};
    std::uint64_t conflicts{};
    std::uint64_t implications{};
    std::uint64_t backtracks{};
    bool operator==(const MusStats&) const = default;
};

struct MusResult {
    MusStatus status = MusStatus::limit;
    // Increasing zero-based original clause indices, empty unless UNSAT.
    std::vector<std::size_t> core;
    // SAT only. One signed literal per distinct original variable, ordered
    // by magnitude. Unconstrained variables default to false.
    std::vector<int> model;
    MusStats stats;
};

// Reentrant solver for CNF. Each signed literal is a nonzero variable ID
// with negative polarity denoting negation. Empty clauses are inconsistent.
// Zero and INT_MIN are invalid. Sparse variable IDs do not imply sparse
// allocations. Input capacities also apply to duplicate and tautology rows.
class MusSolver {
public:
    using Clause = std::vector<int>;
    static constexpr std::size_t max_clauses = 65536;
    static constexpr std::size_t max_variables = 65536;
    static constexpr std::size_t max_literals = 1048576;

    explicit MusSolver(std::vector<Clause> clauses);
    [[nodiscard]] std::size_t variables() const noexcept { return variables_.size(); }
    [[nodiscard]] std::size_t clauses() const noexcept { return clauses_.size(); }

    // On UNSAT, every member of the returned core is necessary relative
    // to the other members. Multiple minimal cores may exist. Exhaustion at
    // any point returns limit and no candidate core or partial assignment.
    [[nodiscard]] MusResult solve(MusLimits limits = {}) const;

    // Check an arbitrary strictly increasing subset without shrinking it.
    // An UNSAT result here is a sufficient proof slice, possibly redundant.
    [[nodiscard]] MusResult check(std::span<const std::size_t> subset,
                                  MusLimits limits = {}) const;

private:
    std::vector<Clause> clauses_;
    std::vector<int> variables_;
    std::vector<std::size_t> active_;
};

} // namespace swarmos
