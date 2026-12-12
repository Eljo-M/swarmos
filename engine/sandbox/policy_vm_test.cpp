// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "sandbox/policy_vm.hpp"

#include <algorithm>
#include <array>
#include <limits>
#include <random>
#include <stdexcept>
#include <thread>
#include <utility>
#include <vector>

namespace {
using namespace swarmos;
using Op = PolicyOp;
using Kind = PolicyKind;
using Reason = PolicyReason;
using Field = PolicyField;
using Code = std::vector<PolicyInstruction>;
using Word = std::uint64_t;
constexpr Word all = std::numeric_limits<Word>::max();
constexpr Word high = Word{1} << 63;
constexpr PolicyGrant root{10, all, all, all};
constexpr PolicyRequest request{Kind::tool, 7, 10, 500, 30};
constexpr PolicyInstruction stop{Op::deny};
constexpr PolicyInstruction allow{Op::permit_tool, 0, 0, 7, 5};
constexpr PolicyInstruction load(std::uint8_t dst, Field field) {
    return {Op::load, dst, 0, 0, static_cast<Word>(field)};
}

template<class F>
void invalid(F&& action) {
    try {
        action();
        assert(false);
    } catch (const std::invalid_argument&) {
    }
}

void authorization() {
    const auto vm = PolicyVm::compile({
        {Kind::tool, 7, 5, 30},
        {Kind::syscall, 7, 16, 0},
        {Kind::syscall, 0, high, all}
    });
    assert(!PolicyVm{}.evaluate(request, root).allowed);
    assert(!PolicyVm::compile({}).evaluate(request, root).allowed);
    assert(!vm.evaluate({}, {}).allowed);
    assert(vm.evaluate(request, root).allowed);
    assert(vm.maximum_steps() == 11);
    const auto grant = root.attenuate({11, 5, high, 600});
    assert(vm.evaluate(request, grant).reason == Reason::subject_mismatch);
    auto q = request;
    q.subject = 11;
    assert(vm.evaluate(q, grant).allowed);
    q.cost = 31;
    assert(!vm.evaluate(q, grant).allowed);
    q.cost = 0;
    q.kind = Kind::syscall;
    assert(vm.evaluate(q, grant).reason == Reason::missing_rights);
    q.operation = 0;
    q.cost = all;
    assert(vm.evaluate(q, grant).allowed);
    q.now = 600;
    assert(vm.evaluate(q, grant).reason == Reason::expired);
    q.now = 599;
    const auto result = vm.evaluate(q, grant);
    // The first rule has a different kind, skipping its ID comparison.
    // maximum_steps is a static upper bound across both branch outcomes.
    assert(result.allowed && result.steps == 10 && result.steps <= vm.maximum_steps());
    for (std::uint32_t budget = 0; budget < result.steps; ++budget) {
        const auto failed = vm.evaluate(q, grant, budget);
        assert(!failed.allowed && failed.steps == budget && failed.reason == Reason::exhausted);
    }
    q.operation = 1;
    assert(!vm.evaluate(q, grant).allowed);
    q.kind = static_cast<Kind>(3);
    assert(vm.evaluate(q, grant).reason == Reason::invalid_request);
    const auto leaf = grant.attenuate({12, 3, high | 2, 900});
    assert(leaf.subject == 12 && leaf.tools == 1 && leaf.syscalls == high && leaf.expires_at == 600);
    assert(!leaf.attenuate({0, all, all, all}).subject);
    assert(!PolicyGrant{}.attenuate(root).subject);

    // Even an unconditional permit and fabricated register values cannot
    // cross a subject, operation, authority type, rights or expiry boundary.
    const PolicyVm forged(Code{{Op::constant, 0, 0, 0, all}, allow});
    q = request;
    assert(forged.evaluate(q, root).allowed);
    q.kind = Kind::syscall;
    assert(forged.evaluate(q, root).reason == Reason::operation_mismatch);
    q.kind = Kind::tool;
    ++q.operation;
    assert(forged.evaluate(q, root).reason == Reason::operation_mismatch);
    for (unsigned mask = 0; mask < 256; ++mask) {
        const PolicyGrant g{10, mask, all, 501};
        assert(forged.evaluate(request, g).allowed == ((mask & 5) == 5));
    }
}

void instructions() {
    // A request may use only the low byte of arg0. Its arg1 size must
    // fit the host-supplied budget in arg2. The lower nibble selects
    // permitted flags, with an additional exclusion for a reserved pair.
    const PolicyVm vm(Code{
        load(0, Field::arg0),
        {Op::branch_above, 0, 0, 12, 255},
        load(1, Field::arg1),
        load(2, Field::arg2),
        {Op::branch_register_above, 1, 2, 12},
        {Op::copy, 3, 0},
        {Op::and_mask, 3, 0, 0, 15},
        {Op::branch_any, 3, 0, 12, 8},
        {Op::branch_all, 3, 0, 12, 6},
        {Op::branch_below, 3, 0, 12, 1},
        {Op::branch_equal, 3, 0, 12, 4},
        allow,
        stop
    });
    for (unsigned flags = 0; flags < 512; ++flags) {
        for (Word size : {Word{0}, Word{29}, Word{30}, Word{31}, high, all}) {
            auto q = request;
            q.args = {flags, size, 30};
            const auto f = flags & 15;
            const bool legal = flags <= 255 && size <= 30 && (f == 1 || f == 2 || f == 3 || f == 5);
            assert(vm.evaluate(q, root).allowed == legal);
        }
    }
    const PolicyVm bitwise(Code{
        load(0, Field::arg3),
        load(1, Field::arg4),
        load(2, Field::arg5),
        {Op::bit_or, 0, 1},
        {Op::bit_and, 0, 2},
        {Op::bit_xor, 0, 1},
        {Op::branch_equal, 0, 0, 8, high},
        stop,
        allow
    });
    auto q = request;
    q.args = {0, 0, 0, high, 3, high | 3};
    assert(bitwise.evaluate(q, root).allowed);
    q.args[5] = 3;
    assert(!bitwise.evaluate(q, root).allowed);
    const PolicyVm diamond(Code{
        load(0, Field::subject),
        {Op::branch_equal, 0, 0, 4, 10},
        load(1, Field::tool_rights),
        {Op::jump, 0, 0, 5},
        load(1, Field::syscall_rights),
        {Op::branch_not_equal, 1, 0, 9, all},
        load(2, Field::now),
        load(3, Field::expires_at),
        {Op::branch_register_above, 3, 2, 10},
        stop,
        allow
    });
    assert(diamond.evaluate(request, root).allowed);
    assert(!diamond.evaluate(request, {10, all, 0, all}).allowed);
    q.subject = 11;
    assert(diamond.evaluate(q, {11, all, 0, all}).allowed);
}

void invalid_programs() {
    const auto set = load(0, Field::arg0);
    const std::vector<Code> cases{
        {}, {set}, {stop, allow}, {{Op::deny, 0, 0, 1}}, {{Op::permit_tool}},
        {{Op::constant, 16}, stop}, {{Op::constant, 1, 16}, stop},
        {{Op::constant, 1, 1}, stop}, {{Op::load, 0, 0, 0, 256}, stop},
        {{Op::jump, 0, 0, 0}, stop}, {{Op::jump, 0, 0, 2}, stop},
        {set, {Op::branch_equal, 0, 0, 1}, stop},
        {set, {Op::branch_equal, 0, 0, 0}, stop},
        {set, {Op::branch_any, 0, 0, 2, 0}, allow},
        {set, {Op::branch_above, 0, 0, UINT32_MAX}, stop},
        {set, {Op::branch_register_above, 0, 1, 2}, stop},
        {{Op::copy, 0, 1}, stop}, {{Op::bit_and, 1, 1}, stop},
        {{static_cast<Op>(255)}, stop},
        {set, {Op::branch_equal, 0, 0, 3}, load(1, Field::now),
         {Op::branch_above, 1, 0, 5}, stop, allow},
    };
    for (const auto& bad : cases) invalid([&] { (void)PolicyVm(bad); });
    Code longest(PolicyVm::max_instructions, set);
    longest.back() = allow;
    assert(PolicyVm(longest).evaluate(request, root).steps == PolicyVm::max_instructions);
    longest.insert(longest.begin(), set);
    invalid([&] { (void)PolicyVm(longest); });
    invalid([] { (void)PolicyVm::compile({{Kind::tool, 1, 0, 1}}); });
    invalid([] { (void)PolicyVm::compile({{Kind::tool, 1, 1, 1}, {Kind::tool, 1, 2, 1}}); });
    std::vector<PolicyRule> many;
    for (std::uint32_t i = 0; i < PolicyVm::max_rules; ++i)
        many.push_back({Kind::tool, i, 1, all});
    auto q = request;
    q.operation = many.back().operation;
    assert(PolicyVm::compile(many).evaluate(q, root).allowed);
    many.push_back({Kind::syscall, 0, 5, 0});
    invalid([&] { (void)PolicyVm::compile(many); });
}

void mutation_test() {
    auto program = PolicyVm::compile({{Kind::tool, 7, 5, 40}, {Kind::syscall, 1, high, all}});
    const auto data = program.encode();
    assert(PolicyVm::decode(data).encode() == data);
    const auto bytes = std::span(data);
    for (std::size_t i = 0; i < data.size(); ++i)
        invalid([&] { (void)PolicyVm::decode(bytes.first(i)); });
    auto extra = data;
    extra.push_back(0);
    invalid([&] { (void)PolicyVm::decode(extra); });
    std::size_t rejected = 0;
    for (std::size_t i = 0; i < data.size(); ++i) {
        for (unsigned bit = 0; bit < 8; ++bit) {
            auto changed = data;
            changed[i] ^= 1u << bit;
            try {
                const auto valid = PolicyVm::decode(changed);
                assert(valid.encode() == changed);
                const auto d = valid.evaluate(request, root);
                assert(d.steps && d.steps <= valid.maximum_steps());
                assert(!valid.evaluate(request, {10, 0, 0, all}).allowed);
                assert(!valid.evaluate(request, root, 0).allowed);
            } catch (const std::invalid_argument&) {
                ++rejected;
            }
        }
    }
    assert(rejected > data.size() && rejected < data.size() * 8);
}

void differential() {
    std::vector<PolicyRule> rules;
    for (unsigned i = 0; i < 40; ++i) {
        rules.push_back({Kind::tool, i, Word{1} << i, 150});
        rules.push_back({Kind::syscall, i, Word{3} << i, 250});
    }
    const auto vm = PolicyVm::decode(PolicyVm::compile(rules).encode());
    std::vector<std::jthread> threads;
    for (unsigned seed = 0; seed < 4; ++seed) {
        threads.emplace_back([seed, &rules, &vm] {
            std::mt19937_64 rng(0x93403 + seed);
            unsigned admitted = 0;
            for (int i = 0; i < 10000; ++i) {
                const PolicyGrant grant{10, rng(), rng(), 500};
                const PolicyRequest q{rng() & 1 ? Kind::tool : Kind::syscall,
                                      static_cast<std::uint32_t>(rng() % 48),
                                      10 + rng() % 2, rng() % 600, rng() % 300};
                const auto rights = q.kind == Kind::tool ? grant.tools : grant.syscalls;
                const auto expected = q.subject == grant.subject && q.now < grant.expires_at &&
                    std::any_of(rules.begin(), rules.end(), [&](const PolicyRule& rule) {
                        return rule.kind == q.kind && rule.operation == q.operation &&
                               q.cost <= rule.maximum_cost && (rights & rule.rights) == rule.rights;
                    });
                const auto result = vm.evaluate(q, grant);
                assert(result.allowed == expected && result.steps <= vm.maximum_steps());
                admitted += result.allowed;
            }
            assert(admitted && admitted < 10000);
        });
    }
}
} // namespace

int main() {
    authorization();
    instructions();
    invalid_programs();
    mutation_test();
    differential();
}
