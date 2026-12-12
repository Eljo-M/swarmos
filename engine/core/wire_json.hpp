// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once

#include <nlohmann/json_fwd.hpp>
#include <string>
#include <string_view>

namespace swarmos {
// Both entry points require one UTF-8 JSON object, unique decoded keys,
// no BOM, and the byte limit declared by the wire protocol. The decoder
// rejects values beyond the native numeric range.
[[nodiscard]] nlohmann::json parse_wire_object(std::string_view source);

// Tool argument identity uses sorted UTF-8 keys, compact string escaping,
// exact integer spelling and exact decimal normalization. Integer and
// floating literals remain distinct for language-sensitive tools.
[[nodiscard]] std::string canonical_arguments(std::string_view source);
} // namespace swarmos
