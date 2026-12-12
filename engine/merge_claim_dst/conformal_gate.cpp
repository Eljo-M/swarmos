// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/conformal_gate.hpp"

#include <algorithm>
#include <array>
#include <charconv>
#include <cmath>
#include <limits>
#include <nlohmann/json.hpp>
#include <stdexcept>
#include <utility>

namespace swarmos {
namespace {
using Json = nlohmann::json;

void validate_score(double value) {
    if (!(value >= 0 && value <= 1)) {
        throw std::invalid_argument("Expected a finite score between zero and one");
    }
}

double number(const Json& value) {
    if (!value.is_number()) throw std::invalid_argument("Expected a JSON number");
    return value.get<double>();
}
} // namespace

std::size_t ConformalGate::rank_for(std::size_t n, double alpha) {
    if (n == 0 || n > max_calibration || !(alpha > 0 && alpha < 1)) {
        throw std::invalid_argument("Invalid calibration size or error probability");
    }
    // For m = n + 1, ceil(m * (1 - alpha)) = m - floor(m * alpha).
    // Fixed shortest formatting yields 0.<digits> even for subnormals.
    // Multiply from right to left, retaining only the carry at each step.
    // The carry is always below m. No product exceeds 10*m - 1 and no
    // subtraction, product or division of floating-point values is needed.
    static_assert(std::numeric_limits<double>::is_iec559 && sizeof(double) == 8);
    std::array<char, 352> decimal;
    auto begin = decimal.data();
    const auto [end, ec] = std::to_chars(begin, begin + decimal.size(), alpha,
                                         std::chars_format::fixed);
    if (ec != std::errc{} || end - begin < 3 || begin[0] != '0' || begin[1] != '.') {
        throw std::runtime_error("Cannot encode error probability");
    }
    const auto m = n + 1;
    std::size_t carry = 0;
    for (auto cursor = end; cursor > begin + 2;) {
        const auto digit = static_cast<std::size_t>(*--cursor - '0');
        carry = (digit * m + carry) / 10;
    }
    return m - carry;
}

ConformalGate::ConformalGate(std::vector<double> calibration, double alpha)
    : rank_(rank_for(calibration.size(), alpha)) {
    // Validate every input even when the threshold is infinite.
    for (auto value : calibration) validate_score(value);
    if (rank_ > calibration.size()) return;
    const auto selected = calibration.begin() + static_cast<std::ptrdiff_t>(rank_ - 1);
    std::nth_element(calibration.begin(), selected, calibration.end());
    // Make the output stable under permutations of positive and negative zero.
    threshold_ = *selected == 0.0 ? 0.0 : *selected;
}

bool ConformalGate::accepts(double score) const {
    validate_score(score);
    return threshold_ && score > *threshold_;
}

ConformalDecision ConformalGate::evaluate(double score) const {
    return {rank_, threshold_, accepts(score)};
}

namespace {
// Fixed shortest binary64 encodings below one have at most 324 fractional
// digits. Keep the significand reversed, including a possible integer 1.
struct Decimal {
    std::array<char, 352> digits;
    std::size_t length;
    std::size_t scale;

