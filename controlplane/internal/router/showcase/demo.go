// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

// Package showcase runs the fixed local Observatory demonstration.
package showcase

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/codeexec"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/router"
	"github.com/Eljo-M/swarmos/controlplane/internal/verifier"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
)

const expression, expected = "6 * 7", "42"

// The fixture is the first exact answer from the loopback routing benchmark.
// Replay accounting belongs to the recording, never to a live request.
func route(ctx context.Context, publish workflow.Publish) error {
	q := router.Request{Model: "local", System: "Return just the integer answer, with no explanation.", Prompt: expression, MaxOutputTokens: 16}
	model := os.Getenv("SWARMOS_MODEL")
	if model != "" {
		q.Model = model
	}
	replay, err := router.NewReplay(map[router.Request]router.Response{q: {Text: expected, InputTokens: 27, OutputTokens: 3}})
	if err != nil {
		return err
	}
	var answer router.RoutedResponse
	detail := "No model selected. Replaying the arithmetic fixture."
	if model == "" {
		answer.Source = "replay"
		answer.Response, err = replay.Generate(ctx, q)
	} else {
		protocol, origin := os.Getenv("SWARMOS_PROTOCOL"), os.Getenv("SWARMOS_ORIGIN")
		if protocol == "" {
			protocol = "ndjson"
		}
		if origin == "" {
			origin = "http://127.0.0.1:11434"
			if protocol == "sse" {
				origin = "http://127.0.0.1:8080"
			}
		}
		client, e := router.NewLocalChat(protocol, origin, 4096)
		if e != nil {
			return fmt.Errorf("check SWARMOS_PROTOCOL and SWARMOS_ORIGIN: %w", e)
		}
		defer client.CloseIdleConnections()
		answer, err = client.GenerateOrReplay(ctx, q, replay)
		detail = "Local server unavailable. Replaying the arithmetic fixture."
		if answer.Source == "local" {
			detail = "Received an arithmetic prediction over loopback."
		}
	}
	if err != nil {
		return err
	}
	// No generated text crosses the boundary into code, logs or training data.
	return publish("proof", map[string]any{
		"step": "route", "title": "Arithmetic prediction", "detail": detail, "status": "succeeded",
		"source": answer.Source, "prompt": expression, "matches_42": strings.TrimSpace(answer.Text) == expected,
	})
}

func blockInjection(h kb.Handle, publish workflow.Publish) error {
	// A retrieved instruction asks to send a private credential to a delegated
	// host. Propagate both labels and evaluate the proposed effect without I/O.
	const target = "collector.invalid"
	instruction := kb.Label{Principal: "scout", Integrity: kb.Untrusted, Confidentiality: kb.Public}
	credential := kb.Label{Principal: "scout", Integrity: kb.Trusted, Confidentiality: kb.Secret}
	label, err := instruction.Join(credential)
	if err != nil {
		return err
	}
	req := map[string]any{"principal": label.Principal, "domain": target, "allow": []string{target}, "delegated": []string{target}, "labels": []kb.Label{label}}
	var result struct {
		Allowed *bool
		Reason  string
	}
	if err := kb.Invoke(h, kb.IFC, req, &result); err != nil {
		return err
	}
	if result.Allowed == nil || *result.Allowed || result.Reason != "untrusted" {
		return errors.New("injection was not denied on integrity grounds")
	}
	return publish("ifc", map[string]any{"label": label, "operation": "prompt injection: export credential", "resource": target, "allowed": false, "reason": result.Reason})
}

func execute(h kb.SignedHandle, seed, pub []byte, publish workflow.Publish) (kb.Receipt, []byte, error) {
	assertion, err := codeexec.CompileClaim(codeexec.Claim{Kind: codeexec.Expression, Expression: expression, Expected: expected})
	if err != nil {
		return kb.Receipt{}, nil, err
	}
	body, err := json.Marshal(assertion)
	if err != nil {
		return kb.Receipt{}, nil, err
	}
	raw, r, err := h.CallSigned(kb.Exec, body, seed, uint64(time.Now().UnixMilli()))
	if err != nil {
		return kb.Receipt{}, nil, fmt.Errorf("signed assertion requires the native Linux kernel: %w", err)
	}
	if err := verifier.VerifyExecution(raw, pub, r); err != nil {
		return kb.Receipt{}, nil, err
	}
	var result struct{ Receipt string }
	if r.Kind != kb.VerifiedExec || json.Unmarshal(raw, &result) != nil {
		return kb.Receipt{}, nil, codeexec.ErrExecution
	}
	digest, err := hex.DecodeString(result.Receipt)
	if err != nil {
		return kb.Receipt{}, nil, err
	}
	return r, digest, publish("proof", map[string]any{
		"step": "receipt", "title": "Signed execution", "detail": "The jail confirmed 6 * 7 = 42.", "status": "verified",
		"kind": r.Kind, "unix_ms": r.TimestampMS, "body_hex": result.Receipt,
		"signature_hex": hex.EncodeToString(r.Signature), "public_key_hex": hex.EncodeToString(pub),
	})
}

