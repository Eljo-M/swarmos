// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <array>
#include <atomic>
#include <bit>
#include <concepts>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <type_traits>
#include <utility>

namespace swarmos {

// In-process FIFO queues for typed messages. Put labels in T alongside the
// value so one publication transfers both. The queue stores no borrowed
// payload buffers. Any references inside T still obey their own lifetime rules.
//
// Never destroy a queue before joining its users. Consumer operations belong
// to one thread. Role transfers between threads require external synchronization.
// Progress guarantees cover queue machinery only, excluding user code in T.

namespace ipc_detail {

using Ticket = std::uint64_t;
static_assert(std::atomic<Ticket>::is_always_lock_free,
              "The IPC queue requires lock-free 64-bit atomics");

template <class T>
concept Message = std::is_nothrow_move_constructible_v<T> &&
                  std::is_nothrow_destructible_v<T> &&
                  std::is_object_v<T> && !std::is_array_v<T>;

// Separate single-writer state to avoid cache-line contention on cursor updates.
struct alignas(64) Cursor {
    std::atomic<Ticket> position;
    Ticket cached_peer;
    explicit Cursor(Ticket start) noexcept : position(start), cached_peer(start) {}
};

}  // namespace ipc_detail

// One producer, one consumer. Both paths are wait-free. All Capacity slots
// are usable, including when Capacity == 1. Unsigned subtraction is intentional:
// the two cursors never diverge by more than Capacity even at integer rollover.
template <ipc_detail::Message T, std::size_t Capacity>
class SpscRing final {
    using Ticket = ipc_detail::Ticket;
    static_assert(std::has_single_bit(Capacity));
    static_assert(Capacity <= (Ticket{1} << 62));
    static constexpr Ticket mask = Capacity - 1;

    ipc_detail::Cursor write_;
    ipc_detail::Cursor read_;
    std::array<std::optional<T>, Capacity> slots_{};

public:
    SpscRing() noexcept : SpscRing(0) {}
    explicit SpscRing(Ticket first_ticket) noexcept
        : write_(first_ticket), read_(first_ticket) {}

    [[nodiscard]] static constexpr std::size_t capacity() noexcept {
        return Capacity;
    }

    // No constructor runs on backpressure. If construction throws, no cursor
    // has advanced and this slot remains available for the next call.
    template <class... Args>
        requires std::constructible_from<T, Args...>
    [[nodiscard]] bool try_emplace(Args&&... args)
        noexcept(std::is_nothrow_constructible_v<T, Args...>) {
        const Ticket next = write_.position.load(std::memory_order_relaxed);
        if (next - write_.cached_peer == Capacity) {
            write_.cached_peer = read_.position.load(std::memory_order_acquire);
            if (next - write_.cached_peer == Capacity) {
                return false;
            }
        }
        slots_[next & mask].emplace(std::forward<Args>(args)...);
        write_.position.store(next + 1, std::memory_order_release);
        return true;
    }

    [[nodiscard]] bool try_push(T&& value) noexcept {
        return try_emplace(std::move(value));
    }

    [[nodiscard]] bool try_push(const T& value)
        noexcept(std::is_nothrow_copy_constructible_v<T>)
        requires std::is_copy_constructible_v<T> {
        return try_emplace(value);
    }

    [[nodiscard]] std::optional<T> try_pop() noexcept {
        const Ticket next = read_.position.load(std::memory_order_relaxed);
        if (next == read_.cached_peer) {
            read_.cached_peer = write_.position.load(std::memory_order_acquire);
            if (next == read_.cached_peer) {
                return std::nullopt;
            }
        }
        auto& slot = slots_[next & mask];
        std::optional<T> result(std::move(slot));
        slot.reset();
        read_.position.store(next + 1, std::memory_order_release);
        return result;
    }

    [[nodiscard]] bool try_pop(T& output) noexcept
        requires std::is_nothrow_move_assignable_v<T> {
        auto result = try_pop();
        if (!result) {
            return false;
        }
        output = std::move(*result);
        return true;
    }
};

enum class PushResult {
    published,
    full,  // No free ring slot in the observed generation.
    busy   // Concurrent producers occupy the staging pool. Retry later.
};

// Many producers, one consumer. A producer constructs T in an exclusive node
// before it takes any position in the FIFO. Its successful descriptor CAS
// orders the message relative to every other publication. A delayed producer
// cannot leave a gap between committed messages. The tail is a hint that any
// participant can advance after seeing a committed descriptor.
//
// Producers are lock-free, with possible individual starvation under sustained
// contention. The consumer is wait-free. Operations allocate no queue storage.
// There are Capacity extra nodes for in-flight pushes. Exhausting the pool
// yields busy without consuming the caller's value. No method waits for space.
//
// Tickets use 62 bits, allowing a repeated generation only after 2^62 pushes.
// A participant must not suspend across a full ticket cycle during one call.
template <ipc_detail::Message T, std::size_t Capacity>
class MpscRing final {
    using Ticket = ipc_detail::Ticket;
    static_assert(std::has_single_bit(Capacity));
    static_assert(Capacity <= (Ticket{1} << 60));
    static_assert(Capacity * 2 > Capacity);

    static constexpr Ticket ticket_mask = (Ticket{1} << 62) - 1;
    static constexpr Ticket slot_mask = Capacity - 1;
    static constexpr std::size_t pool_size = Capacity * 2;
    static constexpr Ticket payload_mask = (Ticket{4} * Capacity) - 1;

    // The physical index supplies the low log2(Capacity) bits of the ticket.
    // Reuse those bits and two extra bits for a 1-based node index. Zero
    // denotes an empty slot. High bits are the generation of that slot.
    static constexpr Ticket empty_word(Ticket ticket) noexcept {
        return (ticket & ~slot_mask) << 2;
    }

