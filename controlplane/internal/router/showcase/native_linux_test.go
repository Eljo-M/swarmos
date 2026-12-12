//go:build cgo && !nocgo

// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package showcase

import "testing"

func TestNativeShowcase(t *testing.T) {
	testShowcase(t, false)
}
