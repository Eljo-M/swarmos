// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package focus

import (
	"context"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
)

// Start launches only the explicitly selected Windows executable. The host
// never passes a shell command, environment credentials or network input.
func Start(ctx context.Context, path string, emit func(string, any) error) (*Bridge, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	exe, err := filepath.Abs(path)
	if err != nil || len(filepath.VolumeName(exe)) != 2 || !strings.EqualFold(filepath.Ext(exe), ".exe") || strings.Contains(exe[2:], ":") || emit == nil {
		return nil, errors.New("focus: expected a local executable and event sink")
	}
	cmd := exec.Command(exe)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true}
	cmd.Stderr = os.Stderr
	cmd.Env = []string{"SystemRoot=" + os.Getenv("SystemRoot")}
	// The session-local event carries only a one-way transition to stopped.
	if id := os.Getenv("SWARMOS_STOP_ID"); len(id) == 32 && strings.Trim(id, "0123456789abcdef") == "" {
		cmd.Env = append(cmd.Env, "SWARMOS_STOP_ID="+id)
	}
	in, err := cmd.StdinPipe()
	if err != nil {
		return nil, err
	}
	out, err := cmd.StdoutPipe()
	if err != nil {
		in.Close()
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		in.Close()
		out.Close()
		return nil, err
	}
	return connect(ctx, in, out, func() { _ = cmd.Process.Kill() }, cmd.Wait, emit), nil
}
