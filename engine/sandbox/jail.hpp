// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace swarmos {

enum class JailStatus : std::uint8_t { exited, signaled, timed_out, output_limit };

struct JailResult {
    JailStatus status = JailStatus::exited;
    // A normal process exit is distinct from termination by a signal.
    int exit_code = -1;
    int signal_number = 0;
    std::string stdout_bytes;
    std::string stderr_bytes;
    std::string executable_sha256;
    std::string policy_sha256;
    std::string receipt;
};

inline constexpr std::size_t jail_output_limit = 1024 * 1024;
inline constexpr std::uint64_t jail_address_space = 256 * 1024 * 1024;

// Direct Linux ELF execution. argv[0] must name a regular executable in
// a trusted, stable installation. No shell expansion or workspace access.
// The parent retains ownership of child reaping. SIGCHLD must not be ignored.
// Runtime dependencies are limited to the system loader, library directories
// and the matching Python standard library for the Python interpreter.
// Compile code outside the jail. Pass reviewed input as arguments.
// Launch failures throw, with no fallback to unconstrained execution.
[[nodiscard]] JailResult run_jailed(const std::vector<std::string>& argv,
                                    std::uint32_t timeout_ms);

// Recompute the length-delimited SHA-256 transcript. Receipts detect changes
// when compared to a trusted digest. They do not authenticate a remote signer
// or attest to the installed libraries, machine, clock or kernel.
[[nodiscard]] bool verify_jail_receipt(const std::vector<std::string>& argv,
                                       std::uint32_t timeout_ms,
                                       const JailResult& result);

} // namespace swarmos
