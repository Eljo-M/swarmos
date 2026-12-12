//go:build cgo && !nocgo && linux

package kernelbridge

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sync"
	"testing"
)

func TestSignedJailedExecution(t *testing.T) {
	h, err := Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	seed := make([]byte, 32)
	key, err := PublicKey(seed)
	if err != nil {
		t.Fatal(err)
	}
	for code, want := range map[int]ReceiptKind{0: VerifiedExec, 42: RefutedExec, 1: 0} {
		req := fmt.Sprintf(`{"argv":["/usr/bin/python3","-I","-B","-S","-c","raise SystemExit(%d)"],"timeout_ms":5000}`, code)
		raw, r, err := h.CallSigned(Exec, []byte(req), seed, receiptTS)
		if want == 0 {
			if err != ErrDenied || raw != nil || r.Signature != nil {
				t.Fatal(r, err)
			}
			continue
		}
		var result struct {
			Code    *int `json:"exit_code"`
			Receipt string
		}
		if err != nil || r.Kind != want || json.Unmarshal(raw, &result) != nil || result.Code == nil || *result.Code != code {
			t.Fatal(string(raw), r, err)
		}
		digest, err := hex.DecodeString(result.Receipt)
		if err != nil || Verify(key, digest, r) != nil {
			t.Fatal(result, err)
		}
	}
}

func TestNativeWorkspaceOwnership(t *testing.T) {
	parent := t.TempDir()
	dir := filepath.Join(parent, "trial β")
	alias := filepath.Join(parent, "alias")
	if err := os.Mkdir(dir, 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink(dir, alias); err != nil {
		t.Fatal(err)
	}
	h, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	if _, err := Open(alias); err != ErrDenied {
		t.Fatalf("duplicate workspace via alias: %v", err)
	}
	h.Close()
	next, err := Open(alias)
	if err != nil {
		t.Fatalf("reopening closed workspace: %v", err)
	}
	defer next.Close()
	h.Close()
	if _, err := Open(dir); err != ErrDenied {
		t.Fatalf("late close released a new owner: %v", err)
	}
}

func TestNativeBuffersRemainIndependent(t *testing.T) {
	h := testHandle(t)
	const cases = 32
	outputs := make([][]byte, cases)
	var group sync.WaitGroup
	for i := range outputs {
		group.Add(1)
		go func() {
			defer group.Done()
			score := float64(i % 2)
			req, err := json.Marshal(map[string]any{
				"score": score, "alpha": .5, "calibration": []float64{.25},
			})
			if err != nil {
				t.Error(err)
				return
			}
			before := bytes.Clone(req)
			body, err := h.Call(Conformal, req)
			if err != nil || !bytes.Equal(before, req) {
				t.Errorf("request %d failed or mutated: %v", i, err)
				return
			}
			outputs[i] = body
		}()
	}
	group.Wait()
	h.Close()
	for i, out := range outputs {
		var reply struct{ Accepted *bool }
		if json.Unmarshal(out, &reply) != nil || reply.Accepted == nil || *reply.Accepted != (i%2 == 1) {
			t.Fatalf("invalid response after close at index %d: %q", i, out)
		}
		// Reusing a Go backing array for two returned responses would
		// corrupt a later iteration even if the answers were identical.
		clear(out)
	}
}

func TestNativeValidationLeavesHandleUsable(t *testing.T) {
	h := testHandle(t)
	for _, tc := range []struct {
		op   Operation
		raw  string
		want error
	}{
		{IFC, "", ErrInvalid},
		{Conformal, `{"alpha":0.25,"\u0061lpha":0.5}`, ErrInvalid},
		{Restore, `{"root":"bad"}`, ErrInvalid},
		{Exec, `{"argv":[],"timeout_ms":1}`, ErrInvalid},
		{Operation(0xffffffff), "{}", ErrUnsupported},
	} {
		if out, err := h.Call(tc.op, []byte(tc.raw)); err != tc.want || out != nil {
			t.Fatalf("operation %d: %q, %v, want %v", tc.op, out, err, tc.want)
		}
	}
	if _, err := h.Call(Snapshot, []byte("{}")); err != nil {
		t.Fatalf("handle unusable after rejected requests: %v", err)
	}
}
