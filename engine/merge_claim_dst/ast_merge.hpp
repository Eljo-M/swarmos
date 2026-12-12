// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <nlohmann/json_fwd.hpp>
#include <optional>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace swarmos {

struct MergeVariant {
    std::string id;
    std::string source;
};

struct MergeConflict {
    std::string symbol;
    std::string reason;
    std::vector<std::string> variants;
    bool operator==(const MergeConflict&) const = default;
};

struct MergeResult {
    std::optional<std::string> merged;
    std::vector<MergeConflict> conflicts;
    bool operator==(const MergeResult&) const = default;
};

// Every variant is a complete revision against one common base. Structural
// overlap is a successful decision with no merged source. Malformed inputs
// throw invalid_argument and resource exhaustion throws length_error.
// Compilers and tests must still validate type, linkage and runtime behavior.
[[nodiscard]] MergeResult merge_ast(std::string_view language, std::string_view base,
                                    std::span<const MergeVariant> variants);
[[nodiscard]] nlohmann::json evaluate_merge(const nlohmann::json& request);

} // namespace swarmos
