// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <nlohmann/json_fwd.hpp>
#include <cstddef>
#include <cstdint>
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

// A stream consists of ordered, independently labeled unsupported examples.
// Evaluate is a read-only preview. Step scores the next such example under
// the current level and then consumes its feedback exactly once. Serialize
// each stream, including any preview that must agree with the next step.
//
// The controlled quantity is the average false acceptance rate over this
// stream. A local window can deviate sharply from the target, and selecting
// only accepted claims for review changes the population being calibrated.
class AdaptiveConformalGate final {
public:
    static constexpr std::uint64_t max_observations = std::uint64_t{1} << 53;

    // To resume, restore the original calibration, parameters and counters
    // together. The caller authenticates this state. Count and level checks
    // alone cannot establish the history that produced a checkpoint.
    AdaptiveConformalGate(std::vector<double> calibration, double alpha, double gamma,
                          std::uint64_t observations = 0, std::uint64_t errors = 0);
    [[nodiscard]] double alpha() const noexcept { return alpha_; }
    [[nodiscard]] double gamma() const noexcept { return gamma_; }
    // Display only. Rank uses the unrounded rational recurrence on the
    // shortest decimal encodings of alpha and gamma, including on resume.
    [[nodiscard]] double level() const noexcept { return level_; }
    [[nodiscard]] std::uint64_t observations() const noexcept { return observations_; }
    [[nodiscard]] std::uint64_t errors() const noexcept { return errors_; }

    // Rank 0 accepts every score, rank n+1 abstains on every score. Both
    // use a null threshold. Finite order statistics break ties by abstaining.
    [[nodiscard]] ConformalDecision evaluate(double score) const;
    [[nodiscard]] ConformalDecision step(double unsupported_score);

private:
    std::vector<double> sorted_;
    double alpha_, gamma_;
    std::uint64_t observations_{}, errors_{};
    double level_;
    std::size_t rank_;
};

[[nodiscard]] nlohmann::json evaluate_conformal(const nlohmann::json& request);

} // namespace swarmos
