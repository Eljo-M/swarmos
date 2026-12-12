// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package verifier

import (
	"encoding/hex"
	"encoding/json"

	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

// VerifyExecution binds the status to the signed digest. A valid refutation
// also passes verification. The digest is opaque to the control plane.
func VerifyExecution(raw, publicKey []byte, receipt kb.Receipt) error {
	if err := kb.ValidateObject(raw); err != nil {
		return err
	}
	var fields map[string]json.RawMessage
	var code *int
	var digest string
	if json.Unmarshal(raw, &fields) != nil || len(fields) != 2 || json.Unmarshal(fields["exit_code"], &code) != nil || code == nil ||
		json.Unmarshal(fields["receipt"], &digest) != nil || len(digest) != 64 {
		return ErrCertificate
	}
	if !(*code == 0 && receipt.Kind == kb.VerifiedExec || *code == 42 && receipt.Kind == kb.RefutedExec) {
		return ErrCertificate
	}
	payload, err := hex.DecodeString(digest)
	if err != nil || hex.EncodeToString(payload) != digest {
		return ErrCertificate
	}
	return kb.Verify(publicKey, payload, receipt)
}

// VerifySigned authenticates the exact Claim-DAG input, recomputes its
// certificate and queries the online gate without introducing a label.
// The caller supplies the trusted key, target and score, enforces freshness,
// and separately observes only confirmed unsupported cases.
func VerifySigned(h kb.Handle, request, publicKey []byte, receipt kb.Receipt, target string, score float64, stream *kb.ACI) (Decision, error) {
	fail := Decision{Verdict: kb.Abstain}
	if stream == nil || !(score >= 0 && score <= 1) {
		return fail, ErrCalibration
	}
	if receipt.Kind != kb.ClaimDAG {
		return fail, ErrCertificate
	}
	if err := kb.Verify(publicKey, request, receipt); err != nil {
		return fail, err
	}
	if err := kb.ValidateObject(request); err != nil {
		return fail, err
	}
	var graph Graph
	if json.Unmarshal(request, &graph) != nil {
		return fail, ErrGraph
	}
	if err := validateTarget(graph, target); err != nil {
		return fail, err
	}
	return decide(h, request, graph, target, func(d *Decision) error {
		step, err := stream.Evaluate(score, false)
		if err != nil {
			return err
		}
		d.Rank, d.Threshold, d.ACI = int(step.Rank), step.Threshold, &step
		if step.Accepted {
			d.Verdict = kb.Verified
		}
		return nil
	})
}
