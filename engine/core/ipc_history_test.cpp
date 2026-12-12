// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "core/ipc.hpp"
#include <atomic>
#include <barrier>
#include <deque>
#include <iostream>
#include <set>
#include <thread>
#include <vector>

namespace {
using namespace swarmos;

enum class Action { publish, full, pop, empty, busy };
struct Event {
    unsigned begin;
    unsigned end;
    Action action;
    unsigned value;
};

using Mask = std::uint32_t;
using Fifo = std::deque<unsigned>;

// A history is legal if there exists a sequential execution preserving
// every happens-before edge induced by nonoverlapping intervals. All queue
// contents are part of the memoization key. Equal completed sets can leave
// different orders in the queue when several calls overlap.
class History {
    const std::vector<Event>& events_;
    const unsigned bound_;
    const Mask done_;
    std::vector<Mask> must_precede_;
    std::set<std::pair<Mask, Fifo>> failed_;

    bool apply(const Event& event, Fifo& queue) const {
        switch (event.action) {
        case Action::full:
            return queue.size() == bound_;
        case Action::busy:
            // A staging miss carries no FIFO occupancy assertion.
            return true;
        case Action::empty:
            return queue.empty();
        case Action::publish:
            if (queue.size() == bound_) return false;
            queue.push_back(event.value);
            return true;
        case Action::pop:
            if (queue.empty() || queue.front() != event.value) return false;
            queue.pop_front();
            return true;
        }
        return false;
    }

    bool extend(Mask complete, const Fifo& queue) {
        if (complete == done_) return queue.empty();
        if (failed_.contains({complete, queue})) return false;
        for (std::size_t i = 0; i < events_.size(); ++i) {
            const auto bit = Mask{1} << i;
            if ((complete & bit) || (must_precede_[i] & ~complete)) continue;
            Fifo next = queue;
            if (apply(events_[i], next) && extend(complete | bit, next)) return true;
        }
        failed_.emplace(complete, queue);
        return false;
    }

public:
    History(const std::vector<Event>& events, unsigned capacity)
        : events_(events), bound_(capacity), done_((Mask{1} << events.size()) - 1),
          must_precede_(events.size()) {
        for (std::size_t i = 0; i < events.size(); ++i) {
            for (std::size_t j = 0; j < events.size(); ++j) {
                if (events[j].end < events[i].begin) must_precede_[i] |= Mask{1} << j;
            }
        }
    }
    bool accepts() { return extend(0, {}); }
};

void reference_checks() {
    const Event push{0, 3, Action::publish, 1};
    const Event second{1, 2, Action::publish, 2};
    const Event pop{4, 5, Action::pop, 2};
    const Event last{6, 7, Action::pop, 1};
    assert(History({push, second, pop, last}, 2).accepts());
    assert(!History({push, second, pop, last}, 1).accepts());
    assert(!History({{0, 1, Action::publish, 1}, {2, 3, Action::publish, 2}, pop, last}, 2).accepts());
    assert(!History({push, last, {8, 9, Action::pop, 1}}, 1).accepts());
    assert(!History({push, {4, 5, Action::empty, 0}, last}, 1).accepts());
    assert(History({push, {1, 2, Action::empty, 0}, last}, 1).accepts());
    assert(!History({{0, 1, Action::full, 1}}, 2).accepts());
}

template<class Queue, unsigned Producers>
void histories(unsigned count) {
    constexpr unsigned writes = 3;
    constexpr unsigned reads = 5;
    constexpr unsigned slots = Producers * writes + reads;
    static_assert(slots + Queue::capacity() + 1 < 32);
    for (unsigned round = 0; round < count; ++round) {
        // Cover both ordinary generations and wraparound at the ticket limit.
        Queue ring(round % 2 ? UINT64_MAX - (round % 6) : round);
        std::atomic<unsigned> stamp{};
        std::barrier rendezvous(Producers + 1);
        std::vector<Event> events(slots);
        const auto pop = [&] {
            const auto start = stamp.fetch_add(1);
            const auto value = ring.try_pop();
            const auto end = stamp.fetch_add(1);
            return Event{start, end, value ? Action::pop : Action::empty, value.value_or(0)};
        };
        {
            std::vector<std::jthread> threads;
            for (unsigned writer = 0; writer < Producers; ++writer) {
                threads.emplace_back([&, writer] {
                    rendezvous.arrive_and_wait();
                    for (unsigned i = 0; i < writes; ++i) {
                        if ((round + writer + i) % 3 == 0) std::this_thread::yield();
                        unsigned value = writer * writes + i + 1;
                        const auto start = stamp.fetch_add(1);
                        Action result;
                        if constexpr (Producers == 1) {
                            result = ring.try_push(value) ? Action::publish : Action::full;
                        } else {
                            const auto outcome = ring.offer(value);
                            result = outcome == PushResult::published ? Action::publish :
                                     outcome == PushResult::busy ? Action::busy : Action::full;
                        }
                        events[writer * writes + i] = {start, stamp.fetch_add(1), result, value};
                    }
                });
            }
            rendezvous.arrive_and_wait();
            for (unsigned i = 0; i < reads; ++i) {
                if ((round + i) % 2 == 0) std::this_thread::yield();
                events[Producers * writes + i] = pop();
            }
        }
        for (unsigned i = 0; i <= Queue::capacity(); ++i) {
            events.push_back(pop());
            if (events.back().action == Action::empty) break;
        }
        assert(events.back().action == Action::empty);
        if (!History(events, Queue::capacity()).accepts()) {
            std::cerr << "Rejected history round " << round << " capacity " << Queue::capacity() << '\n';
            for (const auto& event : events) {
                std::cerr << event.begin << ' ' << event.end << ' '
                          << static_cast<int>(event.action) << ' ' << event.value << '\n';
            }
            assert(false);
        }
    }
}
} // namespace

int main() {
    reference_checks();
    histories<SpscRing<unsigned, 1>, 1>(100);
    histories<SpscRing<unsigned, 4>, 1>(100);
    histories<MpscRing<unsigned, 1>, 3>(200);
    histories<MpscRing<unsigned, 2>, 3>(200);
    histories<MpscRing<unsigned, 4>, 3>(200);
}
