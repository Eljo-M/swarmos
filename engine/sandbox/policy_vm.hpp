// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <array>
#include <cstddef>
#include <cstdint>
#include <initializer_list>
#include <span>
#include <vector>

namespace swarmos {

// Operation numbers are host registry IDs. Syscall IDs refer to the native
// architecture selected by the host. The two authority spaces never overlap.
enum class PolicyKind : std::uint8_t { tool = 1, syscall = 2 };

struct PolicyRequest {
    PolicyKind kind{};
    std::uint32_t operation{};
    std::uint64_t subject{};
    std::uint64_t now{};
    std::uint64_t cost{};
    std::array<std::uint64_t, 6> args{};
};

// Subject and monotonic time come from the host execution context. An
// untrusted request must never construct a grant or supply the clock.
struct PolicyGrant {
    std::uint64_t subject{};
    std::uint64_t tools{};
    std::uint64_t syscalls{};
    std::uint64_t expires_at{}; // Exclusive.

    [[nodiscard]] PolicyGrant attenuate(PolicyGrant requested) const noexcept;
};

struct PolicyRule {
    PolicyKind kind{};
    std::uint32_t operation{};
    std::uint64_t rights{}; // Require every specified bit, at least one.
    std::uint64_t maximum_cost{};
};

enum class PolicyReason : std::uint8_t {
    denied, invalid_request, subject_mismatch, expired,
    missing_rights, operation_mismatch, exhausted, granted
};

struct PolicyDecision {
    bool allowed{};
    PolicyReason reason{PolicyReason::denied};
    std::uint32_t steps{};
    bool operator==(const PolicyDecision&) const = default;
};

enum class PolicyField : std::uint8_t {
    kind, operation, subject, now, cost, arg0, arg1, arg2, arg3, arg4, arg5,
    tool_rights, syscall_rights, expires_at
};

enum class PolicyOp : std::uint8_t {
    deny, permit_tool, permit_syscall,
    load, constant, copy, bit_and, bit_or, bit_xor, and_mask,
    branch_equal, branch_not_equal, branch_above, branch_below,
    branch_any, branch_all, branch_register_above, jump
};

// Register values are unsigned 64-bit integers. Load selects a PolicyField
// by immediate. Branches compare dst to immediate or src and use absolute
// instruction indices. Terminal permits bind target to the exact operation
// and immediate to the required rights. All unused operands must be zero.
struct PolicyInstruction {
    PolicyOp op{};
    std::uint8_t dst{};
    std::uint8_t src{};
    std::uint32_t target{};
    std::uint64_t immediate{};
    bool operator==(const PolicyInstruction&) const = default;
};

// Validation and allocation happen only at load time. Valid programs have
// forward-only control flow, fully initialized operands on every path and
// explicit termination. The same program can serve concurrent readers.
class PolicyVm final {
public:
    static constexpr std::size_t registers = 16;
    static constexpr std::size_t max_instructions = 4096;
    static constexpr std::size_t max_rules = (max_instructions - 4) / 4;
    static constexpr std::size_t wire_header_size = 8;
    static constexpr std::size_t wire_instruction_size = 16;

    PolicyVm();
    explicit PolicyVm(std::vector<PolicyInstruction> code);
    [[nodiscard]] static PolicyVm compile(std::span<const PolicyRule> rules);
    [[nodiscard]] static PolicyVm compile(std::initializer_list<PolicyRule> rules) {
        return compile(std::span<const PolicyRule>(rules.begin(), rules.size()));
    }

    [[nodiscard]] static PolicyVm decode(std::span<const std::uint8_t> bytes);
    [[nodiscard]] std::vector<std::uint8_t> encode() const;
    [[nodiscard]] std::span<const PolicyInstruction> instructions() const noexcept {
        return code_;
    }
    [[nodiscard]] std::uint32_t maximum_steps() const noexcept { return maximum_steps_; }

    [[nodiscard]] PolicyDecision evaluate(const PolicyRequest& request,
                                          const PolicyGrant& grant,
                                          std::uint32_t budget = max_instructions) const noexcept;

private:
    std::vector<PolicyInstruction> code_;
    std::uint32_t maximum_steps_{};
};

} // namespace swarmos
