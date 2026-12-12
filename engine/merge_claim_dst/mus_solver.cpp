// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/mus_solver.hpp"

#include <algorithm>
#include <array>
#include <cstdlib>
#include <limits>
#include <stdexcept>

namespace swarmos {
namespace {

using Id = std::size_t;
using Clause = MusSolver::Clause;
using Matrix = std::vector<Clause>;
constexpr Id none = std::numeric_limits<Id>::max();

Id variable(int literal) noexcept {
    return static_cast<Id>(std::abs(literal) - 1);
}

Id slot(int literal) noexcept {
    return 2 * variable(literal) + (literal < 0);
}

struct Exhausted {};

class Meter {
    MusLimits limits_;
    MusStats& stats_;

    static void charge(std::uint64_t& current, std::uint64_t limit, std::uint64_t cost) {
        if (cost > limit - current) throw Exhausted{};
        current += cost;
    }
public:
    Meter(MusLimits limits, MusStats& stats) : limits_(limits), stats_(stats) {}
    void work(std::uint64_t cost = 1) { charge(stats_.work, limits_.work, cost); }
    void query() { charge(stats_.queries, limits_.queries, 1); }
    void decision() { charge(stats_.decisions, limits_.decisions, 1); }
    void implication() noexcept { ++stats_.implications; }
    void conflict() noexcept { ++stats_.conflicts; }
    void backtrack() noexcept { ++stats_.backtracks; }
};

// Watches are local to a query. Each clause has two distinct watched
// positions except for unit clauses, which are assigned at the root.
// A watch moved to a non-false literal remains valid after backtracking.
class Oracle {
    struct Frame {
        int literal;
        Id checkpoint;
        Id cursor;
        bool reversed;
    };
    struct Assignment {
        int literal{};
        Id reason = none;
        Id depth{};
    };
    struct Row {
        std::array<Id, 2> watch{0, 1};
        std::uint64_t visited{};
        bool used{};
    };

    Meter& meter_;
    const Matrix& clauses_;
    std::span<const Id> subset_;
    std::vector<Assignment> values_;
    std::vector<Row> rows_;
    std::vector<std::vector<Id>> watchers_;
    std::vector<int> trail_;
    std::vector<Frame> frames_;
    std::vector<Id> pending_;
    Id propagated_{};
    Id cursor_{};
    std::uint64_t generation_{};

    int assigned(int literal) const noexcept {
        return values_[variable(literal)].literal;
    }

    void bind(int literal, Id reason) {
        if (reason != none) meter_.implication();
        values_[variable(literal)] = {literal, reason, frames_.size()};
        trail_.push_back(literal);
    }

    Id initialize() {
        for (const auto id : subset_) {
            meter_.work();
            const auto& clause = clauses_[id];
            if (clause.empty()) return id;
            if (clause.size() == 1) {
                const auto literal = clause.front();
                if (assigned(literal) == -literal) return id;
                if (!assigned(literal)) bind(literal, id);
            } else {
                watchers_[slot(clause[0])].push_back(id);
                watchers_[slot(clause[1])].push_back(id);
            }
        }
        return none;
    }

    Id propagate() {
        while (propagated_ < trail_.size()) {
            const int falsified = -trail_[propagated_++];
            auto& watching = watchers_[slot(falsified)];
            for (Id i = 0; i < watching.size();) {
                meter_.work();
                const auto id = watching[i];
                const auto& clause = clauses_[id];
                auto& positions = rows_[id].watch;
                const Id side = clause[positions[0]] == falsified ? 0 : 1;
                const Id other = positions[1 - side];
                const int remaining = clause[other];
                if (assigned(remaining) == remaining) {
                    ++i;
                    continue;
                }
                bool moved = false;
                for (Id k = 0; k < clause.size(); ++k) {
                    meter_.work();
                    if (k == other || assigned(clause[k]) == -clause[k]) continue;
                    positions[side] = k;
                    watchers_[slot(clause[k])].push_back(id);
                    watching[i] = watching.back();
                    watching.pop_back();
                    moved = true;
                    break;
                }
                if (moved) continue;
                if (assigned(remaining) == -remaining) return id;
                bind(remaining, id);
                ++i;
            }
        }
        return none;
    }

