//go:build cgo && !nocgo && linux

package codeexec

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestJailedClaimReceipts(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	for _, tc := range claimFixtures {
		t.Run(tc.name, func(t *testing.T) {
			got, err := VerifyClaim(h, tc.claim)
			if tc.status != 0 && tc.status != 42 {
				if err == nil || got != (Execution{}) {
					t.Fatal("execution failure became a verdict", got, err)
				}
				return
			}
			want := VerifiedExec
			if tc.status == 42 {
				want = RefutedExec
			}
			if err != nil || got.Verdict != want || !receiptDigest.MatchString(got.Receipt) {
				t.Fatal(got, err)
			}
			script, err := CompileClaim(tc.claim)
			if err != nil {
				t.Fatal(err)
			}
			b, err := json.Marshal(script)
			if err != nil || fmt.Sprintf("%x", sha256.Sum256(b)) != got.RequestSHA256 {
				t.Fatal("request digest mismatch", err)
			}
		})
	}
}
