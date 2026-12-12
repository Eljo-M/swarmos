// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#include "merge_claim_dst/conformal_gate.hpp"

#include <algorithm>
#include <array>
#include <charconv>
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