    // Every visited clause justifies the current conflict. Walk reasons
    // afresh because a different branch may use a different implication
    // chain for the same clause. The union covers all closed search leaves.
    Id trace(Id conflict) {
        meter_.conflict();
        ++generation_;
        Id deepest = 0;
        pending_.push_back(conflict);
        rows_[conflict].visited = generation_;
        while (!pending_.empty()) {
            const auto id = pending_.back();
            pending_.pop_back();
            rows_[id].used = true;
            for (const int literal : clauses_[id]) {
                meter_.work();
                const auto& entry = values_[variable(literal)];
                if (entry.reason == none) {
                    deepest = std::max(deepest, entry.depth);
                } else if (rows_[entry.reason].visited != generation_) {
                    rows_[entry.reason].visited = generation_;
                    pending_.push_back(entry.reason);
                }
            }
        }
        return deepest;
    }

    // No decision deeper than the last conflict dependency can repair it.
    // Undo both tried polarities of exhausted frames, then flip the next
    // live decision. The stack and trail avoid recursion on long chains.
    bool backtrack(Id deepest) {
        if (deepest == 0) return false;
        frames_.resize(deepest);
        while (!frames_.empty()) {
            meter_.backtrack();
            auto& frame = frames_.back();
            if (frame.reversed) {
                frames_.pop_back();
                continue;
            }
            meter_.work(trail_.size() - frame.checkpoint);
            while (trail_.size() > frame.checkpoint) {
                values_[variable(trail_.back())] = {};
                trail_.pop_back();
            }
            propagated_ = trail_.size();
            cursor_ = frame.cursor;
            frame.reversed = true;
            bind(-frame.literal, none);
            return true;
        }
        return false;
    }

    // The prefix before cursor_ was satisfied by earlier assignments. A
    // branch restores its own cursor along with its original assignments.
    int choose() {
        for (; cursor_ < subset_.size(); ++cursor_) {
            int next = 0;
            bool satisfied = false;
            for (const auto literal : clauses_[subset_[cursor_]]) {
                meter_.work();
                const auto value = assigned(literal);
                if (value == literal) {
                    satisfied = true;
                    break;
                }
                if (!value && !next) next = literal;
            }
            if (!satisfied) {
                if (!next) throw std::logic_error("Missed Boolean conflict");
                return next;
            }
        }
        return 0;
    }

public:
    Oracle(Meter& meter, const Matrix& clauses, std::span<const Id> subset, Id variables)
        : meter_(meter), clauses_(clauses), subset_(subset), values_(variables),
          rows_(clauses.size()), watchers_(2 * variables) {}

    bool satisfiable() {
        auto conflict = initialize();
        for (;;) {
            if (conflict == none) conflict = propagate();
            if (conflict != none) {
                if (!backtrack(trace(conflict))) return false;
                conflict = none;
                continue;
            }
            const auto choice = choose();
            if (!choice) return true;
            meter_.decision();
            frames_.push_back({choice, trail_.size(), cursor_, false});
            bind(choice, none);
        }
    }

    std::vector<Id> proof() const {
        std::vector<Id> result;
        for (const auto id : subset_) {
            if (rows_[id].used) result.push_back(id);
        }
        return result;
    }

