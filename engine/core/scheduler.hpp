// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstddef>
#include <cstdint>
#include <map>
#include <optional>
#include <set>
#include <utility>

namespace swarmos {

class VirtualClock {
public:
    using Tick = std::uint64_t;
    explicit VirtualClock(Tick start = 0) noexcept : now_(start) {}
    [[nodiscard]] Tick now() const noexcept { return now_; }
    void advance(Tick ticks);
    void advance_to(Tick target);

private:
    Tick now_;
};

// Single logical CPU. Serialize submit, cancellation and dispatch on the
// owning event loop. The entire object is value-copyable for simulation forks.
class Scheduler {
public:
    using Tick = VirtualClock::Tick;
    using AccountId = std::uint64_t;
    using JobId = std::uint64_t;

    struct Budget {
        std::uint32_t cpu;
        std::uint32_t tokens;
        std::uint32_t weight = 1;
    };

    struct Job {
        JobId id;
        AccountId account;
        Tick release;
        Tick deadline;
        Tick cpu_ticks;
        std::uint32_t tokens_per_tick;
    };

    enum class State { waiting, ready, completed, missed, cancelled };

    struct JobInfo {
        Job spec;
        State state;
        Tick remaining;
        std::optional<Tick> finished;
    };

    struct AccountInfo {
        Budget budget;
        Tick period_start;
        std::uint32_t used_cpu;
        std::uint32_t used_tokens;
        std::size_t ready;
    };

    struct Stats {
        Tick busy_ticks{};
        Tick idle_ticks{};
        std::uint64_t tokens{};
        std::uint64_t completed{};
        std::uint64_t missed{};
        std::uint64_t cancelled{};
        std::uint64_t preemptions{};
        bool saturated{};
    };

    struct Slice {
        Tick begin;
        Tick end;
        std::optional<JobId> job;  // Empty for idle intervals.
        std::uint32_t tokens;
        bool operator==(const Slice&) const = default;
    };

    // Quotas refill at multiples of period, without carry. The token scale
    // expresses the cost of one CPU tick in units of fair service.
    explicit Scheduler(Tick period, Tick quantum = 1,
                       std::uint32_t token_units_per_tick = 1, Tick start = 0);

    void add_account(AccountId id, Budget budget);
    void submit(Job job);
    bool cancel(JobId id);
    bool forget(JobId id);  // Only terminal records may be retired.

    // Run the earliest eligible deadline until the next scheduling event,
    // or advance idle time. Deadlines are exclusive. A completion exactly
    // on the boundary succeeds. An earlier deadline interrupts a quantum.
    // An observation horizon alone preserves the unfinished quantum.
    // Returns nullopt exactly when limit == now(). Past limits are errors.
    [[nodiscard]] std::optional<Slice> step_until(Tick limit);

    [[nodiscard]] Tick now() const noexcept { return clock_.now(); }
    [[nodiscard]] JobInfo job(JobId id) const;
    [[nodiscard]] AccountInfo account(AccountId id) const;
    [[nodiscard]] Stats stats() const noexcept { return stats_; }
    [[nodiscard]] std::size_t pending() const noexcept { return deadlines_.size(); }

private:
    using Queue = std::set<std::pair<Tick, JobId>>;

    // Integral service can require 96 bits over a 64-bit clock. Preserve the
    // division remainder so splitting a dispatch never changes fair ordering.
    struct Service {
        std::uint64_t high{};
        std::uint64_t low{};
        std::uint32_t remainder{};
        void debit(std::uint64_t charge, std::uint32_t weight) noexcept;
    };

    struct Account {
        Budget budget;
        Tick epoch{};
        std::uint32_t cpu{};
        std::uint32_t tokens{};
        Service service{};
        Queue ready{};
    };

    struct Candidate {
        JobId id;
        const Account* owner;
        Tick deadline;
    };

    VirtualClock clock_;
    Tick period_;
    Tick quantum_;
    std::uint32_t unit_cost_;
    std::map<AccountId, Account> accounts_;
    std::map<JobId, JobInfo> jobs_;
    Queue future_;
    Queue deadlines_;
    Stats stats_{};
    std::optional<JobId> running_;
    Tick quantum_left_{};
    Service frontier_{};

    [[nodiscard]] Tick epoch() const noexcept;
    void settle(const Service* last = nullptr);
    void refresh_frontier(const Service* last) noexcept;
    void replenish(Account& owner) const noexcept;
    void activate(Account& owner) const noexcept;
    void count(std::uint64_t& counter, std::uint64_t delta) noexcept;
    [[nodiscard]] bool eligible(const Job& job, const Account& owner) const noexcept;
    [[nodiscard]] std::optional<JobId> select();
    [[nodiscard]] static bool earlier(const Candidate& a, const Candidate& b) noexcept;
};

}  // namespace swarmos