    explicit Decimal(double value) {
        const auto begin = digits.data();
        const auto [end, ec] = std::to_chars(begin, begin + digits.size(), value,
                                             std::chars_format::fixed);
        if (ec != std::errc{}) throw std::runtime_error("Cannot encode ACI parameter");
        if (value == 1) {
            digits[0] = 1;
            length = 1;
            scale = 0;
            return;
        }
        scale = static_cast<std::size_t>(end - begin - 2);
        std::reverse(begin + 2, end);
        for (std::size_t i = 0; i < scale; ++i) digits[i] = digits[i + 2] - '0';
        length = scale;
        while (length && !digits[length - 1]) --length;
    }
};

struct Position {
    double display;
    std::size_t rank;
};

// Compute alpha + N*alpha*gamma - E*gamma in decimal integer units.
// Split each counter at 10^9. Even 352 overlapping digit products of
// magnitude 81 times the low limb are safely within signed 64 bits.
Position position(std::size_t m, double target, double gain, std::uint64_t n, std::uint64_t e) {
    const Decimal a(target), g(gain);
    const auto scale = a.scale + g.scale;
    const auto top = scale + 18; // Up to 16 integer digits at the counter cap.
    std::array<std::int64_t, 728> digits;
    std::fill_n(digits.begin(), top + 1, 0);
    auto accumulate = [&](std::size_t k, int coefficient, std::uint64_t count) {
        constexpr std::int64_t split = 1000000000;
        const auto t = static_cast<std::int64_t>(count);
        digits[k] += coefficient * (t % split);
        digits[k + 9] += coefficient * (t / split);
    };
    for (std::size_t j = 0; j < g.length; ++j)
        accumulate(j + a.scale, -g.digits[j], e);
    for (std::size_t i = 0; i < a.length; ++i) {
        digits[i + g.scale] += a.digits[i];
        for (std::size_t j = 0; j < g.length; ++j)
            accumulate(i + j, a.digits[i] * g.digits[j], n);
    }
    auto normalize = [&] {
        for (std::size_t i = 0; i < top; ++i) {
            const auto remainder = (digits[i] % 10 + 10) % 10;
            digits[i + 1] += (digits[i] - remainder) / 10;
            digits[i] = remainder;
        }
    };
    normalize();
    const bool negative = digits[top] < 0;
    if (negative) {
        for (std::size_t i = 0; i <= top; ++i) digits[i] = -digits[i];
        normalize();
    }
    auto high = top;
    while (high > scale && !digits[high]) --high;
    std::size_t rank = m;
    if (!negative && (high > scale || digits[scale])) {
        rank = 0;
    } else if (!negative) {
        std::size_t carry = 0;
        for (std::size_t i = 0; i < scale; ++i)
            carry = (m * static_cast<std::size_t>(digits[i]) + carry) / 10;
        rank -= carry;
    }
    // Round once for reporting. Never feed this approximation into a rank.
    std::array<char, 732> text;
    char* out = text.data();
    for (std::size_t i = high + 1; i > 0; --i) {
        if (i == scale) *out++ = '.';
        *out++ = static_cast<char>('0' + digits[i - 1]);
    }
    double display = 0;
    const auto [end, ec] = std::from_chars(text.data(), out, display, std::chars_format::fixed);
    // A product of subnormal inputs may round to zero.
    if (end != out || (ec != std::errc{} && ec != std::errc::result_out_of_range))
        throw std::runtime_error("Cannot display ACI level");
    return {negative ? -display : display, rank};
}
} // namespace

AdaptiveConformalGate::AdaptiveConformalGate(std::vector<double> calibration,
                                             double alpha, double gamma,
                                             std::uint64_t observations, std::uint64_t errors)
    : sorted_(std::move(calibration)), alpha_(alpha), gamma_(gamma),
      observations_(observations), errors_(errors) {
    if (sorted_.empty() || sorted_.size() > ConformalGate::max_calibration ||
        !(alpha > 0 && alpha < 1) || !(gamma > 0 && gamma <= 1)) {
        throw std::invalid_argument("Expected nonempty calibration, 0 < alpha < 1 and 0 < gamma <= 1");
    }
    if (observations > max_observations || errors > observations) {
        throw std::invalid_argument("Invalid adaptive stream counts");
    }
    // The state can overshoot either endpoint by at most one update. Allow
    // for rounding at the endpoint when restoring a binary64 checkpoint.
    const auto initial = position(sorted_.size()+1, alpha, gamma, observations, errors);
    level_ = initial.display;
    rank_ = initial.rank;
    const auto a = level_;
    constexpr double slack = 4 * std::numeric_limits<double>::epsilon();
    if (!std::isfinite(a) || a < -gamma * (1 - alpha) - slack || a > 1 + gamma * alpha + slack) {
        throw std::invalid_argument("Adaptive stream level outside the feedback envelope");
    }
    for (double& score : sorted_) {
        validate_score(score);
        if (score == 0) score = 0.0;
    }
    std::sort(sorted_.begin(), sorted_.end());
}

ConformalDecision AdaptiveConformalGate::evaluate(double score) const {
    validate_score(score);
    const auto rank = rank_;
    if (rank == 0) return {0, std::nullopt, true};
    if (rank > sorted_.size()) return {rank, std::nullopt, false};
    const auto threshold = sorted_[rank - 1];
    return {rank, threshold, score > threshold};
}

ConformalDecision AdaptiveConformalGate::step(double unsupported_score) {
    if (observations_ >= max_observations) {
        throw std::overflow_error("Adaptive stream exceeds exact binary64 counter range");
    }
    const auto decision = evaluate(unsupported_score);
    const auto next = position(sorted_.size()+1, alpha_, gamma_, observations_+1,
                               errors_ + static_cast<std::uint64_t>(decision.accepted));
    level_ = next.display;
    rank_ = next.rank;
    ++observations_;
    errors_ += static_cast<std::uint64_t>(decision.accepted);
    return decision;
}

Json evaluate_conformal(const Json& request) {
    if (!request.is_object() || request.size() != 3 || !request.contains("alpha") ||
        !request.contains("calibration") || !request.contains("score")) {
        throw std::invalid_argument("Unexpected calibration request shape");
    }
    const auto alpha = number(request.at("alpha"));
    const auto score = number(request.at("score"));
    const auto& input = request.at("calibration");
    if (!input.is_array() || input.empty() || input.size() > ConformalGate::max_calibration) {
        throw std::invalid_argument("Invalid calibration array");
    }
    std::vector<double> calibration;
    calibration.reserve(input.size());
    for (const auto& item : input) calibration.push_back(number(item));
    const auto decision = ConformalGate(std::move(calibration), alpha).evaluate(score);
    return Json{{"rank", decision.rank},
                {"threshold", decision.threshold ? Json(*decision.threshold) : Json(nullptr)},
                {"accepted", decision.accepted}};
}

} // namespace swarmos