    std::vector<int> model(const std::vector<int>& variables) const {
        std::vector<int> result;
        result.reserve(variables.size());
        for (Id index = 0; index < variables.size(); ++index) {
            result.push_back(values_[index].literal > 0 ? variables[index] : -variables[index]);
        }
        return result;
    }
};

MusResult run(const Matrix& clauses, const std::vector<int>& variables, std::span<const Id> active,
              MusLimits limits, bool shrink) {
    MusResult result;
    Meter meter(limits, result.stats);
    try {
        auto query = [&](std::span<const Id> subset, bool initial) {
            meter.query();
            meter.work(clauses.size() + 3 * variables.size() + subset.size());
            Oracle oracle(meter, clauses, subset, variables.size());
            if (oracle.satisfiable()) {
                if (initial) result.model = oracle.model(variables);
                return true;
            }
            result.core = oracle.proof();
            return false;
        };
        if (query(active, true)) {
            result.status = MusStatus::satisfiable;
            return result;
        }
        if (shrink) {
            // If deleting a row leaves a model, deleting additional rows
            // preserves that model. Thus a necessary row stays necessary
            // and each original row needs at most one deletion query.
            Id before = clauses.size();
            std::vector<Id> candidate;
            while (result.core.size() > 1) {
                const auto& core = result.core;
                const auto until = std::lower_bound(core.begin(), core.end(), before);
                if (until == core.begin()) break;
                before = *(until - 1);
                candidate.clear();
                candidate.reserve(core.size() - 1);
                for (auto id : core) {
                    if (id != before) candidate.push_back(id);
                }
                (void)query(candidate, false);
            }
        }
        result.status = MusStatus::unsatisfiable;
    } catch (const Exhausted&) {
        result.status = MusStatus::limit;
        result.core.clear();
        result.model.clear();
    }
    return result;
}

template<class String>
std::vector<std::string> witness(std::span<const std::pair<String, String>> edges) {
    if (edges.empty()) return {};
    const auto& [a, b] = edges.front();
    if (a.empty() || b.empty()) throw std::invalid_argument("Missing claim identity");
    if (a == b) return {std::string(a)};
    return {std::string(a), std::string(b)};
}
} // namespace

std::vector<std::string> minimal_conflict(
        std::span<const std::pair<std::string_view, std::string_view>> edges) {
    return witness(edges);
}

std::vector<std::string> minimal_conflict(
        std::span<const std::pair<std::string, std::string>> edges) {
    return witness(edges);
}

MusSolver::MusSolver(std::vector<Clause> clauses) : clauses_(std::move(clauses)) {
    if (clauses_.size() > max_clauses) throw std::length_error("Too many clauses");
    Id literals = 0;
    for (const auto& clause : clauses_) {
        if (clause.size() > max_literals - literals) throw std::length_error("Too many literals");
        literals += clause.size();
        for (auto literal : clause) {
            if (!literal || literal == std::numeric_limits<int>::min()) {
                throw std::invalid_argument("Invalid signed literal");
            }
            variables_.push_back(std::abs(literal));
        }
    }
    std::sort(variables_.begin(), variables_.end());
    variables_.erase(std::unique(variables_.begin(), variables_.end()), variables_.end());
    if (variables_.size() > max_variables) throw std::length_error("Too many variables");

    // Preserve occurrence order for deterministic branching. Tag by row
    // rather than clearing a full variable array per clause.
    std::vector<Id> seen(2 * variables_.size(), none);
    for (Id id = 0; id < clauses_.size(); ++id) {
        auto& clause = clauses_[id];
        Id count = 0;
        bool tautology = false;
        for (int literal : clause) {
            const auto pos = std::lower_bound(variables_.begin(), variables_.end(), std::abs(literal));
            const int index = 1 + static_cast<int>(pos - variables_.begin());
            const int mapped = literal > 0 ? index : -index;
            if (seen[slot(mapped)] == id) continue;
            if (seen[slot(-mapped)] == id) {
                tautology = true;
                break;
            }
            seen[slot(mapped)] = id;
            clause[count++] = mapped;
        }
        clause.resize(tautology ? 0 : count);
        if (!tautology) active_.push_back(id);
    }
}

MusResult MusSolver::solve(MusLimits limits) const {
    return run(clauses_, variables_, active_, limits, true);
}

MusResult MusSolver::check(std::span<const Id> subset, MusLimits limits) const {
    std::vector<Id> filtered;
    filtered.reserve(std::min(subset.size(), clauses_.size()));
    Id previous = none;
    for (auto id : subset) {
        if (id >= clauses_.size() || (previous != none && id <= previous)) {
            throw std::invalid_argument("Expected increasing clause indices in range");
        }
        previous = id;
        if (std::binary_search(active_.begin(), active_.end(), id)) filtered.push_back(id);
    }
    return run(clauses_, variables_, filtered, limits, false);
}
} // namespace swarmos