    static constexpr Ticket successor(Ticket ticket) noexcept {
        return (ticket + 1) & ticket_mask;
    }

    struct Node {
        std::atomic_flag claimed = ATOMIC_FLAG_INIT;
        std::optional<T> value;
    };

    alignas(64) std::atomic<Ticket> tail_;
    alignas(64) Ticket head_;
    alignas(64) std::array<std::atomic<Ticket>, Capacity> slots_{};
    alignas(64) std::array<Node, pool_size> nodes_{};

    [[nodiscard]] std::size_t acquire_node() noexcept {
        const Ticket hint = tail_.load(std::memory_order_relaxed);
        for (std::size_t offset = 0; offset < pool_size; ++offset) {
            const std::size_t index = (hint + offset) & (pool_size - 1);
            auto& flag = nodes_[index].claimed;
            if (!flag.test(std::memory_order_relaxed) &&
                !flag.test_and_set(std::memory_order_acquire)) {
                return index;
            }
        }
        return pool_size;
    }

    void release_node(std::size_t index) noexcept {
        nodes_[index].value.reset();
        nodes_[index].claimed.clear(std::memory_order_release);
    }

    void help_advance(Ticket ticket) noexcept {
        const Ticket next = successor(ticket);
        // A failed strong CAS means another participant advanced this ticket.
        tail_.compare_exchange_strong(ticket, next, std::memory_order_release,
                                      std::memory_order_relaxed);
    }

    [[nodiscard]] bool publish(std::size_t index) noexcept {
        for (;;) {
            const Ticket ticket = tail_.load(std::memory_order_acquire);
            auto& slot = slots_[ticket & slot_mask];
            const Ticket empty = empty_word(ticket);
            Ticket word = slot.load(std::memory_order_acquire);
            if (word == empty) {
                if (slot.compare_exchange_strong(word, empty | (index + 1),
                                                 std::memory_order_release,
                                                 std::memory_order_relaxed)) {
                    // The consumer may already own the node. Never touch its
                    // contents again on this path.
                    help_advance(ticket);
                    return true;
                }
                continue;
            }
            const Ticket generation = word & ~payload_mask;
            if (generation == empty) {
                help_advance(ticket);
            } else if (generation == empty_word(ticket - Capacity) &&
                       (word & payload_mask) != 0) {
                return false;
            }
            // A newer generation means another participant made progress.
            // Reload the tail instead of using a stale slot observation.
        }
    }

public:
    MpscRing() noexcept : MpscRing(0) {}
    explicit MpscRing(Ticket first_ticket) noexcept
        : tail_(first_ticket & ticket_mask), head_(first_ticket & ticket_mask) {
        for (std::size_t i = 0; i < Capacity; ++i) {
            const Ticket ticket = (head_ + i) & ticket_mask;
            slots_[ticket & slot_mask].store(empty_word(ticket),
                                             std::memory_order_relaxed);
        }
    }

    [[nodiscard]] static constexpr std::size_t capacity() noexcept {
        return Capacity;
    }

    // A lost race for the final slot restores the payload by move assignment.
    // T must preserve its message value across a move round trip. Types with
    // observable move side effects should use the const-reference overload.
    [[nodiscard]] PushResult offer(T&& value) noexcept
        requires std::is_nothrow_move_assignable_v<T> {
        const auto index = acquire_node();
        if (index == pool_size) {
            return PushResult::busy;
        }
        auto& staged = nodes_[index].value;
        staged.emplace(std::move(value));
        if (publish(index)) {
            return PushResult::published;
        }
        value = std::move(*staged);
        release_node(index);
        return PushResult::full;
    }

    [[nodiscard]] PushResult offer(const T& value)
        noexcept(std::is_nothrow_copy_constructible_v<T>)
        requires std::is_copy_constructible_v<T> {
        const auto index = acquire_node();
        if (index == pool_size) {
            return PushResult::busy;
        }
        if constexpr (std::is_nothrow_copy_constructible_v<T>) {
            nodes_[index].value.emplace(value);
        } else {
            try {
                nodes_[index].value.emplace(value);
            } catch (...) {
                release_node(index);
                throw;
            }
        }
        if (publish(index)) {
            return PushResult::published;
        }
        release_node(index);
        return PushResult::full;
    }

    [[nodiscard]] bool try_push(T&& value) noexcept
        requires std::is_nothrow_move_assignable_v<T> {
        return offer(std::move(value)) == PushResult::published;
    }

    [[nodiscard]] bool try_push(const T& value)
        noexcept(std::is_nothrow_copy_constructible_v<T>)
        requires std::is_copy_constructible_v<T> {
        return offer(value) == PushResult::published;
    }

    [[nodiscard]] std::optional<T> try_pop() noexcept {
        auto& slot = slots_[head_ & slot_mask];
        const Ticket word = slot.load(std::memory_order_acquire);
        const Ticket node = word & payload_mask;
        if (node == 0 || (word & ~payload_mask) != empty_word(head_)) {
            return std::nullopt;
        }
        // Bring the tail past this generation before recycling the descriptor.
        // This also covers a producer suspended immediately after publication.
        help_advance(head_);
        std::optional<T> result(std::move(nodes_[node - 1].value));
        release_node(node - 1);
        slot.store(empty_word(head_ + Capacity), std::memory_order_release);
        head_ = successor(head_);
        return result;
    }

    [[nodiscard]] bool try_pop(T& output) noexcept
        requires std::is_nothrow_move_assignable_v<T> {
        auto result = try_pop();
        if (!result) {
            return false;
        }
        output = std::move(*result);
        return true;
    }
};

}  // namespace swarmos
