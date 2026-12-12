// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "sandbox/replay.hpp"

namespace swarmos {

ReplayCheck compare_executions(const std::vector<std::string>& argv,
                              std::uint32_t timeout_ms,
                              const JailResult& first,
                              const JailResult& second) {
    using State = ReplayStatus;
    const auto reject = [&](State reason) {
        return ReplayCheck{reason, first.receipt, second.receipt, -1};
    };
    if (!verify_jail_receipt(argv, timeout_ms, first) ||
        !verify_jail_receipt(argv, timeout_ms, second)) {
        return reject(State::invalid_receipt);
    }
    if (first.executable_sha256 != second.executable_sha256) {
        return reject(State::changed_image);
    }
    if (first.policy_sha256 != second.policy_sha256) {
        return reject(State::changed_policy);
    }
    if (first.status != JailStatus::exited || second.status != JailStatus::exited) {
        return reject(State::incomplete);
    }
    if (first.exit_code != second.exit_code || first.signal_number != second.signal_number) {
        return reject(State::changed_termination);
    }
    if (first.stdout_bytes != second.stdout_bytes ||
        first.stderr_bytes != second.stderr_bytes || first.receipt != second.receipt) {
        return reject(State::changed_output);
    }
    return {State::reproduced, first.receipt, second.receipt, first.exit_code};
}

ReplayCheck reproduce_execution(const std::vector<std::string>& argv,
                                std::uint32_t timeout_ms) {
    const auto first = run_jailed(argv, timeout_ms);
    if (first.status != JailStatus::exited) {
        return {ReplayStatus::incomplete, first.receipt, {}, -1};
    }
    return compare_executions(argv, timeout_ms, first, run_jailed(argv, timeout_ms));
}
} // namespace swarmos
