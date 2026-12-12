// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "scheduler.hpp"

#include <algorithm>
#include <limits>
#include <stdexcept>
#include <tuple>

namespace swarmos {

void VirtualClock::advance(Tick ticks) {
    if (ticks > std::numeric_limits<Tick>::max() - now_) {
        throw std::overflow_error("virtual clock exhausted");
    }
    now_ += ticks;
}

void VirtualClock::advance_to(Tick target) {
    if (target < now_) {
        throw std::invalid_argument("virtual time cannot run backwards");
    }
    now_ = target;
}

Scheduler::Scheduler(Tick period, Tick quantum, std::uint32_t token_units_per_tick, Tick start)
    : clock_(start), period_(period), quantum_(quantum), unit_cost_(token_units_per_tick) {
    if (!period || !quantum || !unit_cost_) {
        throw std::invalid_argument("period, quantum and CPU unit cost must be positive");
    }
}

void Scheduler::Service::debit(std::uint64_t charge, std::uint32_t weight) noexcept {
    // Per-slice CPU ticks and unit charge are both at most UINT32_MAX.
    // Their product plus a remainder less than weight fits in 64 bits.
    const auto numerator = charge + remainder;
    const auto previous = low;
    low += numerator / weight;
    remainder = static_cast<std::uint32_t>(numerator % weight);
    high += (low < previous);
}

void Scheduler::count(std::uint64_t& counter, std::uint64_t delta) noexcept {
    constexpr auto maximum = std::numeric_limits<std::uint64_t>::max();
    if (maximum - counter < delta) {
        counter = maximum;
        stats_.saturated = true;
    } else {
        counter += delta;
    }
}

Scheduler::Tick Scheduler::epoch() const noexcept {
    return now() - now() % period_;
}

void Scheduler::replenish(Account& owner) const noexcept {
    if (owner.epoch != epoch()) {
        owner.epoch = epoch();
        owner.cpu = 0;
        owner.tokens = 0;
    }
}

void Scheduler::activate(Account& owner) const noexcept {
    // An idle account cannot bank unbounded service credit. Clamp its
    // integral service to the minimum across all active queues.
    auto& service = owner.service;
    if (std::tie(service.high, service.low) < std::tie(frontier_.high, frontier_.low)) {
        service = frontier_;
    }
}

void Scheduler::add_account(AccountId id, Budget budget) {
    if (!budget.cpu || !budget.weight) {
        throw std::invalid_argument("account needs CPU capacity and a positive weight");
    }
    if (!accounts_.try_emplace(id, Account{budget, epoch()}).second) {
        throw std::invalid_argument("duplicate scheduler account");
    }
}

void Scheduler::submit(Job job) {
    auto& owner = accounts_.at(job.account);
    if (!job.cpu_ticks || job.release < now() || job.release >= job.deadline) {
        throw std::invalid_argument("invalid release, deadline or CPU demand");
    }
    if (job.tokens_per_tick > owner.budget.tokens) {
        throw std::invalid_argument("a tick exceeds the account token capacity");
    }
    const bool ready = job.release == now();
    const auto state = ready ? State::ready : State::waiting;
    const auto [pos, inserted] = jobs_.emplace(
        job.id, JobInfo{job, state, job.cpu_ticks, std::nullopt});
    if (!inserted) {
        throw std::invalid_argument("job ID must be unique until retired");
    }
    try {
        deadlines_.emplace(job.deadline, job.id);
        if (ready) {
            owner.ready.emplace(job.deadline, job.id);
            if (owner.ready.size() == 1) {
                activate(owner);
            }
        } else {
            future_.emplace(job.release, job.id);
        }
    } catch (...) {
        deadlines_.erase({job.deadline, job.id});
        jobs_.erase(pos);
        throw;
    }
}

bool Scheduler::cancel(JobId id) {
    const auto pos = jobs_.find(id);
    if (pos == jobs_.end() || pos->second.finished) {
        return false;
    }
    auto& info = pos->second;
    if (info.state == State::waiting) {
        future_.erase({info.spec.release, id});
    } else {
        auto& owner = accounts_.at(info.spec.account);
        owner.ready.erase({info.spec.deadline, id});
        refresh_frontier(&owner.service);
    }
    deadlines_.erase({info.spec.deadline, id});
    info.state = State::cancelled;
    info.finished = now();
    if (running_ == id) {
        running_.reset();
    }
    count(stats_.cancelled, 1);
    return true;
}

bool Scheduler::forget(JobId id) {
    const auto pos = jobs_.find(id);
    if (pos == jobs_.end() || !pos->second.finished) {
        return false;
    }
    jobs_.erase(pos);
    return true;
}

Scheduler::JobInfo Scheduler::job(JobId id) const {
    return jobs_.at(id);
}

Scheduler::AccountInfo Scheduler::account(AccountId id) const {
    const auto& owner = accounts_.at(id);
    const bool current = owner.epoch == epoch();
    return {owner.budget, epoch(), current ? owner.cpu : 0,
            current ? owner.tokens : 0, owner.ready.size()};
}

void Scheduler::settle(const Service* last) {
    // Every deadline is strictly after its release. No queued job can miss
    // its deadline before entering its account's ready set.
    while (!deadlines_.empty() && deadlines_.begin()->first <= now()) {
        const auto [deadline, id] = *deadlines_.begin();
        auto& info = jobs_.at(id);
        auto& owner = accounts_.at(info.spec.account);
        owner.ready.erase({deadline, id});
        if (!last) {
            last = &owner.service;
        }
        deadlines_.erase(deadlines_.begin());
        info.state = State::missed;
        info.finished = deadline;
        if (running_ == id) {
            running_.reset();
        }
        count(stats_.missed, 1);
    }

    refresh_frontier(last);
    while (!future_.empty() && future_.begin()->first <= now()) {
        auto node = future_.extract(future_.begin());
        auto& info = jobs_.at(node.value().second);
        auto& owner = accounts_.at(info.spec.account);
        if (owner.ready.empty()) {
            activate(owner);
        }
        info.state = State::ready;
        node.value().first = info.spec.deadline;
        owner.ready.insert(std::move(node));
    }
}

void Scheduler::refresh_frontier(const Service* last) noexcept {
    const Service* minimum = nullptr;
    for (const auto& [id, owner] : accounts_) {
        if (owner.ready.empty()) {
            continue;
        }
        const auto& s = owner.service;
        if (!minimum || std::tie(s.high, s.low) < std::tie(minimum->high, minimum->low)) {
            minimum = &s;
        }
    }
    if (!minimum) {
        minimum = last;
    }
    if (minimum) {
        frontier_ = {minimum->high, minimum->low, 0};
    }
}

bool Scheduler::eligible(const Job& spec, const Account& owner) const noexcept {
    return owner.cpu < owner.budget.cpu &&
           spec.tokens_per_tick <= owner.budget.tokens - owner.tokens;
}

bool Scheduler::earlier(const Candidate& a, const Candidate& b) noexcept {
    if (a.deadline != b.deadline) {
        return a.deadline < b.deadline;
    }
    const auto& left = a.owner->service;
    const auto& right = b.owner->service;
    const auto x = std::uint64_t{left.remainder} * b.owner->budget.weight;
    const auto y = std::uint64_t{right.remainder} * a.owner->budget.weight;
    return std::tie(left.high, left.low, x, a.id) < std::tie(right.high, right.low, y, b.id);
}

std::optional<Scheduler::JobId> Scheduler::select() {
    std::optional<Candidate> best;
    for (auto& [id, owner] : accounts_) {
        if (owner.ready.empty()) {
            continue;
        }
        replenish(owner);
        if (owner.cpu == owner.budget.cpu) {
            continue;
        }
        // A blocked head must not strand an affordable job behind it.
        for (const auto& [deadline, job_id] : owner.ready) {
            if (best && deadline > best->deadline) {
                break;
            }
            if (!eligible(jobs_.at(job_id).spec, owner)) {
                continue;
            }
            const Candidate candidate{job_id, &owner, deadline};
            if (!best || earlier(candidate, *best)) {
                best = candidate;
            }
            break;
        }
    }
    if (!best) {
        return std::nullopt;
    }
    if (running_ && quantum_left_ && jobs_.at(*running_).spec.deadline == best->deadline) {
        return running_;
    }
    return best->id;
}

std::optional<Scheduler::Slice> Scheduler::step_until(Tick limit) {
    const auto start = now();
    if (limit < start) {
        throw std::invalid_argument("dispatch horizon is in the past");
    }
    if (limit == start) {
        return std::nullopt;
    }
    Tick duration = limit - start;
    if (!future_.empty()) {
        duration = std::min(duration, future_.begin()->first - start);
    }
    if (!deadlines_.empty()) {
        duration = std::min(duration, deadlines_.begin()->first - start);
    }
    const Tick until_reset = period_ - start % period_;
    const auto selected = select();
    if (!selected) {
        // If there is no released work, skip any number of empty epochs.
        if (deadlines_.size() != future_.size()) {
            duration = std::min(duration, until_reset);
        }
        stats_.idle_ticks += duration;
        clock_.advance(duration);
        settle();
        return Slice{start, now(), std::nullopt, 0};
    }
    const auto id = *selected;
    if (running_ && *running_ != id) {
        count(stats_.preemptions, 1);
    }
    if (running_ != selected || !quantum_left_) {
        quantum_left_ = quantum_;
    }
    running_ = selected;
    auto& info = jobs_.at(id);
    const auto& spec = info.spec;
    auto& owner = accounts_.at(spec.account);
    duration = std::min({duration, until_reset, quantum_left_, info.remaining,
                         Tick{owner.budget.cpu - owner.cpu}});
    if (spec.tokens_per_tick) {
        const auto affordable = (owner.budget.tokens - owner.tokens) / spec.tokens_per_tick;
        duration = std::min(duration, Tick{affordable});
    }
    const auto tokens = static_cast<std::uint32_t>(duration * spec.tokens_per_tick);
    owner.cpu += static_cast<std::uint32_t>(duration);
    owner.tokens += tokens;
    owner.service.debit(duration * std::max(unit_cost_, spec.tokens_per_tick),
                        owner.budget.weight);
    stats_.busy_ticks += duration;
    count(stats_.tokens, tokens);
    info.remaining -= duration;
    quantum_left_ -= duration;
    clock_.advance(duration);
    if (!info.remaining) {
        info.state = State::completed;
        info.finished = now();
        owner.ready.erase({spec.deadline, id});
        deadlines_.erase({spec.deadline, id});
        count(stats_.completed, 1);
        running_.reset();
    } else if (!eligible(spec, owner)) {
        running_.reset();
    } else if (duration == until_reset) {
        quantum_left_ = 0;
    }
    settle(&owner.service);
    return Slice{start, now(), id, tokens};
}

}  // namespace swarmos