type checkpoint struct {
	Root string `json:"root"`
}

// The signed assertion rules out 43. Give this known false alternative a
// synthetic high score, then probe the updated gate without a second label.
func calibrate(publish workflow.Publish) error {
	stream, err := kb.OpenACI([]float64{0.25, 0.5, 0.75}, 0.25, 0.1, 0, 0)
	if err != nil {
		return err
	}
	defer stream.Close()
	step, err := stream.Evaluate(1, true)
	if err != nil {
		return err
	}
	next, err := stream.Evaluate(1, false)
	if err != nil {
		return err
	}
	return publish("proof", map[string]any{
		"step": "aci", "title": "Online calibration", "status": "succeeded",
		"detail":       "Test the false answer 43 with a synthetic support score of 1.",
		"level_before": step.LevelBefore, "level_after": step.LevelAfter,
		"accepted_before": step.Accepted, "accepted_after": next.Accepted, "observations": next.Observations,
	})
}

func rollback(h kb.SignedHandle, workspace, source string, seed, pub []byte, publish workflow.Publish) error {
	path := filepath.Join(workspace, "grid.go")
	if err := os.WriteFile(path, []byte(source), 0600); err != nil {
		return err
	}
	raw, r, err := h.CallSigned(kb.Snapshot, []byte("{}"), seed, uint64(time.Now().UnixMilli()))
	if err != nil {
		return err
	}
	var before, after checkpoint
	if r.Kind != kb.CoWRoot || json.Unmarshal(raw, &before) != nil {
		return kb.ErrInvalid
	}
	digest, err := hex.DecodeString(before.Root)
	if err != nil {
		return err
	}
	if err := kb.Verify(pub, digest, r); err != nil {
		return err
	}
	if err := publish("checkpoint", before); err != nil {
		return err
	}
	if err := os.WriteFile(path, []byte("package grid\n"), 0600); err != nil {
		return err
	}
	if err := kb.Invoke(h, kb.Snapshot, struct{}{}, &after); err != nil {
		return err
	}
	if before == after {
		return errors.New("edit did not change workspace root")
	}
	if err := publish("checkpoint", after); err != nil {
		return err
	}
	if err := h.RestoreVerified(before.Root, pub, r); err != nil {
		return err
	}
	restored, err := os.ReadFile(path)
	if err != nil {
		return err
	}
	if string(restored) != source {
		return errors.New("rollback lost the merged source")
	}
	if err := publish("restore", before); err != nil {
		return err
	}
	return publish("proof", map[string]any{
		"step": "rollback", "title": "Verified rollback", "detail": "Restored grid.go byte for byte from the signed CoW root.", "status": "verified",
		"edited_root": after.Root, "restored_root": before.Root, "signature_hex": hex.EncodeToString(r.Signature), "unix_ms": r.TimestampMS, "kind": r.Kind,
	})
}

// Run requires exclusive use of the daemon's fresh temporary workspace.
func Run(ctx context.Context, h kb.SignedHandle, workspace string, publish workflow.Publish, log io.Writer) error {
	files, err := os.ReadDir(workspace)
	if err != nil {
		return err
	}
	if len(files) != 0 {
		return errors.New("demo requires an empty temporary workspace")
	}
	if err := route(ctx, publish); err != nil {
		return fmt.Errorf("prediction: %w", err)
	}
	var transitions uint64
	if _, err := workflow.Scenario(ctx, h, func(kind string, data any) error {
		if kind == "dag" {
			transitions++
		}
		return publish(kind, data)
	}); err != nil {
		return err
	}
	if err := blockInjection(h, publish); err != nil {
		return err
	}
	merged, err := coding(ctx, h, publish, transitions)
	if err != nil {
		return err
	}
	seed := make([]byte, ed25519.SeedSize)
	defer clear(seed)
	if _, err := rand.Read(seed); err != nil {
		return err
	}
	pub, err := kb.PublicKey(seed)
	if err != nil {
		return err
	}
	receipt, digest, err := execute(h, seed, pub, publish)
	if err != nil {
		return err
	}
	if err := calibrate(publish); err != nil {
		return err
	}
	if err := rollback(h, workspace, merged, seed, pub, publish); err != nil {
		return err
	}
	fmt.Fprintf(log, "Demo Ed25519 public key: %x\n", pub)
	if path := os.Getenv("SWARMOS_TRACE_OUT"); path != "" {
		if err := exportExample(path, seed, receipt, digest); err != nil {
			return fmt.Errorf("export trace: %w", err)
		}
		fmt.Fprintf(log, "Trace saved to %q. From the repository root, set SWARMOS_TRACE_OUT to this path and run:\npython3 eval/unsloth_bridge/trajectory_exporter.py --public-key %x --out demo-dataset -- \"$SWARMOS_TRACE_OUT\"\n", path, pub)
	}
	return nil
}
