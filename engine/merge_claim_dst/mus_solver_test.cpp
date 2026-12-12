// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "merge_claim_dst/mus_solver.hpp"

#include <algorithm>
#include <array>
#include <cstdlib>
#include <limits>
#include <numeric>
#include <random>
#include <stdexcept>
#include <thread>

namespace {
using namespace swarmos;
using Clause = MusSolver::Clause;
using Cnf = std::vector<Clause>;
using Ids = std::vector<std::size_t>;
using Status = MusStatus;

template<class Exception, class F>
void expect(F fn) {
    try {
        fn();
        assert(false);
    } catch (const Exception&) {}
}

bool brute(const Cnf& formula, const Ids& selection, unsigned count) {
    assert(count < 16);
    for (unsigned assignment = 0; assignment < (1u << count); ++assignment) {
        bool ok = true;
        for (auto index : selection) {
            bool clause = false;
            for (int literal : formula.at(index)) {
                const bool value = assignment & (1u << (std::abs(literal) - 1));
                if (value == (literal > 0)) {
                    clause = true;
                    break;
                }
            }
            if (!clause) {
                ok = false;
                break;
            }
        }
        if (ok) return true;
    }
    return false;
}

void model_check(const Cnf& input, const Ids& rows, const MusResult& answer) {
    assert(answer.status == Status::satisfiable && answer.core.empty());
    int previous = 0;
    for (int lit : answer.model) {
        assert(std::abs(lit) > previous);
        previous = std::abs(lit);
    }
    for (auto id : rows) {
        const auto holds = [&](int lit) {
            return std::find(answer.model.begin(), answer.model.end(), lit) != answer.model.end();
        };
        assert(std::any_of(input.at(id).begin(), input.at(id).end(), holds));
    }
}

// This reference enumerates assignments without using propagation,
// normalization, watched lists, implication traces or solver ordering.
void reference(const Cnf& formula, unsigned n) {
    const MusSolver solver(formula);
    Ids all(formula.size());
    std::iota(all.begin(), all.end(), 0);
    const auto result = solver.solve();
    assert(result.stats.queries <= formula.size() + 1);
    if (brute(formula, all, n)) {
        model_check(formula, all, result);
        assert(result.model.size() == solver.variables());
        return;
    }
    assert(result.status == Status::unsatisfiable && result.model.empty());
    assert(!result.core.empty() && std::is_sorted(result.core.begin(), result.core.end()));
    assert(std::adjacent_find(result.core.begin(), result.core.end()) == result.core.end());
    assert(!brute(formula, result.core, n));
    for (auto id : result.core) {
        auto subset = result.core;
        std::erase(subset, id);
        assert(brute(formula, subset, n));
        model_check(formula, subset, solver.check(subset));
    }
}

void randomized() {
    std::mt19937 rng(0x9ca7e25u);
    for (int test = 0; test < 3000; ++test) {
        const unsigned n = 1 + rng() % 8;
        Cnf input(rng() % (6 * n + 1));
        for (auto& clause : input) {
            const unsigned size = test % 3 == 0 ? rng() % 8 : 2 + rng() % 3;
            for (unsigned i = 0; i < size; ++i) {
                const int literal = 1 + rng() % n;
                clause.push_back(rng() & 1 ? literal : -literal);
            }
        }
        reference(input, n);
    }
}

Cnf cycle(int n) {
    Cnf formula;
    for (int i = 1; i <= n; ++i) {
        const int next = 1 + i % n;
        formula.push_back({i, next});
        formula.push_back({-i, -next});
    }
    return formula;
}

void rings() {
    for (int i = 2; i <= 10; ++i) reference(cycle(i), i);
    const auto even = MusSolver(cycle(2048)).solve();
    assert(even.status == Status::satisfiable && even.stats.decisions == 1);
    const auto odd = MusSolver(cycle(101)).solve();
    assert(odd.status == Status::unsatisfiable && odd.core.size() == 202);
    assert(odd.stats.decisions > 0 && odd.stats.backtracks > 0);
    auto linked = cycle(3);
    linked.push_back({4, -4});
    linked.push_back({5, 6});
    linked.push_back({-6, 5});
    linked.push_back({5, 6});
    reference(linked, 6);
    const auto selection = MusSolver(linked).solve().core;
    assert(selection == Ids({0, 1, 2, 3, 4, 5}));

    using View = std::pair<std::string_view, std::string_view>;
    const std::array<View, 3> triangle{{{"c","a"}, {"a","b"}, {"b","c"}}};
    assert(minimal_conflict(triangle) == std::vector<std::string>({"c", "a"}));
    const std::vector<std::pair<std::string, std::string>> self{{"self", "self"}};
    assert(minimal_conflict(self) == std::vector<std::string>({"self"}));
    assert(minimal_conflict(std::span<const View>{}).empty());
    const std::array<View, 1> missing{{{"", "b"}}};
    expect<std::invalid_argument>([&] { (void)minimal_conflict(missing); });
}

void bounds() {
    const auto big = std::numeric_limits<int>::max();
    const Cnf sparse{{1, 1}, {big, -1}, {7, -7}};
    const MusSolver solver(sparse);
    assert(solver.variables() == 3 && solver.clauses() == 3);
    assert(solver.solve().model == Clause({1, -7, big}));
    assert(solver.check(Ids{2}).model == Clause({-1, -7, -big}));
    expect<std::invalid_argument>([&] { (void)solver.check(Ids{1, 1}); });
    expect<std::invalid_argument>([&] { (void)solver.check(Ids{2, 1}); });
    expect<std::invalid_argument>([&] { (void)solver.check(Ids{3}); });
    expect<std::invalid_argument>([] { MusSolver bad(Cnf{{0}}); });
    expect<std::invalid_argument>([] { MusSolver bad(Cnf{{std::numeric_limits<int>::min()}}); });
    expect<std::length_error>([] { MusSolver bad(Cnf(MusSolver::max_clauses + 1)); });
    expect<std::length_error>([] { MusSolver bad(Cnf{Clause(MusSolver::max_literals + 1, 1)}); });
    expect<std::length_error>([] {
        Clause literals(MusSolver::max_variables + 1);
        std::iota(literals.begin(), literals.end(), 1);
        MusSolver bad(Cnf{std::move(literals)});
    });
    reference({}, 0);
    reference({{}, {}}, 0);
    reference({{1, -1}, {2, 2}, {-2}, {3}, {-3}}, 3);
    reference({{1, 2}, {-1, 2}, {1, -2}, {-1, -2}}, 2);

    const MusSolver constrained(cycle(7));
    const auto normal = constrained.solve();
    assert(normal.stats.queries > 1 && normal.stats.decisions && normal.stats.work);
    const MusLimits exact{normal.stats.work, normal.stats.decisions, normal.stats.queries};
    assert(constrained.solve(exact).stats == normal.stats);
    for (int i = 0; i < 3; ++i) {
        auto limits = exact;
        if (i == 0) --limits.work;
        if (i == 1) --limits.decisions;
        if (i == 2) --limits.queries;
        const auto answer = constrained.solve(limits);
        assert(answer.status == Status::limit && answer.core.empty() && answer.model.empty());
        assert(answer.stats.work <= limits.work && answer.stats.decisions <= limits.decisions);
        assert(answer.stats.queries <= limits.queries);
    }
}

void deep() {
    // A large iterative trail with a single contradictory leaf. Subset
    // verification returns the whole necessary chain in one oracle call.
    Cnf chain{{1}};
    for (int i = 1; i < 10000; ++i) chain.push_back({-i, i + 1});
    chain.push_back({-10000});
    const MusSolver solver(chain);
    Ids all(chain.size());
    std::iota(all.begin(), all.end(), 0);
    const auto conflict = solver.check(all);
    assert(conflict.status == Status::unsatisfiable && conflict.core == all);
    assert(!conflict.stats.decisions && conflict.stats.implications == 10000);
    assert(solver.solve({1000000, 500, 2}).status == Status::limit);
    Cnf independent;
    for (int i = 1; i < 40000; i += 2) independent.push_back({i, i + 1});
    const auto many = MusSolver(independent).solve();
    assert(many.status == Status::satisfiable && many.stats.decisions == independent.size());
}

void concurrent() {
    const MusSolver solver(cycle(17));
    const auto reference_result = solver.solve();
    std::vector<std::jthread> workers;
    for (int thread = 0; thread < 6; ++thread) {
        workers.emplace_back([&] {
            for (int i = 0; i < 24; ++i) {
                const auto actual = solver.solve();
                assert(actual.status == Status::unsatisfiable);
                assert(actual.core == reference_result.core && actual.stats == reference_result.stats);
            }
        });
    }
}
} // namespace

int main() {
    bounds();
    rings();
    randomized();
    deep();
    concurrent();
}
