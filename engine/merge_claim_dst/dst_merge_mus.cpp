// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "merge_claim_dst/ast_merge.hpp"
#include "merge_claim_dst/claim_dag.hpp"
#include "merge_claim_dst/mus_solver.hpp"

#include <algorithm>
#include <array>
#include <charconv>
#include <cstdint>
#include <iostream>
#include <limits>
#include <numeric>
#include <random>
#include <set>
#include <stdexcept>
#include <string>
#include <string_view>
#include <vector>

namespace {
using namespace swarmos;
using Seed = std::uint64_t;
using Random = std::mt19937_64;
using Revisions = std::array<MergeVariant, 3>;
using Clauses = std::vector<MusSolver::Clause>;
using Subset = std::vector<std::size_t>;

struct Counts {
    Seed merged{}, conflicts{}, permutations{}, cnf{}, cores{}, deletions{}, closures{};
};

void require(bool value, std::string_view reason) {
    if (!value) throw std::runtime_error(std::string(reason));
}

struct Range {
    Seed first = 1;
    Seed size = 64;
};

Range options(int argc, char** argv) {
    Range range;
    std::set<std::string_view> assigned;
    for (int i = 1; i < argc; i += 2) {
        const std::string_view key = argv[i];
        require(i + 1 < argc && assigned.insert(key).second, "Duplicate or incomplete option");
        const std::string_view raw = argv[i + 1];
        Seed value{};
        const auto end = raw.data() + raw.size();
        const auto parsed = std::from_chars(raw.data(), end, value);
        require(parsed.ec == std::errc{} && parsed.ptr == end, "Expected unsigned seed or count");
        if (key == "--seed") range.first = value;
        else if (key == "--seeds") range.size = value;
        else throw std::invalid_argument("Unknown option");
    }
    require(range.size && range.size <= 100000, "Invalid seed count");
    require(range.size - 1 <= std::numeric_limits<Seed>::max() - range.first, "Seed overflow");
    return range;
}

// Use the generator directly to reproduce the same draw order across standard libraries.
template<class Container>
void reorder(Container& items, Random& random) {
    for (auto n = items.size(); n > 1; --n) std::swap(items[n - 1], items[random() % n]);
}

struct Language {
    std::string_view name;
    std::string_view header;
    std::string_view end;
    std::string_view terminator;
};

constexpr std::array<Language, 4> languages{{
    {"cpp", "int a,b,c,d,e;\nvoid f() {\n", "}\n", ";"},
    {"go", "package p\nvar a,b,c,d,e int\nfunc f() {\n", "}\n", ""},
    {"js", "let a,b,c,d,e;\nfunction f() {\n", "}\n", ";"},
    {"python", "def f():\n    global a,b,c,d,e\n", "", ""}
}};

using Fields = std::array<int, 5>;

std::string render(const Language& language, Fields fields) {
    std::string bytes(language.header);
    for (std::size_t i = 0; i < fields.size(); ++i) {
        if (fields[i] < 0) continue;
        bytes += "    ";
        bytes += "abcde"[i];
        bytes += " = ";
        bytes += std::to_string(fields[i]);
        bytes += language.terminator;
        bytes += '\n';
    }
    bytes += language.end;
    return bytes;
}

void check_order(const Language& language, Fields original, std::array<Fields, 3> changed,
                 std::optional<Fields> expected, Counts& counts) {
    const auto base = render(language, original);
    const Revisions writers{{
        {"first", render(language, changed[0])},
        {"second", render(language, changed[1])},
        {"third", render(language, changed[2])}
    }};
    std::array<unsigned, 3> order{0, 1, 2};
    std::optional<MergeResult> decision;
    do {
        Revisions variants{writers[order[0]], writers[order[1]], writers[order[2]]};
        auto outcome = merge_ast(language.name, base, variants);
        if (decision) require(outcome == *decision, "Arrival order changed merge decision");
        else decision = outcome;
        if (expected) {
            if (!outcome.conflicts.empty() || !outcome.merged) {
                std::cerr << "Base " << base;
                for (const auto& writer : writers) std::cerr << writer.id << ' ' << writer.source;
                for (const auto& c : outcome.conflicts) std::cerr << c.symbol << ' ' << c.reason << '\n';
                throw std::runtime_error("Lost independent edit");
            }
            require(*outcome.merged == render(language, *expected), "Unexpected merged bytes");
            ++counts.merged;
        } else {
            require(!outcome.merged && !outcome.conflicts.empty(), "Lost conflicting change");
            for (const auto& conflict : outcome.conflicts) {
                require(!conflict.symbol.empty() && !conflict.reason.empty(), "Empty descriptor");
                require(conflict.variants == std::vector<std::string>{"first", "second"},
                        "Conflict attributed to the wrong writers");
            }
            ++counts.conflicts;
        }
        ++counts.permutations;
    } while (std::next_permutation(order.begin(), order.end()));
}

void merge_scenarios(const Language& lang, Random& random, std::string& phase, Counts& counts) {
    Fields original{};
    for (auto& n : original) n = static_cast<int>(random() % 10000);
    std::array<std::size_t, 5> indices{0, 1, 2, 3, 4};
    reorder(indices, random);
    const auto [i, j, k, l, m] = indices;
    phase = std::string(lang.name) + "/independent";
    auto x = original, y = original, z = original, desired = original;
    desired[i] = x[i] += 1;
    desired[j] = y[j] += 2;
    desired[k] = z[k] += 3;
    check_order(lang, original, {x, y, z}, desired, counts);

    phase = std::string(lang.name) + "/convergent";
    auto same = x;
    same[l] += 2;
    desired = same;
    desired[k] = z[k];
    check_order(lang, original, {x, same, z}, desired, counts);

    phase = std::string(lang.name) + "/divergent";
    auto other = original;
    other[i] += 2;
    check_order(lang, original, {x, other, z}, std::nullopt, counts);
    phase = std::string(lang.name) + "/delete-update";
    other[i] = -1;
    check_order(lang, original, {x, other, z}, std::nullopt, counts);
    phase = std::string(lang.name) + "/independent-delete";
    desired = other;
    desired[k] = z[k];
    desired[j] = y[j];
    check_order(lang, original, {other, y, z}, desired, counts);

    phase = std::string(lang.name) + "/nested-insert";
    auto reduced = original;
    reduced[1] = reduced[2] = -1;
    x = y = z = reduced;
    x[1] = original[1];
    y[2] = original[2];
    const auto target = (m == 1 || m == 2) ? 4 : m;
    z[target] += 7;
    desired = original;
    desired[target] = z[target];
    check_order(lang, reduced, {x, y, z}, desired, counts);
    phase = std::string(lang.name) + "/nested-collision";
    y = x;
    ++y[1];
    check_order(lang, reduced, {x, y, z}, std::nullopt, counts);
}

// Exhaustive assignment enumeration is independent of the watched-literal
// solver. Enumerate the full variable space including unrelated clauses.
bool true_under(const MusSolver::Clause& clause, unsigned assignment) {
    for (const int literal : clause) {
        const unsigned index = static_cast<unsigned>((literal > 0 ? literal : -literal) - 1);
        const bool bit = (assignment & (1u << index)) != 0;
        if (bit == (literal > 0)) return true;
    }
    return false;
}

bool satisfiable(const Clauses& formula, const Subset& chosen, unsigned variables) {
    for (unsigned bits = 0; bits < (1u << variables); ++bits) {
        if (std::all_of(chosen.begin(), chosen.end(), [&](auto i) {
            return true_under(formula.at(i), bits);
        })) return true;
    }
    return false;
}

void compare_formula(const Clauses& formula, unsigned variables, Counts& counts) {
    Subset all(formula.size());
    std::iota(all.begin(), all.end(), 0);
    const bool has_model = satisfiable(formula, all, variables);
    const auto result = MusSolver(formula).solve();
    ++counts.cnf;
    if (has_model) {
        require(result.status == MusStatus::satisfiable && result.core.empty(), "False contradiction");
        require(result.model.size() == variables, "Incomplete assignment");
        unsigned assignment = 0;
        for (unsigned i = 0; i < variables; ++i) {
            const auto literal = result.model.at(i);
            require(literal == static_cast<int>(i+1) || literal == -static_cast<int>(i+1),
                    "Model variable mismatch");
            if (literal > 0) assignment |= 1u << i;
        }
        for (const auto& clause : formula) require(true_under(clause, assignment), "Invalid model");
        return;
    }
    require(result.status == MusStatus::unsatisfiable && result.model.empty(), "Missed contradiction");
    require(!satisfiable(formula, result.core, variables), "Consistent witness");
    for (std::size_t i = 0; i < result.core.size(); ++i) {
        auto reduced = result.core;
        reduced.erase(reduced.begin() + static_cast<std::ptrdiff_t>(i));
        require(satisfiable(formula, reduced, variables), "Redundant witness clause");
        ++counts.deletions;
    }
    ++counts.cores;
}

void parity_cycle(Random& random, Counts& counts) {
    const int n = 3 + static_cast<int>(random() % 5);
    std::vector<int> vertices(n);
    std::iota(vertices.begin(), vertices.end(), 1);
    reorder(vertices, random);
    Clauses links;
    for (int i = 0; i < n; ++i) {
        const int a = vertices[i];
        const int b = (random() & 1 ? 1 : -1) * vertices[(i + 1) % n];
        links.push_back({a, b});
        links.push_back({-a, -b});
    }
    // Invert one relation to force the other parity class. Each case
    // includes satisfiable distractors, a duplicate and a tautology.
    for (int trial = 0; trial < 2; ++trial) {
        Clauses formula = links;
        formula.push_back({n+1, n+2});
        formula.push_back({-(n+2)});
        formula.push_back({1, -1});
        formula.push_back(links[random() % links.size()]);
        reorder(formula, random);
        compare_formula(formula, n + 2, counts);
        links[0][1] *= -1;
        links[1][1] *= -1;
    }
}

void claim_cycle(Random& random, Counts& counts) {
    const unsigned size = 3 + 2 * (random() % 5);
    std::vector<Claim> claims;
    std::vector<Evidence> evidence;
    const auto node = [](unsigned i) { return "claim" + std::to_string(i); };
    const auto source = [](unsigned i) { return "source" + std::to_string(i); };
    for (unsigned i = 0; i < size; ++i) {
        auto bytes = std::to_string(random());
        evidence.push_back({source(i), "https://proof.test/" + node(i), "2026-01-02T03:04:05Z",
                            bytes, Evidence::digest(bytes), 0, bytes.size(), bytes});
        claims.push_back({node(i), "Recorded value " + bytes, {source(i)}, {}, {node((i+1) % size)}});
        claims.push_back({"child" + std::to_string(i), "Derived", {}, {node(i)}, {}});
    }
    reorder(claims, random);
    ClaimDag dag(std::move(evidence), std::move(claims));
    std::vector<unsigned> order(size);
    std::iota(order.begin(), order.end(), 0);
    reorder(order, random);
    std::vector<std::string> withdrawn;
    std::set<std::string> dead;
    for (unsigned step = 0; step <= size; ++step) {
        auto result = dag.evaluate(withdrawn);
        require(std::set<std::string>(result.invalidated.begin(), result.invalidated.end()) == dead &&
                result.invalidated.size() == dead.size(), "Invalidation crossed a conflict edge");
        bool any = false, found = false;
        for (unsigned i = 0; i < size; ++i) {
            const auto a = node(i), b = node((i+1) % size);
            if (dead.contains(a) || dead.contains(b)) continue;
            any = true;
            if (result.mus.size() == 2 && ((result.mus[0] == a && result.mus[1] == b) ||
                (result.mus[0] == b && result.mus[1] == a))) found = true;
        }
        require(any ? found : result.mus.empty(), "Invalid surviving contradiction");
        ++counts.closures;
        if (step == size) break;
        const auto i = order[step];
        withdrawn.push_back(source(i));
        dead.insert(source(i));
        dead.insert(node(i));
        dead.insert("child" + std::to_string(i));
    }
}
} // namespace

