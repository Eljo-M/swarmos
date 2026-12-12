// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "ipc.hpp"

#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <deque>
#include <limits>
#include <memory>
#include <optional>
#include <random>
#include <stdexcept>
#include <string>
#include <thread>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

using namespace swarmos;
using Word = std::uint64_t;
using Clock = std::chrono::steady_clock;
constexpr Word last_word = std::numeric_limits<Word>::max();

template <class Queue>
void match_reference(Word initial) {
    static_assert(!std::is_copy_constructible_v<Queue>);
    static_assert(!std::is_move_constructible_v<Queue>);
    Queue queue(initial);
    std::deque<Word> reference;
    std::mt19937_64 rng(initial);
    Word unchanged = 42;
    assert(!queue.try_pop(unchanged));
    assert(unchanged == 42);
    for (std::size_t i = 0; i < queue.capacity(); ++i) {
        assert(queue.try_push(i));
        reference.push_back(i);
    }
    assert(!queue.try_push(123));
    for (std::size_t step = 0; step < 100000; ++step) {
        if (rng() & 1) {
            const Word value = rng();
            const bool success = queue.try_push(value);
            assert(success == (reference.size() < queue.capacity()));
            if (success) {
                reference.push_back(value);
            }
        } else {
            auto result = queue.try_pop();
            assert(result.has_value() == !reference.empty());
            if (result) {
                assert(*result == reference.front());
                reference.pop_front();
            }
        }
    }
    while (!reference.empty()) {
        assert(queue.try_pop(unchanged));
        assert(unchanged == reference.front());
        reference.pop_front();
    }
    assert(!queue.try_pop());
}

struct alignas(128) Labeled {
    std::unique_ptr<std::string> bytes;
    std::string principal;
    int integrity;

    Labeled(std::string value, std::string owner, int label)
        : bytes(std::make_unique<std::string>(std::move(value))),
          principal(std::move(owner)), integrity(label) {}
};

template <class Ring>
void move_only_backpressure() {
    Ring queue;
    Labeled first("first", "alice", 0);
    Labeled second("second", "bob", 1);
    Labeled last(std::string(512, 'x'), std::string(64, 'z'), 2);
    const auto* original = last.bytes.get();
    assert(queue.try_push(std::move(first)));
    assert(queue.try_push(std::move(second)));
    for (int i = 0; i < 32; ++i) {
        assert(!queue.try_push(std::move(last)));
        assert(last.bytes.get() == original);
        assert(*last.bytes == std::string(512, 'x'));
        assert(last.principal == std::string(64, 'z'));
        assert(last.integrity == 2);
    }
    auto result = queue.try_pop();
    assert(result && *result->bytes == "first");
    assert(result->principal == "alice" && result->integrity == 0);
    assert(queue.try_push(std::move(last)));
    assert(!last.bytes);
    assert(queue.try_pop(first));
    assert(*first.bytes == "second");
    assert(first.principal == "bob" && first.integrity == 1);
    assert(queue.try_pop(second));
    assert(second.bytes.get() == original && second.integrity == 2);
    assert(!queue.try_pop());
}

class Counted {
public:
    static inline int alive = 0;
    static inline bool fail = false;
    int number;

    explicit Counted(int id) : number(id) {
        if (fail) {
            throw std::runtime_error("construction failure");
        }
        ++alive;
    }
    Counted(const Counted& rhs) : Counted(rhs.number) {}
    Counted(Counted&& rhs) noexcept : number(rhs.number) { ++alive; }
    Counted& operator=(Counted&&) noexcept = default;
    ~Counted() { --alive; }
};

template <class Ring>
void lifetime_and_exceptions() {
    assert(Counted::alive == 0);
    {
        Ring queue;
        const Counted example(77);
        Counted::fail = true;
        for (int i = 0; i < 25; ++i) {
            try {
                (void)queue.try_push(example);
                assert(false);
            } catch (const std::runtime_error&) {
                assert(!queue.try_pop());
                assert(Counted::alive == 1);
            }
        }
        Counted::fail = false;
        assert(queue.try_push(example));
        assert(queue.try_push(example));
        assert(!queue.try_push(example));
        assert(Counted::alive == 3);
        {
            auto item = queue.try_pop();
            assert(item && item->number == 77);
            assert(Counted::alive == 3);
        }
        assert(Counted::alive == 2);
        // Leave the second message enqueued to check destruction on shutdown.
    }
    assert(Counted::alive == 0);
}

void wait_for(const std::atomic<int>& counter, int expected) {
    const auto limit = Clock::now() + std::chrono::seconds(30);
    while (counter.load(std::memory_order_acquire) < expected) {
        assert(Clock::now() < limit);
        std::this_thread::yield();
    }
}

struct Gate {
    std::atomic<int> entered{0};
    std::atomic<int> released{0};
};

