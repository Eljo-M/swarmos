// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

//go:build !windows

package focus

import (
	"context"
	"errors"
)

// Start is unavailable outside Windows.
func Start(context.Context, string, func(string, any) error) (*Bridge, error) {
	return nil, errors.New("focus: Windows required")
}