int main(int argc, char** argv) {
    Seed active = 0;
    std::string phase = "arguments";
    try {
        const auto range = options(argc, argv);
        Counts counts;
        Seed passed = 0;
        for (; passed < range.size; ++passed) {
            active = range.first + passed;
            Random random(active);
            for (const auto& lang : languages) merge_scenarios(lang, random, phase, counts);
            phase = "parity-cycle";
            parity_cycle(random, counts);
            phase = "claim-cycle";
            claim_cycle(random, counts);
        }
        require(counts.cores == passed, "Expected one inconsistent parity per cycle pair");
        std::cout << R"({"suite":"dst_merge_mus","seed":)" << range.first
                  << R"(,"seeds":)" << range.size << R"(,"passed":)" << passed
                  << R"(,"successful_merges":)" << counts.merged
                  << R"(,"conflicts":)" << counts.conflicts
                  << R"(,"permutations":)" << counts.permutations
                  << R"(,"formulas":)" << counts.cnf
                  << R"(,"minimal_cores":)" << counts.cores
                  << R"(,"clause_deletions":)" << counts.deletions
                  << R"(,"invalidation_checks":)" << counts.closures << "}\n";
        return 0;
    } catch (const std::exception& error) {
        std::cerr << "dst_merge_mus seed=" << active << " phase=" << phase
                  << " error=" << error.what() << '\n';
        return 1;
    }
}
