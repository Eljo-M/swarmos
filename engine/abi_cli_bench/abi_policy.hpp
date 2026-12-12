// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>
#pragma once
#include "swarmos_abi.h"
#include <nlohmann/json_fwd.hpp>

namespace swarmos {
[[nodiscard]] nlohmann::json evaluate_ifc(const nlohmann::json& request);

// The host owns admission of executable paths. This routine validates the
// wire format, applies process isolation and releases only status and digest.
[[nodiscard]] swarmos_status evaluate_exec(const nlohmann::json& request,
                                           nlohmann::json& response);
} // namespace swarmos
