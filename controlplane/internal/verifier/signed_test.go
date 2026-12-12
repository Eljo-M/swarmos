// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package verifier

import (
	"bytes"
	"encoding/json"
	"fmt"
	"testing"

	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestVerifySignedClaimGraphAndOnlineGate(t *testing.T) {
	h, err := kb.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	seed := make([]byte, 32)
	key, err := kb.PublicKey(seed)
	if err != nil {
		t.Fatal(err)
	}
	s, err := kb.OpenACI([]float64{.25, .5, .75}, .25, .5, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	defer s.Close()
	signed := func(g Graph) ([]byte, kb.Receipt) {
		t.Helper()
		b, err := json.MarshalIndent(wireGraph(g), "", "  ")
		if err != nil {
			t.Fatal(err)
		}
		_, r, err := h.CallSigned(kb.Claims, b, seed, 1730000000000)
		if err != nil || r.Kind != kb.ClaimDAG {
			t.Fatal(r, err)
		}
		return b, r
	}
	g := provenanceFixture()
	b, r := signed(g)
	d, err := VerifySigned(h, b, key, r, "child", 1, s)
	if err != nil || d.Verdict != kb.Verified || d.ACI == nil || d.ACI.Observations != 0 {
		t.Fatal(d, err)
	}
	for _, tampered := range [][]byte{append(bytes.Clone(b), ' '), bytes.Replace(b, []byte("child"), []byte("other"), 1)} {
		if d, err := VerifySigned(h, tampered, key, r, "child", 1, s); err != kb.ErrDenied || d.Verdict != kb.Abstain {
			t.Fatal(d, err)
		}
	}
	corrupt := corruptCertificate{h, kb.Claims, `{"invalidated":["child"],"mus":[]}`}
	if _, err := VerifySigned(corrupt, b, key, r, "child", 1, s); err != ErrCertificate {
		t.Fatal(err)
	}
	if _, err := s.Evaluate(1, true); err != nil {
		t.Fatal(err)
	}
	d, err = VerifySigned(h, b, key, r, "child", 1, s)
	if err != nil || d.Verdict != kb.Abstain || d.ACI == nil || d.ACI.Errors != 1 {
		t.Fatal(d, err)
	}
	g.Claims[1].Contradicts = []string{"child"}
	b, r = signed(g)
	d, err = VerifySigned(h, b, key, r, "child", 1, s)
	if err != nil || d.Verdict != kb.Contested || d.ACI != nil {
		t.Fatal(d, err)
	}
}

func TestVerifyExecutionStatusBinding(t *testing.T) {
	seed := make([]byte, 32)
	key, err := kb.PublicKey(seed)
	if err != nil {
		t.Fatal(err)
	}
	digest := bytes.Repeat([]byte{3}, 32)
	raw := func(code int) []byte { return []byte(fmt.Sprintf(`{"exit_code":%d,"receipt":"%x"}`, code, digest)) }
	for code, kind := range map[int]kb.ReceiptKind{0: kb.VerifiedExec, 42: kb.RefutedExec} {
		r, err := kb.Sign(seed, kind, 1730000000000, digest)
		if err != nil {
			t.Fatal(err)
		}
		if err := VerifyExecution(raw(code), key, r); err != nil {
			t.Fatal(err)
		}
		if err := VerifyExecution(raw(42-code), key, r); err != ErrCertificate {
			t.Fatal(err)
		}
		if err := VerifyExecution(raw(1), key, r); err != ErrCertificate {
			t.Fatal(err)
		}
		digest[0]++
		if err := VerifyExecution(raw(code), key, r); err != kb.ErrDenied {
			t.Fatal(err)
		}
	}
}
