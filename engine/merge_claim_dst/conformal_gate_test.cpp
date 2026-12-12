// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#undef NDEBUG
#include <cassert>

#include "merge_claim_dst/conformal_gate.hpp"

#include <algorithm>
#include <array>
#include <cmath>
#include <limits>
#include <nlohmann/json.hpp>
#include <random>
#include <stdexcept>
#include <thread>

namespace {
using namespace swarmos;
using Json = nlohmann::json;

template<class Action>
void invalid(Action action) {
    try {
        action();
        assert(false);
    } catch (const std::invalid_argument&) {
    }
}

void exact_rank() {
    constexpr auto limit = ConformalGate::max_calibration;
    constexpr auto rank = ConformalGate::rank_for;
    assert(rank(9, 0.7) == 3);
    assert(rank(9, std::nextafter(0.7, 0.0)) == 4);
    assert(rank(9, std::nextafter(0.7, 1.0)) == 3);
    assert(rank(99, 0.1) == 90);
    assert(rank(999999, 0.000001) == 999999);
    assert(rank(999999, 0.999999) == 1);
    assert(rank(limit, std::numeric_limits<double>::denorm_min()) == limit + 1);
    assert(rank(limit, std::numeric_limits<double>::min()) == limit + 1);
    assert(rank(limit, std::nextafter(1.0, 0.0)) == 1);
    std::mt19937 random(31337);
    for (unsigned numerator = 1; numerator < 10000; ++numerator) {
        const auto alpha = numerator / 10000.0;
        for (std::size_t n : {std::size_t{9}, std::size_t{9999}, limit,
                              std::size_t{1 + random() % limit}}) {
            auto expected = n + 1 - (std::uint64_t(n + 1) * numerator) / 10000;
            assert(rank(n, alpha) == expected);
        }
    }
}

void boundaries() {
    ConformalGate tie({0.75, 0.5, 0.25}, 0.25);
    assert((tie.evaluate(0.75) == ConformalDecision{3, 0.75, false}));
    assert(tie.accepts(std::nextafter(0.75, 1.0)));
    ConformalGate low({0.0, -0.0, 0.5}, 0.75);
    assert(low.threshold() == 0.0 && !std::signbit(*low.threshold()));
    assert(low.accepts(std::numeric_limits<double>::denorm_min()));
    assert(!low.accepts(-0.0));
    ConformalGate abstain({0.0, 0.0, 0.0}, 0.01);
    assert((abstain.evaluate(1) == ConformalDecision{4, std::nullopt, false}));
    ConformalGate saturated(std::vector<double>(ConformalGate::max_calibration, 1.0), 0.95);
    assert(saturated.threshold() == 1 && !saturated.accepts(1));
}

void leave_one_out(const std::vector<double>& population, bool distinct) {
    const auto m = population.size();
    for (unsigned a = 1; a < 20; ++a) {
        std::size_t accepted = 0;
        for (std::size_t hold = 0; hold < m; ++hold) {
            auto training = population;
            training.erase(training.begin() + static_cast<std::ptrdiff_t>(hold));
            const auto gate = ConformalGate(std::move(training), a / 20.0);
            accepted += gate.accepts(population[hold]);
        }
        // The choice of the held-out example is uniform under exchangeability.
        // Ties may only reduce the count relative to a fully distinct sample.
        assert(accepted <= (m * a) / 20);
        if (distinct) assert(accepted == (m * a) / 20);
    }
}

void marginal_bound() {
    for (unsigned m = 2; m <= 12; ++m) {
        std::vector<double> distinct;
        for (unsigned i = 0; i < m; ++i) distinct.push_back(double(i) / m);
        leave_one_out(distinct, true);
        // All multiplicities on a three-level score grid, including all ties.
        for (unsigned zero = 0; zero <= m; ++zero) {
            for (unsigned half = 0; half <= m - zero; ++half) {
                std::vector<double> ties(zero, 0);
                ties.insert(ties.end(), half, 0.5);
                ties.resize(m, 1);
                leave_one_out(ties, false);
            }
        }
    }
}

void reproducibility() {
    std::mt19937 random(409);
    std::vector<double> training;
    for (unsigned i = 0; i < 512; ++i) training.push_back((random() % 101) / 100.0);
    auto reference = training;
    std::sort(reference.begin(), reference.end());
    const auto gate = ConformalGate(training, 0.053);
    assert(gate.threshold() == reference[gate.rank() - 1]);
    for (unsigned i = 0; i < 256; ++i) {
        std::shuffle(training.begin(), training.end(), random);
        const auto other = ConformalGate(training, 0.053);
        assert(other.evaluate(0.95) == gate.evaluate(0.95));
    }
    std::vector<std::jthread> readers;
    for (unsigned i = 0; i < 4; ++i) {
        readers.emplace_back([&] {
            for (unsigned j = 0; j <= 10000; ++j) {
                const auto score = j / 10000.0;
                assert(gate.accepts(score) == (score > reference[gate.rank() - 1]));
            }
        });
    }
}

void reject_invalid() {
    const auto infinity = std::numeric_limits<double>::infinity();
    const auto nan = std::numeric_limits<double>::quiet_NaN();
    invalid([] { (void)ConformalGate({}, 0.5); });
    invalid([] { (void)ConformalGate::rank_for(ConformalGate::max_calibration + 1, 0.5); });
    for (double alpha : {0.0, -0.0, 1.0, 2.0, -1.0, infinity, -infinity, nan}) {
        invalid([&] { (void)ConformalGate({0}, alpha); });
    }
    const auto gate = ConformalGate({1}, 0.1);
    for (double bad : {-1.0, std::nextafter(1.0, infinity), infinity, -infinity, nan}) {
        invalid([&] { (void)ConformalGate({0, bad}, 0.1); });
        invalid([&] { (void)gate.evaluate(bad); });
    }
}

void wire_format() {
    const Json request{{"alpha", 0.7}, {"score", 0.35},
                       {"calibration", {0.7, 0.2, 0.5, 0.3, 0.9, 0.4, 0.8, 0.1, 0.6}}};
    assert((evaluate_conformal(request) == Json{{"rank", 3}, {"threshold", 0.3}, {"accepted", true}}));
    const Json small{{"alpha", 0.1}, {"score", 1}, {"calibration", {0}}};
    assert((evaluate_conformal(small) == Json{{"rank", 2}, {"threshold", nullptr}, {"accepted", false}}));
    for (const auto& field : {"alpha", "calibration", "score"}) {
        auto missing = request;
        missing.erase(field);
        invalid([&] { (void)evaluate_conformal(missing); });
        for (const auto& bad : Json::array({true, nullptr, "0.1", Json::object(), Json::array()})) {
            auto changed = request;
            changed[field] = bad;
            invalid([&] { (void)evaluate_conformal(changed); });
        }
    }
    auto nested = request;
    nested["calibration"][0] = false;
    invalid([&] { (void)evaluate_conformal(nested); });
    auto extra = request;
    extra["threshold"] = 0;
    invalid([&] { (void)evaluate_conformal(extra); });
}
} // namespace

int main() {
    exact_rank();
    boundaries();
    marginal_bound();
    reproducibility();
    reject_invalid();
    wire_format();
}