class Delayed {
public:
    int id;
    Gate* gate;
    explicit Delayed(int value, Gate* barrier = nullptr) : id(value), gate(barrier) {}
    Delayed(Delayed&& other) noexcept
        : id(other.id), gate(nullptr) {
        if (other.gate) {
            other.gate->entered.fetch_add(1, std::memory_order_release);
            wait_for(other.gate->released, 1);
        }
        other.id = -1;
    }
    Delayed& operator=(Delayed&&) noexcept = default;
};

void stalled_producer_progress() {
    MpscRing<Delayed, 2> queue;
    Gate gate;
    std::thread slow([&] {
        assert(queue.try_push(Delayed(0, &gate)));
    });
    wait_for(gate.entered, 1);
    for (int i = 1; i <= 10000; ++i) {
        assert(queue.try_push(Delayed(i)));
        auto value = queue.try_pop();
        assert(value && value->id == i);
    }
    assert(!queue.try_pop());
    gate.released.store(1, std::memory_order_release);
    slow.join();
    auto last = queue.try_pop();
    assert(last && last->id == 0);
    assert(!queue.try_pop());
}

void distinguish_staging_contention() {
    MpscRing<Delayed, 1> queue;
    Gate gate;
    std::array<PushResult, 2> status{};
    std::array<std::thread, 2> workers;
    for (std::size_t i = 0; i < workers.size(); ++i) {
        workers[i] = std::thread([&, i] {
            status[i] = queue.offer(Delayed(static_cast<int>(i), &gate));
        });
    }
    wait_for(gate.entered, 2);
    Delayed value(42);
    assert(queue.offer(std::move(value)) == PushResult::busy);
    assert(value.id == 42);
    assert(!queue.try_pop());
    gate.released.store(1, std::memory_order_release);
    for (auto& worker : workers) {
        worker.join();
    }
    const int winner = status[0] == PushResult::published ? 0 : 1;
    assert(status[winner] == PushResult::published);
    assert(status[1 - winner] == PushResult::full);
    assert(queue.offer(std::move(value)) == PushResult::full);
    assert(value.id == 42);
    auto item = queue.try_pop();
    assert(item && item->id == winner);
    assert(queue.offer(std::move(value)) == PushResult::published);
    assert(queue.try_pop(value) && value.id == 42);
}

struct Frame {
    std::size_t producer;
    Word sequence;
    std::array<Word, 8> checks;

    Frame(std::size_t writer, Word index) : producer(writer), sequence(index) {
        Word state = (Word(producer) << 52) | sequence;
        for (auto& word : checks) {
            state = state * 6364136223846793005ULL + 1442695040888963407ULL;
            word = state;
        }
    }
};

template <class Ring, std::size_t Producers>
void stress(Word iterations) {
    Ring queue(last_word - 1000);
    std::atomic<int> ready{0};
    std::atomic<int> start{0};
    std::vector<std::thread> workers;
    const auto limit = Clock::now() + std::chrono::seconds(90);
    for (std::size_t writer = 0; writer < Producers; ++writer) {
        workers.emplace_back([&, writer] {
            ready.fetch_add(1, std::memory_order_release);
            wait_for(start, 1);
            for (Word index = 0; index < iterations; ++index) {
                const Frame value(writer, index);
                while (!queue.try_push(value)) {
                    assert(Clock::now() < limit);
                    std::this_thread::yield();
                }
                if (index % 257 == writer) {
                    std::this_thread::yield();
                }
            }
        });
    }
    wait_for(ready, Producers);
    start.store(1, std::memory_order_release);
    std::array<Word, Producers> expected{};
    for (Word delivered = 0; delivered < iterations * Producers;) {
        auto item = queue.try_pop();
        if (!item) {
            assert(Clock::now() < limit);
            std::this_thread::yield();
            continue;
        }
        assert(item->producer < Producers);
        assert(item->sequence == expected[item->producer]);
        assert(item->checks == Frame(item->producer, item->sequence).checks);
        ++expected[item->producer];
        ++delivered;
    }
    for (auto& worker : workers) {
        worker.join();
    }
    for (Word count : expected) {
        assert(count == iterations);
    }
    assert(!queue.try_pop());
}

}  // namespace

int main() {
    match_reference<SpscRing<Word, 1>>(last_word);
    match_reference<SpscRing<Word, 8>>(last_word - 3);
    match_reference<SpscRing<Word, 128>>(17);
    match_reference<MpscRing<Word, 1>>(last_word);
    match_reference<MpscRing<Word, 8>>(last_word - 3);
    match_reference<MpscRing<Word, 128>>(17);
    move_only_backpressure<SpscRing<Labeled, 2>>();
    move_only_backpressure<MpscRing<Labeled, 2>>();
    lifetime_and_exceptions<SpscRing<Counted, 2>>();
    lifetime_and_exceptions<MpscRing<Counted, 2>>();
    stalled_producer_progress();
    distinguish_staging_contention();
    stress<SpscRing<Frame, 16>, 1>(100000);
    stress<MpscRing<Frame, 1>, 4>(5000);
    stress<MpscRing<Frame, 64>, 6>(25000);
}
