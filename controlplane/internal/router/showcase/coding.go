// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package showcase

import (
	"context"
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"

	"github.com/Eljo-M/swarmos/controlplane/internal/codeexec"
	"github.com/Eljo-M/swarmos/controlplane/internal/dag"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
)

// Compile the fixed, import-free Go fixture in isolation. The test adds
// compile-time assertions for both edits and their combined result.
func compiler(checks string) func(context.Context, string) error {
	return func(ctx context.Context, source string) error {
		dir, err := os.MkdirTemp("", "swarm-grid-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(dir)
		if err := os.WriteFile(filepath.Join(dir, "grid.go"), []byte(source+checks), 0600); err != nil {
			return err
		}
		cmd := exec.CommandContext(ctx, "go", "tool", "compile", "-o", "grid.o", "grid.go")
		cmd.Dir = dir
		cmd.Env = append(cmd.Environ(), "GOENV=off", "GOWORK=off", "GOFLAGS=", "GOTOOLCHAIN=local")
		if raw, err := cmd.CombinedOutput(); err != nil {
			return fmt.Errorf("compile grid: %w: %s", err, raw)
		}
		return nil
	}
}

const gridTests = `
var _ [6]byte = [Rows]byte{}
var _ [7]byte = [Columns]byte{}
var _ [42]byte = [Cells]byte{}
`

func coding(ctx context.Context, h kb.Handle, publish workflow.Publish, offset uint64) (string, error) {
	const base = "package grid\nconst Rows = 1\nconst Columns = 1\nconst Cells = Rows * Columns\n"
	edit := func(id, from, to string) dag.Task {
		return dag.Task{ID: id, Role: dag.Coder, Run: func(context.Context, map[string][]byte) ([]byte, error) {
			return []byte(strings.Replace(base, from, to, 1)), nil
		}}
	}
	parents := []string{"rows", "columns"}
	var merged codeexec.MergeResult
	plan, err := dag.NewOrchestrator([]dag.Task{
		edit("rows", "Rows = 1", "Rows = 6"),
		edit("columns", "Columns = 1", "Columns = 7"),
		{ID: "merge", Role: dag.Resolver, DependsOn: parents, Run: func(ctx context.Context, inputs map[string][]byte) ([]byte, error) {
			req := codeexec.MergeRequest{Language: "go", Base: base}
			for _, id := range parents {
				req.Variants = append(req.Variants, codeexec.Variant{ID: id, Source: string(inputs[id])})
			}
			result, err := codeexec.Merge(ctx, h, req, codeexec.MergeGate{Compile: compiler(""), Test: compiler(gridTests)})
			merged = result
			return []byte(result.Source), err
		}},
	}, 2)
	if err != nil {
		return "", err
	}
	var failure error
	_, err = plan.Run(ctx, func(t dag.Transition) {
		if failure != nil {
			return
		}
		t.Sequence += offset
		deps := []string{}
		if t.TaskID == "merge" {
			deps = parents
		}
		failure = publish("dag", struct {
			dag.Transition
			DependsOn []string `json:"depends_on"`
		}{t, deps})
	})
	if err = errors.Join(err, failure); err != nil {
		return "", err
	}
	return merged.Source, publish("proof", map[string]any{
		"step": "merge", "title": "Go AST merge", "detail": "Two coders edited the grid. Compile-time checks passed.", "status": "succeeded",
		"source_code": merged.Source, "sha256": merged.SHA256, "attempts": merged.Attempts,
	})
}
