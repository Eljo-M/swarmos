// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once
#include "sandbox/jail.hpp"

namespace swarmos {

enum class ReplayStatus {
    reproduced, changed_image, changed_policy, changed_output,
    changed_termination, incomplete, invalid_receipt
};

struct ReplayCheck {
    ReplayStatus status;
    std::string first_receipt;
    std::string second_receipt;
    // Result is usable as evidence only for a reproduced normal exit.
    int exit_code;
    [[nodiscard]] bool verified() const noexcept {
        return status == ReplayStatus::reproduced;
    }
};

// Receipt equality is evidence of repeatability on this installation.
// It cannot imply that all future executions will agree.
[[nodiscard]] ReplayCheck compare_executions(const std::vector<std::string>& argv,
    std::uint32_t timeout_ms, const JailResult& first, const JailResult& second);

// Two fresh processes. The timeout applies separately to each invocation.
// A failed first invocation never triggers an automatic retry.
[[nodiscard]] ReplayCheck reproduce_execution(const std::vector<std::string>& argv,
    std::uint32_t timeout_ms);

} // namespace swarmos
