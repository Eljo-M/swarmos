// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package kernelbridge

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

const receiptTS = 1730000000000

func TestEd25519DetachedVector(t *testing.T) {
	// Independently generated with Node's crypto.sign and fixed PKCS#8 seed.
	seed, payload := bytes.Repeat([]byte{1}, 32), bytes.Repeat([]byte{2}, 32)
	key, err := PublicKey(seed)
	if err != nil || hex.EncodeToString(key) != "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c" {
		t.Fatal(key, err)
	}
	r, err := Sign(seed, VerifiedExec, receiptTS, payload)
	if err != nil || hex.EncodeToString(r.Signature) != "ce685847f3907feb0725329056400a62c97a493a12314fa3c142926f25e6f76fb186d48760464512fa32fef02265501237be16188f4bd01279ba78307fc31f07" {
		t.Fatal(r, err)
	}
	if err := Verify(key, payload, r); err != nil {
		t.Fatal(err)
	}
	for _, altered := range []Receipt{
		{Kind: RefutedExec, TimestampMS: receiptTS, Signature: r.Signature},
		{Kind: VerifiedExec, TimestampMS: receiptTS + 1, Signature: r.Signature},
		{Kind: VerifiedExec, TimestampMS: receiptTS, Signature: make([]byte, 64)},
	} {
		if err := Verify(key, payload, altered); err != ErrDenied {
			t.Fatal(altered, err)
		}
	}
	payload[0]++
	if err := Verify(key, payload, r); err != ErrDenied {
		t.Fatal(err)
	}
	if _, err := PublicKey(seed[:31]); err != ErrInvalid {
		t.Fatal(err)
	}
	if _, err := Sign(seed, CoWRoot, 0, payload); err != ErrInvalid {
		t.Fatal(err)
	}
	if _, err := Sign(seed, CoWRoot, receiptTS, payload[:31]); err != ErrInvalid {
		t.Fatal(err)
	}
	if err := Verify(key[:31], payload, r); err != ErrInvalid {
		t.Fatal(err)
	}
	r.Signature = r.Signature[:63]
	if err := Verify(key, payload, r); err != ErrInvalid {
		t.Fatal(err)
	}
}

func TestSignedRestoreRejectsTamperBeforeMutation(t *testing.T) {
	dir := t.TempDir()
	h, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	path := filepath.Join(dir, "record")
	write := func(value string) {
		t.Helper()
		if err := os.WriteFile(path, []byte(value), 0600); err != nil {
			t.Fatal(err)
		}
	}
	check := func(value string) {
		t.Helper()
		if b, err := os.ReadFile(path); err != nil || string(b) != value {
			t.Fatal(string(b), err)
		}
	}
	seed := make([]byte, 32)
	key, err := PublicKey(seed)
	if err != nil {
		t.Fatal(err)
	}
	write("first")
	raw, r, err := h.CallSigned(Snapshot, []byte("{}"), seed, receiptTS)
	var snap struct{ Root string }
	if err != nil || r.Kind != CoWRoot || json.Unmarshal(raw, &snap) != nil {
		t.Fatal(r, err)
	}
	digest, err := hex.DecodeString(snap.Root)
	if err != nil || Verify(key, digest, r) != nil {
		t.Fatal(snap, err)
	}
	write("second")
	bad := r
	bad.TimestampMS++
	if err := h.RestoreVerified(snap.Root, key, bad); err != ErrDenied {
		t.Fatal(err)
	}
	bad.Kind = VerifiedExec
	if err := h.RestoreVerified(snap.Root, key, bad); err != ErrDenied {
		t.Fatal(err)
	}
	check("second")
	if err := h.RestoreVerified(snap.Root, key, r); err != nil {
		t.Fatal(err)
	}
	check("first")
	for _, op := range []Operation{Restore, Claims, Conformal} {
		if out, r, err := h.CallSigned(op, []byte("{}"), seed, receiptTS); err == nil || out != nil || r.Signature != nil {
			t.Fatal(op, r, err)
		}
	}
	h.Close()
	if err := h.RestoreVerified(snap.Root, key, r); err != ErrClosed {
		t.Fatal(err)
	}
	if _, _, err := h.CallSigned(Snapshot, []byte("{}"), seed, receiptTS); err != ErrClosed {
		t.Fatal(err)
	}
}
