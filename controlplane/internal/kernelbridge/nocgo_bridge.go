//go:build !linux || nocgo || !cgo

// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package kernelbridge

import (
	"crypto/ed25519"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"math/big"
	"slices"
	"strconv"
)

func publicKey(seed []byte) ([]byte, error) {
	private := ed25519.NewKeyFromSeed(seed)
	defer clear(private)
	return private.Public().(ed25519.PublicKey), nil
}

func receiptMessage(kind ReceiptKind, ts uint64, payload []byte) []byte {
	const domain = "SwarmOS/receipt/v2"
	b := make([]byte, 0, len(domain)+17+len(payload))
	b = append(b, domain...)
	b = append(b, byte(kind))
	b = binary.BigEndian.AppendUint64(b, ts)
	b = binary.BigEndian.AppendUint64(b, uint64(len(payload)))
	return append(b, payload...)
}

func sign(seed []byte, kind ReceiptKind, ts uint64, payload []byte) ([]byte, error) {
	private := ed25519.NewKeyFromSeed(seed)
	defer clear(private)
	return ed25519.Sign(private, receiptMessage(kind, ts, payload)), nil
}

func verify(key, payload []byte, r Receipt) error {
	if !ed25519.Verify(key, receiptMessage(r.Kind, r.TimestampMS, payload), r.Signature) {
		return ErrDenied
	}
	return nil
}

func (p *portable) CallSigned(op Operation, request, seed []byte, ts uint64) ([]byte, Receipt, error) {
	p.mu.RLock()
	defer p.mu.RUnlock()
	if p.closed {
		return nil, Receipt{}, ErrClosed
	}
	if err := validateSignedCall(op, seed, ts); err != nil {
		return nil, Receipt{}, err
	}
	// The portable EXEC dispatch always fails closed, without host execution.
	result, err := p.call(op, request)
	if err != nil {
		return nil, Receipt{}, err
	}
	kind, payload := ClaimDAG, request
	switch op {
	case Snapshot:
		var snapshot struct{ Root string }
		if json.Unmarshal(result, &snapshot) != nil {
			return nil, Receipt{}, ErrInternal
		}
		kind = CoWRoot
		payload, err = hex.DecodeString(snapshot.Root)
		if err != nil {
			return nil, Receipt{}, ErrInternal
		}
	case Claims:
	default:
		return nil, Receipt{}, ErrUnsupported
	}
	r, err := Sign(seed, kind, ts, payload)
	if err != nil {
		return nil, Receipt{}, err
	}
	return result, r, nil
}

func (p *portable) RestoreVerified(root string, key []byte, r Receipt) error {
	p.mu.RLock()
	defer p.mu.RUnlock()
	if p.closed {
		return ErrClosed
	}
	digest, err := restoreDigest(root, key, r)
	if err != nil {
		return err
	}
	if err := Verify(key, digest, r); err != nil {
		return err
	}
	return p.data.Restore(root)
}

type aciState struct {
	calibration          []float64
	level, step, gamma   *big.Rat
	observations, errors uint64
}

func openACI(calibration []float64, alpha, gamma float64, observations, errors uint64) (*aciState, error) {
	sorted := slices.Clone(calibration)
	slices.Sort(sorted)
	// Preserve decimal rank boundaries through both resume and updates.
	// Rounding .028 down before multiplying by 2000 loses one rank.
	a, _ := new(big.Rat).SetString(strconv.FormatFloat(alpha, 'g', -1, 64))
	g, _ := new(big.Rat).SetString(strconv.FormatFloat(gamma, 'g', -1, 64))
	step := new(big.Rat).Mul(a, g)
	level := new(big.Rat).Mul(step, new(big.Rat).SetUint64(observations))
	level.Add(level, a)
	level.Sub(level, new(big.Rat).Mul(g, new(big.Rat).SetUint64(errors)))
	return &aciState{sorted, level, step, g, observations, errors}, nil
}

func (s *aciState) evaluate(score float64, observe bool) (ACIResult, error) {
	if observe && s.observations == maxObservations {
		return ACIResult{}, ErrLimit
	}
	var d ACIResult
	d.LevelBefore, _ = s.level.Float64()
	n := uint64(len(s.calibration))
	switch {
	case s.level.Sign() <= 0:
		d.Rank = n + 1
	case s.level.Num().Cmp(s.level.Denom()) >= 0:
		d.Accepted = true
	default:
		tail := new(big.Int).SetUint64(n + 1)
		tail.Mul(tail, s.level.Num())
		d.Rank = n + 1 - tail.Quo(tail, s.level.Denom()).Uint64()
		if d.Rank <= n {
			threshold := s.calibration[d.Rank-1]
			d.Threshold = &threshold
			d.Accepted = score > threshold
		}
	}
	d.LevelAfter = d.LevelBefore
	if observe {
		s.observations++
		s.level.Add(s.level, s.step)
		if d.Accepted {
			s.errors++
			s.level.Sub(s.level, s.gamma)
		}
		d.LevelAfter, _ = s.level.Float64()
	}
	d.Observations = s.observations
	d.Errors = s.errors
	return d, nil
}

func (s *aciState) close() {}
