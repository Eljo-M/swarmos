// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package showcase

import (
	"bytes"
	"context"
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/codeexec"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestPredictionSources(t *testing.T) {
	t.Setenv("SWARMOS_MODEL", "test")
	t.Setenv("SWARMOS_PROTOCOL", "ndjson")
	for _, tc := range []struct {
		status int
		source string
		match  bool
	}{
		{200, "local", false}, {503, "replay", true}, {400, "", false},
	} {
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path != "/api/chat" || r.Method != http.MethodPost {
				t.Error("unexpected request")
			}
			w.WriteHeader(tc.status)
			fmt.Fprintln(w, `{"message":{"content":"private-model-output"},"done":true,"prompt_eval_count":20,"eval_count":2}`)
		}))
		t.Setenv("SWARMOS_ORIGIN", server.URL)
		called := false
		err := route(context.Background(), func(kind string, v any) error {
			called = true
			data := v.(map[string]any)
			if data["source"] != tc.source || data["matches_42"] != tc.match || strings.Contains(fmt.Sprint(data), "private-model-output") {
				t.Error(data)
			}
			return nil
		})
		server.Close()
		if called != (tc.source != "") || (err != nil) != (tc.source == "") {
			t.Fatal(tc, err)
		}
	}
}

// The mirror cannot launch the jail. Test the complete event and export
// contract with a signed fixture, still using the real IFC, ACI and CoW calls.
type fixtureHandle struct {
	kb.SignedHandle
	tamper bool
}

func (h fixtureHandle) CallSigned(op kb.Operation, body, seed []byte, ts uint64) ([]byte, kb.Receipt, error) {
	if op != kb.Exec {
		return h.SignedHandle.CallSigned(op, body, seed, ts)
	}
	assertion, err := codeexec.CompileClaim(codeexec.Claim{Kind: codeexec.Expression, Expression: "6 * 7", Expected: "42"})
	want, _ := json.Marshal(assertion)
	if err != nil || !bytes.Equal(body, want) {
		return nil, kb.Receipt{}, errors.New("wrong assertion")
	}
	digest := sha256.Sum256(body)
	r, err := kb.Sign(seed, kb.VerifiedExec, ts, digest[:])
	if h.tamper {
		digest[0] ^= 1
	}
	return []byte(fmt.Sprintf(`{"exit_code":0,"receipt":"%x"}`, digest)), r, err
}

func TestShowcase(t *testing.T) {
	testShowcase(t, true)
}

func testShowcase(t *testing.T, fixture bool) {
	dir := t.TempDir()
	h, err := kb.Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	t.Setenv("SWARMOS_MODEL", "")
	path := filepath.Join(t.TempDir(), "trace.jsonl")
	t.Setenv("SWARMOS_TRACE_OUT", path)
	var log bytes.Buffer
	var steps []string
	var key, signature []byte
	var events, transitions int
	var blocked bool
	publish := func(kind string, data any) error {
		events++
		switch kind {
		case "dag":
			var d struct{ Sequence int }
			b, _ := json.Marshal(data)
			transitions++
			if json.Unmarshal(b, &d) != nil || d.Sequence != transitions {
				return errors.New("broken task sequence")
			}
		case "ifc":
			d := data.(map[string]any)
			if d["reason"] == "untrusted" && d["allowed"] == false && d["label"].(kb.Label).Confidentiality == kb.Secret {
				blocked = true
			}
		case "proof":
			d := data.(map[string]any)
			step := d["step"].(string)
			steps = append(steps, step)
			switch step {
			case "route":
				if d["source"] != "replay" || d["matches_42"] != true {
					return errors.New("wrong fixture")
				}
			case "receipt":
				key, _ = hex.DecodeString(d["public_key_hex"].(string))
				signature, _ = hex.DecodeString(d["signature_hex"].(string))
			case "aci":
				if d["accepted_before"] != true || d["accepted_after"] != false || d["observations"] != uint64(1) {
					return errors.New("incorrect update")
				}
			}
		}
		return nil
	}
	if fixture {
		h = fixtureHandle{SignedHandle: h}
	}
	if err := Run(context.Background(), h, dir, publish, &log); err != nil {
		t.Fatal(err)
	}
	if !blocked || events != 44 || transitions != 30 || strings.Join(steps, ",") != "route,merge,receipt,aci,rollback" {
		t.Fatal(blocked, events, transitions, steps)
	}
	source, err := os.ReadFile(filepath.Join(dir, "grid.go"))
	if err != nil || !bytes.Contains(source, []byte("Rows = 6")) || !bytes.Contains(source, []byte("Columns = 7")) {
		t.Fatal(err, string(source))
	}
	data, err := os.ReadFile(path)
	var row struct {
		Payload     string
		Attestation string `json:"attestation_hex"`
	}
	if err != nil || json.Unmarshal(data, &row) != nil || !strings.Contains(log.String(), hex.EncodeToString(key)) {
		t.Fatal(err, log.String())
	}
	sig, err := hex.DecodeString(row.Attestation)
	msg := append(append([]byte("SwarmOS/training/v1"), signature...), row.Payload...)
	if err != nil || !ed25519.Verify(key, msg, sig) {
		t.Fatal("bad training attestation")
	}
	if err := Run(context.Background(), h, dir, publish, io.Discard); err == nil {
		t.Fatal("accepted nonempty workspace")
	}
}

func TestChangedDigestFailsBeforePublication(t *testing.T) {
	seed := make([]byte, ed25519.SeedSize)
	pub, err := kb.PublicKey(seed)
	if err != nil {
		t.Fatal(err)
	}
	_, _, err = execute(fixtureHandle{tamper: true}, seed, pub, func(string, any) error {
		t.Fatal("published a changed digest")
		return nil
	})
	if !errors.Is(err, kb.ErrDenied) {
		t.Fatal(err)
	}
}
