// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>
#include "sandbox/replay.hpp"

using namespace swarmos;

int main() {
    const std::vector<std::string> refute{
        "/usr/bin/python3", "-I", "-B", "-S", "-c",
        "import sys; print(sum(range(100))); sys.exit(42)"
    };
    const auto result = reproduce_execution(refute, 3000);
    assert(result.verified() && result.exit_code == 42);
    assert(result.first_receipt == result.second_receipt);
    const auto original = run_jailed(refute, 3000);
    assert(original.stdout_bytes == "4950\n" && original.stderr_bytes.empty());
    for (unsigned i = 0; i < 6; ++i) {
        auto changed = original;
        switch (i) {
            case 0: changed.exit_code = 0; break;
            case 1: changed.stdout_bytes += "0"; break;
            case 2: changed.stderr_bytes += "x"; break;
            case 3: changed.receipt.pop_back(); break;
            case 4: changed.policy_sha256[1] ^= 1; break;
            case 5: changed.executable_sha256[0] ^= 1; break;
        }
        const auto check = compare_executions(refute, 3000, original, changed);
        assert(check.status == ReplayStatus::invalid_receipt);
        assert(check.exit_code == -1);
    }
    auto varies = refute;
    varies.back() = "import os; print(os.getpid())";
    const auto mismatch = reproduce_execution(varies, 3000);
    assert(mismatch.status == ReplayStatus::changed_output && !mismatch.verified());
    assert(mismatch.first_receipt != mismatch.second_receipt);
    assert(mismatch.exit_code == -1);
    auto bounded = refute;
    bounded.back() = "while True: pass";
    const auto short_run = reproduce_execution(bounded, 100);
    assert(short_run.status == ReplayStatus::incomplete);
    assert(short_run.second_receipt.empty());
}
