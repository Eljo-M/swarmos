// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <nlohmann/json_fwd.hpp>
#include <cstddef>
#include <optional>
#include <vector>

namespace swarmos {

struct ConformalDecision {
    std::size_t rank;
    std::optional<double> threshold;
    bool accepted;
    bool operator==(const ConformalDecision&) const = default;
};

// Calibrate on held-out unsupported claims scored by a frozen rule. Under
// exchangeability with a new unsupported example, the marginal probability
// of accepting that example is at most floor((n+1)*alpha)/(n+1). The bound
// does not cover the fraction of unsupported claims among accepted claims.
// Strict comparison makes repeated scores conservative.
class ConformalGate final {
public:
    static constexpr std::size_t max_calibration = 1u << 20;

    // Fit by selection on an owned buffer. Moving a vector avoids copying.
    // The fitted object retains only the one-based rank and order statistic.
    ConformalGate(std::vector<double> calibration, double alpha);

    // Alpha is interpreted as its shortest round-tripping decimal, matching
    // the wire contract across float64 implementations.
    [[nodiscard]] static std::size_t rank_for(std::size_t n, double alpha);
    [[nodiscard]] std::size_t rank() const noexcept { return rank_; }
    [[nodiscard]] std::optional<double> threshold() const noexcept { return threshold_; }
    [[nodiscard]] bool accepts(double score) const;
    [[nodiscard]] ConformalDecision evaluate(double score) const;

private:
    std::size_t rank_;
    std::optional<double> threshold_;
};

[[nodiscard]] nlohmann::json evaluate_conformal(const nlohmann::json& request);

} // namespace swarmos
