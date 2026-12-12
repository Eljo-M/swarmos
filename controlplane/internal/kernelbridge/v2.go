// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package kernelbridge

import (
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/hex"
	"strings"
	"sync"
	"unicode/utf8"
)

const ExtensionVersion = 2

type ReceiptKind uint32

const (
	VerifiedExec ReceiptKind = iota + 1
	RefutedExec
	ClaimDAG
	CoWRoot
)

// Receipt is detached. Claims bind the original request bytes, including
// whitespace. Execution and snapshot receipts bind the raw SHA-256 digest.
type Receipt struct {
	Kind        ReceiptKind `json:"kind"`
	TimestampMS uint64      `json:"timestamp_ms"`
	Signature   []byte      `json:"signature"`
}

// SignedHandle extends the v1 interface. Seeds are borrowed only during
// CallSigned. RestoreVerified takes a lowercase hex root and a trusted key.
type SignedHandle interface {
	Handle
	CallSigned(op Operation, request, seed []byte, timestampMS uint64) ([]byte, Receipt, error)
	RestoreVerified(root string, publicKey []byte, receipt Receipt) error
}

func PublicKey(seed []byte) ([]byte, error) {
	if len(seed) != ed25519.SeedSize {
		return nil, ErrInvalid
	}
	return publicKey(seed)
}

func validatePayload(kind ReceiptKind, timestampMS uint64, payload []byte) error {
	if timestampMS == 0 || kind < VerifiedExec || kind > CoWRoot {
		return ErrInvalid
	}
	if len(payload) > MaxRequest {
		return ErrLimit
	}
	if kind == ClaimDAG {
		if len(payload) == 0 || !utf8.Valid(payload) {
			return ErrInvalid
		}
	} else if len(payload) != sha256.Size {
		return ErrInvalid
	}
	return nil
}

// Sign authenticates bytes only. Use CallSigned for kernel-produced results.
func Sign(seed []byte, kind ReceiptKind, timestampMS uint64, payload []byte) (Receipt, error) {
	if len(seed) != ed25519.SeedSize {
		return Receipt{}, ErrInvalid
	}
	if err := validatePayload(kind, timestampMS, payload); err != nil {
		return Receipt{}, err
	}
	signature, err := sign(seed, kind, timestampMS, payload)
	if err != nil {
		return Receipt{}, err
	}
	return Receipt{kind, timestampMS, signature}, nil
}

// Verify authenticates a receipt against a separately provisioned key.
// Consumers must also check the expected kind, freshness and replay policy.
func Verify(publicKey, payload []byte, r Receipt) error {
	if len(publicKey) != ed25519.PublicKeySize || len(r.Signature) != ed25519.SignatureSize {
		return ErrInvalid
	}
	if err := validatePayload(r.Kind, r.TimestampMS, payload); err != nil {
		return err
	}
	return verify(publicKey, payload, r)
}

func validateSignedCall(op Operation, seed []byte, ts uint64) error {
	if len(seed) != ed25519.SeedSize || ts == 0 {
		return ErrInvalid
	}
	if op != Claims && op != Snapshot && op != Exec {
		return ErrUnsupported
	}
	return nil
}

func restoreDigest(root string, key []byte, r Receipt) ([]byte, error) {
	if r.Kind != CoWRoot {
		return nil, ErrDenied
	}
	if len(root) != 2*sha256.Size || root != strings.ToLower(root) || len(key) != ed25519.PublicKeySize || len(r.Signature) != ed25519.SignatureSize || r.TimestampMS == 0 {
		return nil, ErrInvalid
	}
	digest, err := hex.DecodeString(root)
	if err != nil {
		return nil, ErrInvalid
	}
	return digest, nil
}

const maxObservations = 1 << 53

type ACIResult struct {
	LevelBefore  float64  `json:"level_before"`
	LevelAfter   float64  `json:"level_after"`
	Threshold    *float64 `json:"threshold"`
	Observations uint64   `json:"observations"`
	Errors       uint64   `json:"errors"`
	Rank         uint64   `json:"rank"`
	Accepted     bool     `json:"accepted"`
}

// ACI serializes decisions, labeled observations and Close on a single stream.
type ACI struct {
	*aciOwner
}

// Copies of a stream must share the same lock and native lifetime.
type aciOwner struct {
	mu    sync.Mutex
	state *aciState
}

// OpenACI fits an unsupported-score calibration sample. Resume only with
// trusted counts from the same calibration, alpha and gamma.
func OpenACI(calibration []float64, alpha, gamma float64, observations, errors uint64) (*ACI, error) {
	if len(calibration) < 1 || len(calibration) > 1048576 || !(alpha > 0 && alpha < 1 && gamma > 0 && gamma <= 1) || errors > observations || observations > maxObservations {
		return nil, ErrInvalid
	}
	for _, score := range calibration {
		if !(score >= 0 && score <= 1) {
			return nil, ErrInvalid
		}
	}
	state, err := openACI(calibration, alpha, gamma, observations, errors)
	if err != nil {
		return nil, err
	}
	return &ACI{&aciOwner{state: state}}, nil
}

// Evaluate returns the decision at LevelBefore. Set observe only when a
// trusted label establishes that this case was unsupported.
func (a *ACI) Evaluate(score float64, observe bool) (ACIResult, error) {
	if a == nil || a.aciOwner == nil {
		return ACIResult{}, ErrClosed
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.state == nil {
		return ACIResult{}, ErrClosed
	}
	if !(score >= 0 && score <= 1) {
		return ACIResult{}, ErrInvalid
	}
	return a.state.evaluate(score, observe)
}

func (a *ACI) Close() {
	if a == nil || a.aciOwner == nil {
		return
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.state != nil {
		a.state.close()
		a.state = nil
	}
}
