// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "aci_workload.hpp"

#include <algorithm>
#include <array>
#include <limits>

namespace {
using namespace swarmos;

template<class F>
void reject(F action) {
    try {
        action();
        assert(false);
    } catch (const std::invalid_argument&) {
    }
}

void extended_quantiles() {
    AdaptiveConformalGate gate({0.25, 0.50, 0.75}, 0.25, 1.0);
    assert((gate.evaluate(0.75) == ConformalDecision{3, 0.75, false}));
    assert((gate.step(1.0) == ConformalDecision{3, 0.75, true}));
    assert(gate.level() == -0.5);
    for (double level : {-0.5, -0.25, 0.0}) {
        assert(gate.level() == level);
        assert((gate.step(1.0) == ConformalDecision{4, std::nullopt, false}));
    }
    assert(gate.level() == 0.25 && gate.errors() == 1 && gate.observations() == 4);
    AdaptiveConformalGate high({1.0}, 0.75, 1.0);
    assert(!high.step(1.0).accepted && high.level() == 1.5);
    for (double level : {1.5, 1.25, 1.0}) {
        assert(high.level() == level);
        assert((high.step(0.0) == ConformalDecision{0, std::nullopt, true}));
    }
    assert(high.level() == 0.75 && high.errors() == 3 && high.observations() == 4);
    AdaptiveConformalGate zero({-0.0, 1.0, 0.0}, 0.75, 0.2);
    const auto decision = zero.evaluate(0);
    assert(decision.threshold == 0 && !std::signbit(*decision.threshold) && !decision.accepted);
}

void exhaustive_quantiles() {
    // Exact integer recurrence in units of 1/64. Every length-eight binary
    // score sequence, seven target probabilities and four step sizes.
    const std::vector<double> data{0.5, 0.25, 0.75, 0.125, 0.375, 0.875, 0.625};
    for (int p = 1; p < 8; ++p) {
        for (int g : {1, 2, 4, 8}) {
            for (unsigned bits = 0; bits < 256; ++bits) {
                AdaptiveConformalGate model(data, p / 8.0, g / 8.0);
                int level = 8 * p;
                unsigned errors = 0;
                for (unsigned i = 0; i < 8; ++i) {
                    const double score = (bits >> i) & 1;
                    const unsigned rank = 8 - std::clamp(level, 0, 64) / 8;
                    const bool accepted = rank == 0 || (rank < 8 && score > rank / 8.0);
                    const auto preview = model.evaluate(score);
                    assert(model.level() == level / 64.0 && model.observations() == i);
                    assert(preview.rank == rank && preview.accepted == accepted);
                    if (rank == 0 || rank == 8) assert(!preview.threshold);
                    else assert(preview.threshold == rank / 8.0);
                    assert(model.step(score) == preview);
                    errors += accepted;
                    level += g * (p - 8 * static_cast<int>(accepted));
                    assert(model.errors() == errors && model.observations() == i + 1);
                    assert(model.level() == level / 64.0);
                    assert(level >= -8 * g && level <= 64 + 8 * g);
                }
            }
        }
    }
}

void resume_and_replay() {
    const std::vector<double> calibration{0.1, 0.3, 0.5, 0.9, 0.7};
    AdaptiveConformalGate stream(calibration, 0.1, 0.02);
    std::mt19937 rng(2026);
    for (unsigned cycle = 0; cycle < 100; ++cycle) {
        AdaptiveConformalGate resumed(calibration, stream.alpha(), stream.gamma(),
                                     stream.observations(), stream.errors());
        for (unsigned i = 0; i < 128; ++i) {
            const auto score = (rng() % 11) / 10.0;
            const auto level = stream.level();
            if (level > 0 && level < 1) {
                assert(stream.evaluate(score) == ConformalGate(calibration, level).evaluate(score));
            }
            assert(stream.step(score) == resumed.step(score));
            assert(stream.level() == resumed.level() && stream.errors() == resumed.errors());
            assert(stream.observations() == resumed.observations());
        }
    }
}

void decimal_boundaries() {
    std::vector<double> data(1999);
    for (std::size_t i = 0; i < data.size(); ++i) data[i] = (i+1) / 2000.0;
    // One erroneous rank changes the next feedback bit and the whole stream.
    for (int basis : {9, 10}) {
        int errors = 0;
        AdaptiveConformalGate gate(data, basis / 100.0, 0.02);
        for (int n = 0; n < 10000; ++n) {
            const int units = 100 * basis + 2 * (basis * n - 100 * errors);
            const auto rank = static_cast<std::size_t>(2000 - std::clamp(units, 0, 10000) / 5);
            const auto score = (n % 5 == 4) ? 1.0 : (rank + 0.5) / 2001.0;
            const auto d = gate.step(score);
            assert(d.rank == rank);
            assert(d.accepted == (rank == 0 || (rank <= data.size() && score > data[rank - 1])));
            errors += d.accepted;
        }
    }
    assert(AdaptiveConformalGate(data, 0.09, 0.02, 5, 0).evaluate(0.5).rank == 1802);
    assert(AdaptiveConformalGate(data, 0.1, 0.02, 4, 4).evaluate(0.5).rank == 1944);
    const auto tiny = std::numeric_limits<double>::denorm_min();
    AdaptiveConformalGate subnormal(data, tiny, tiny);
    assert(subnormal.step(1).rank == 2000 && subnormal.level() == tiny);
    // The small decrement from 0.5 is invisible in the displayed double.
    AdaptiveConformalGate edge({0.25}, 0.5, tiny, 1, 1);
    assert(edge.level() == 0.5 && edge.evaluate(1).rank == 2);
}

void invalid_inputs() {
    constexpr double inf = std::numeric_limits<double>::infinity();
    constexpr double nan = std::numeric_limits<double>::quiet_NaN();
    using Gate = AdaptiveConformalGate;
    reject([] { (void)Gate({}, 0.1, 0.1); });
    reject([] { (void)Gate(std::vector<double>(ConformalGate::max_calibration + 1), 0.1, 0.1); });
    reject([] { (void)Gate({0}, 0.5, 0.5, 1, 2); });
    reject([] { (void)Gate({0}, 0.5, 0.5, 100, 0); });
    reject([] { (void)Gate({0}, 0.5, 0.5, 100, 100); });
    reject([] { (void)Gate({0}, 0.5, 0.5, Gate::max_observations + 1, Gate::max_observations / 2); });
    for (auto bad : {-0.1, 1.1, nan, inf, -inf, 0.0, -0.0}) {
        reject([&] { (void)Gate({0.1}, bad, 0.1); });
        reject([&] { (void)Gate({0.1}, 0.1, bad); });
    }
    reject([] { (void)Gate({0.1}, 1.0, 0.1); });
    for (auto bad : {-0.1, 1.1, nan, inf, -inf}) {
        reject([&] { (void)Gate({0.1, bad}, 0.1, 0.1); });
        Gate gate({1.0}, 0.75, 1.0);
        assert(!gate.step(0.0).accepted && gate.level() > 1);
        reject([&] { (void)gate.evaluate(bad); });
        reject([&] { (void)gate.step(bad); });
        assert(gate.observations() == 1 && gate.errors() == 0);
    }
    Gate cap({0.5}, 0.5, 0.5, Gate::max_observations - 1, Gate::max_observations / 2 - 1);
    assert(cap.step(1.0).accepted && cap.level() == cap.alpha());
    try {
        (void)cap.step(0.0);
        assert(false);
    } catch (const std::overflow_error&) {
        assert(cap.observations() == Gate::max_observations && cap.level() == cap.alpha());
    }
}

void verify_experiment() {
    const auto report = aci_workload(42);
    assert(report == aci_workload(42));
    assert(report.at("scenarios").size() == 4);
    const auto width = report.at("window_size").get<unsigned>();
    for (const auto& scenario : report.at("scenarios")) {
        std::uint64_t fixed = 0, adaptive = 0, n = 0;
        for (const auto& window : scenario.at("windows")) {
            fixed += window.at("fixed_errors").get<unsigned>();
            adaptive += window.at("adaptive_errors").get<unsigned>();
            n += width;
            assert(window.at("end") == n);
            assert(std::abs(window.at("level").get<double>() -
                            (0.1 + 0.02 * (0.1 * n - adaptive))) < 1e-12);
        }
        assert(scenario.at("samples") == n && scenario.at("fixed_errors") == fixed);
        assert(scenario.at("adaptive_errors") == adaptive);
        if (scenario.at("name") == "abrupt" || scenario.at("name") == "gradual") {
            assert(adaptive < fixed);
        }
    }
}
} // namespace

int main() {
    extended_quantiles();
    exhaustive_quantiles();
    resume_and_replay();
    decimal_boundaries();
    invalid_inputs();
    verify_experiment();
}
