// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include "merge_claim_dst/conformal_gate.hpp"

#include <algorithm>
#include <cmath>
#include <cstdint>
#include <nlohmann/json.hpp>
#include <random>
#include <stdexcept>
#include <string_view>
#include <utility>
#include <vector>

namespace swarmos {

// Paired score streams with immediate feedback on every unsupported case.
// Coverage here measures abstentions among all labeled unsupported cases.
inline nlohmann::json aci_workload(std::uint32_t seed) {
    using Json = nlohmann::json;
    constexpr double alpha = 0.1, gamma = 0.02;
    constexpr std::uint32_t samples = 8192, width = 256;
    static_assert(samples % width == 0);
    std::mt19937 rng(seed);
    // Avoid implementation-dependent mappings from random bits to scores.
    auto draw = [&] { return static_cast<double>(rng()) * 0x1p-32; };
    std::vector<double> calibration(999);
    std::generate(calibration.begin(), calibration.end(), draw);
    const ConformalGate fixed(calibration, alpha);
    std::vector<double> draws(samples);
    std::generate(draws.begin(), draws.end(), draw);
    Json scenarios = Json::array();
    for (std::string_view name : {"stationary", "abrupt", "gradual", "adversarial"}) {
        AdaptiveConformalGate adaptive(calibration, alpha, gamma);
        std::uint64_t fixed_errors = 0, last_fixed = 0, last_adaptive = 0;
        bool high = false;
        Json windows = Json::array();
        for (std::uint32_t i = 0; i < samples; ++i) {
            double score = draws[i];
            if (name == "abrupt" && i >= samples / 2) {
                score = std::fma(0.2, score, 0.8);
            } else if (name == "gradual") {
                const double floor = 0.8 * i / (samples - 1);
                score = std::fma(1 - floor, score, floor);
            } else if (name == "adversarial") {
                // Use only the pre-decision state. Force long runs of low
                // scores, then burst with high scores until the level falls.
                if (adaptive.level() >= 0.95) high = true;
                if (adaptive.level() <= 0.001) high = false;
                score = high ? 1.0 : 0.0;
            }
            fixed_errors += fixed.accepts(score);
            const auto before = adaptive.level();
            const bool error = adaptive.step(score).accepted;
            const double update = before + gamma * (alpha - static_cast<double>(error));
            if (std::abs(adaptive.level() - update) > 1e-12) {
                throw std::logic_error("Feedback update disagrees with the ACI recurrence");
            }
            if ((i + 1) % width) continue;
            const auto f = fixed_errors - last_fixed, a = adaptive.errors() - last_adaptive;
            windows.push_back({{"end", i + 1}, {"fixed_errors", f}, {"adaptive_errors", a},
                               {"fixed_coverage", 1 - static_cast<double>(f) / width},
                               {"adaptive_coverage", 1 - static_cast<double>(a) / width},
                               {"level", adaptive.level()}});
            last_fixed = fixed_errors;
            last_adaptive = adaptive.errors();
        }
        const double rate = static_cast<double>(adaptive.errors()) / samples;
        const double bound = (std::max(alpha, 1 - alpha) + gamma) / (gamma * samples);
        if (adaptive.observations() != samples || std::abs(rate - alpha) > bound + 1e-12) {
            throw std::logic_error("Cumulative adaptive error outside the feedback bound");
        }
        scenarios.push_back({{"name", name}, {"samples", samples}, {"fixed_errors", fixed_errors},
                             {"adaptive_errors", adaptive.errors()}, {"final_level", adaptive.level()},
                             {"fixed_coverage", 1 - static_cast<double>(fixed_errors) / samples},
                             {"adaptive_coverage", 1 - rate}, {"windows", std::move(windows)}});
    }
    return {{"seed", seed}, {"alpha", alpha}, {"gamma", gamma},
            {"calibration_size", calibration.size()}, {"window_size", width},
            {"scenarios", std::move(scenarios)}};
}

} // namespace swarmos
