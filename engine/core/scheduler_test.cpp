// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "scheduler.hpp"

#include <algorithm>
#include <array>
#include <limits>
#include <random>
#include <stdexcept>
#include <vector>

namespace {
using swarmos::Scheduler;
using swarmos::VirtualClock;
using State = Scheduler::State;
using Tick = Scheduler::Tick;
using Slice = Scheduler::Slice;
constexpr Tick end_of_time = std::numeric_limits<Tick>::max();
constexpr auto full = std::numeric_limits<std::uint32_t>::max();

template<class Error = std::invalid_argument, class Function>
void throws(Function f) {
    try {
        f();
        assert(false);
    } catch (const Error&) {
    }
}

void virtual_time() {
    VirtualClock clock;
    assert(clock.now() == 0);
    clock.advance(3);
    clock.advance_to(3);
    throws([&] { clock.advance_to(2); });
    throws<std::overflow_error>([&] { clock.advance(end_of_time); });
    assert(clock.now() == 3);
    clock.advance(end_of_time - 3);
    clock.advance(0);
    throws<std::overflow_error>([&] { clock.advance(1); });
    assert(clock.now() == end_of_time);

    Scheduler s(3, 11);
    s.add_account(0, {1, 0});
    s.submit({0, 0, end_of_time - 1, end_of_time, 1, 0});
    assert((s.step_until(end_of_time) == Slice{0, end_of_time - 1, {}, 0}));
    assert((s.step_until(end_of_time) == Slice{end_of_time - 1, end_of_time, 0, 0}));
    assert(!s.step_until(end_of_time));
    assert(s.job(0).state == State::completed);
    assert(s.stats().idle_ticks == end_of_time - 1);
    assert(s.stats().busy_ticks == 1);
}

void invalid_operations() {
    throws([] { Scheduler bad(0); });
    throws([] { Scheduler bad(10, 0); });
    throws([] { Scheduler bad(1, 1, 0); });
    Scheduler s(10, 3, 4, 5);
    throws([&] { s.add_account(5, {0, 0}); });
    throws([&] { s.add_account(5, {1, 4, 0}); });
    throws<std::out_of_range>([&] { s.submit({1, 5, 5, 10, 1, 0}); });
    throws<std::out_of_range>([&] { (void)s.account(5); });
    s.add_account(5, {1, 1});
    throws([&] { s.add_account(5, {1, 3}); });
    throws([&] { s.submit({1, 5, 5, 8, 0, 1}); });
    throws([&] { s.submit({1, 5, 4, 8, 1, 1}); });
    throws([&] { s.submit({1, 5, 5, 5, 1, 1}); });
    throws([&] { s.submit({1, 5, 5, 8, 1, 2}); });
    throws([&] { (void)s.step_until(4); });
    assert(!s.pending());
    assert(!s.cancel(1));
    assert(!s.forget(1));
    s.submit({1, 5, 5, 8, 1, 1});
    throws([&] { s.submit({1, 5, 6, 10, 2, 0}); });
    assert(!s.forget(1));
    assert(s.pending() == 1);
    assert(s.cancel(1));
    throws([&] { s.submit({1, 5, 6, 10, 1, 0}); });
    assert(s.forget(1));
    throws<std::out_of_range>([&] { (void)s.job(1); });
    s.submit({1, 5, 6, 10, 1, 0});
    assert(s.cancel(1) && !s.cancel(1));
    assert(s.job(1).finished == 5);
    assert(s.stats().cancelled == 2);
    assert(!s.pending() && !s.account(5).ready);
    assert((s.step_until(20) == Slice{5, 20, {}, 0}));
}

void edf_interrupts() {
    Scheduler s(100, 20);
    s.add_account(1, {100, 100});
    s.submit({3, 1, 0, 12, 8, 1});
    s.submit({2, 1, 3, 8, 3, 2});
    s.submit({1, 1, 4, 6, 2, 3});
    assert(s.job(2).state == State::waiting);
    assert((s.step_until(20) == Slice{0, 3, 3, 3}));
    assert(s.job(2).state == State::ready);
    assert((s.step_until(20) == Slice{3, 4, 2, 2}));
    assert((s.step_until(20) == Slice{4, 6, 1, 6}));
    assert((s.step_until(20) == Slice{6, 8, 2, 4}));
    assert((s.step_until(20) == Slice{8, 12, 3, 4}));
    assert((s.step_until(20) == Slice{12, 20, {}, 0}));
    assert(s.stats().completed == 2);
    assert(s.stats().missed == 1);
    assert(s.stats().preemptions == 2);
    assert(s.stats().tokens == 19);
    assert(s.stats().busy_ticks == 12);
    assert(s.stats().idle_ticks == 8);
    assert(s.job(3).remaining == 1);
    assert(s.job(3).state == State::missed);
    assert(s.job(3).finished == 12);
    assert(!s.pending());
}

void blocked_heads_and_refills() {
    Scheduler s(10, 20);
    s.add_account(1, {4, 5});
    s.add_account(2, {1, 0});
    s.submit({1, 1, 0, 8, 3, 2});
    s.submit({2, 1, 0, 11, 2, 1});
    s.submit({3, 1, 0, 15, 2, 0});
    s.submit({4, 2, 0, 19, 2, 0});
    assert((s.step_until(20) == Slice{0, 2, 1, 4}));
    assert((s.step_until(20) == Slice{2, 3, 2, 1}));
    assert((s.step_until(20) == Slice{3, 4, 3, 0}));
    assert((s.step_until(20) == Slice{4, 5, 4, 0}));
    assert((s.step_until(20) == Slice{5, 8, {}, 0}));
    assert(s.job(1).state == State::missed);
    assert(s.account(1).used_tokens == 5);
    assert(s.account(1).used_cpu == 4);
    assert((s.step_until(20) == Slice{8, 10, {}, 0}));
    assert(s.account(1).period_start == 10);
    assert(s.account(1).used_tokens == 0 && s.account(2).used_cpu == 0);
    assert((s.step_until(20) == Slice{10, 11, 2, 1}));
    assert((s.step_until(20) == Slice{11, 12, 3, 0}));
    assert((s.step_until(20) == Slice{12, 13, 4, 0}));
    assert(!s.pending() && s.stats().completed == 3);
}

void weighted_service() {
    // A one-tick quota period catches unfair tie-breaking at every reset.
    Scheduler s(1);
    s.add_account(0, {1, 1, 1});
    s.add_account(1, {1, 1, 3});
    for (unsigned i = 0; i < 2; ++i) {
        s.submit({i, i, 0, 1000, 1000, 1});
    }
    while (s.step_until(400)) {}
    assert(s.job(0).remaining == 900 && s.job(1).remaining == 700);

    // Heavy token consumers spend fair service more quickly.
    Scheduler t(1000);
    t.add_account(0, {1000, 1000, 1});
    t.add_account(1, {1000, 1000, 1});
    t.submit({0, 0, 0, 1000, 1000, 4});
    t.submit({1, 1, 0, 1000, 1000, 1});
    while (t.step_until(500)) {}
    assert(t.account(0).used_tokens == 400 && t.account(1).used_tokens == 400);
    assert(t.account(0).used_cpu == 100 && t.account(1).used_cpu == 400);

    // A newly active account starts near the current competition.
    Scheduler late(1000, 500);
    late.add_account(1, {1000, 0});
    late.add_account(2, {1000, 0});
    late.submit({1, 1, 0, 200, 200, 0});
    late.submit({2, 2, 200, 1000, 800, 0});
    late.submit({3, 1, 200, 1000, 800, 0});
    assert(late.step_until(1000)->job == 1);
    assert(late.step_until(1000)->job == 2);
    assert(late.step_until(1000)->job == 3);
}

void wide_service_and_remainders() {
    constexpr Tick width = full;
    Scheduler s(width, width, full);
    s.add_account(0, {full, full, 1});
    s.add_account(1, {full, full, 1});
    s.submit({0, 0, 0, end_of_time, end_of_time, 1});
    s.submit({1, 1, 0, end_of_time, end_of_time, 1});
    for (unsigned i = 0; i < 10; ++i) {
        const auto slice = s.step_until(end_of_time);
        assert(slice->job == i % 2);
        assert(slice->tokens == full);
        assert(slice->end - slice->begin == width);
    }
    assert(s.stats().tokens == width * 10 && !s.stats().saturated);

    Scheduler near_equal(1000);
    near_equal.add_account(1, {1000, 0, full - 1});
    near_equal.add_account(2, {1000, 0, full});
    near_equal.submit({1, 1, 0, 1000, 1000, 0});
    near_equal.submit({2, 2, 0, 1000, 1000, 0});
    assert(near_equal.step_until(10)->job == 1);
    assert(near_equal.step_until(10)->job == 2);
    assert(near_equal.step_until(10)->job == 2);
}

void interrupt_and_fork() {
    Scheduler s(100, 10);
    s.add_account(1, {100, 100});
    s.add_account(2, {100, 100});
    s.submit({5, 1, 0, 80, 30, 1});
    assert((s.step_until(4) == Slice{0, 4, 5, 4}));
    Scheduler fork = s;
    s.submit({1, 2, 4, 5, 1, 1});
    assert(s.step_until(20)->job == 1);
    assert(s.stats().preemptions == 1);
    assert(fork.cancel(5));
    assert(fork.stats().cancelled == 1);
    assert(s.job(5).state == State::ready);
    assert(fork.account(1).used_tokens == 4);
    assert((fork.step_until(10) == Slice{4, 10, {}, 0}));
    assert(fork.forget(5));
    fork.submit({5, 1, 10, 11, 1, 0});
    assert(fork.step_until(11)->job == 5);
    assert(fork.job(5).state == State::completed);
}

// Compare event jumps to an independently accounted one-tick scan. Different
// horizon granularity and reverse insert order must produce the same timeline.
void model_check(std::uint32_t seed) {
    constexpr Tick horizon = 120;
    constexpr unsigned owners = 5;
    constexpr unsigned count = 32;
    std::mt19937 rng(seed);
    auto draw = [&](unsigned max) { return static_cast<unsigned>(rng() % max); };
    const Tick period = draw(12) + 1;
    Scheduler fast(period, draw(18) + 1, 2);
    std::array<Scheduler::Budget, owners> caps{};
    for (unsigned id = 0; id < owners; ++id) {
        caps[id] = {1 + draw(10), draw(19), 1 + draw(5)};
        fast.add_account(id, caps[id]);
    }
    Scheduler slow = fast;
    std::array<Scheduler::Job, count> jobs{};
    std::array<Tick, count> left{};
    for (unsigned i = 0; i < count; ++i) {
        const unsigned account = draw(owners);
        const Tick release = draw(100);
        const Tick deadline = release + 1 + draw(20);
        left[i] = 1 + draw(12);
        jobs[i] = {i, account, release, deadline, left[i], draw(caps[account].tokens + 1)};
        fast.submit(jobs[i]);
    }
    for (auto it = jobs.rbegin(); it != jobs.rend(); ++it) {
        slow.submit(*it);
    }
    std::array<std::uint32_t, owners> cpu{}, tokens{};
    Tick busy = 0;
    Tick charged = 0;
    while (const auto slice = fast.step_until(horizon)) {
        assert(slice->begin < slice->end && slice->end <= horizon);
        assert(slice->begin == slow.now());
        std::uint32_t cost = 0;
        for (Tick tick = slice->begin; tick < slice->end; ++tick) {
            if (tick % period == 0) {
                cpu.fill(0);
                tokens.fill(0);
            }
            const auto next = slow.step_until(tick + 1);
            assert(next && next->job == slice->job);
            Tick earliest = end_of_time;
            for (const auto& job : jobs) {
                const auto a = job.account;
                if (left[job.id] && job.release <= tick && tick < job.deadline &&
                    cpu[a] < caps[a].cpu && tokens[a] + job.tokens_per_tick <= caps[a].tokens) {
                    earliest = std::min(earliest, job.deadline);
                }
            }
            assert(slice->job.has_value() == (earliest != end_of_time));
            if (!slice->job) {
                continue;
            }
            const auto& job = jobs.at(*slice->job);
            const auto a = job.account;
            assert(job.release <= tick && job.deadline == earliest && left[job.id]);
            --left[job.id];
            ++busy;
            ++cpu[a];
            tokens[a] += job.tokens_per_tick;
            assert(cpu[a] <= caps[a].cpu && tokens[a] <= caps[a].tokens);
            cost += job.tokens_per_tick;
            charged += job.tokens_per_tick;
        }
        assert(slice->tokens == cost);
    }
    assert(!fast.pending() && fast.now() == horizon && slow.now() == horizon);
    assert(fast.stats().busy_ticks == busy && fast.stats().idle_ticks == horizon - busy);
    assert(fast.stats().tokens == charged);
    assert(fast.stats().completed + fast.stats().missed == count);
    for (const auto& job : jobs) {
        const auto info = fast.job(job.id);
        assert(info.remaining == left[job.id]);
        assert(info.state == (info.remaining ? State::missed : State::completed));
        assert(info.finished && *info.finished <= job.deadline);
        assert(info.finished == slow.job(job.id).finished);
        if (info.remaining) {
            assert(*info.finished == job.deadline);
        }
    }
}
}  // namespace

int main() {
    virtual_time();
    invalid_operations();
    edf_interrupts();
    blocked_heads_and_refills();
    weighted_service();
    wide_service_and_remainders();
    interrupt_and_fork();
    for (std::uint32_t seed = 0; seed < 256; ++seed) {
        model_check(seed);
    }
}
