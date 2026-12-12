package showcase

import (
	"crypto/ed25519"
	"encoding/hex"
	"encoding/json"
	"errors"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"os"
)

// exportExample is called only after the fixed arithmetic assertion succeeds.
// The execution receipt authenticates the transcript digest. A separate domain
// binds that receipt to the exact curated example, including every trust label.
// No generated text, retrieved span, or arbitrary user input becomes trusted.
func exportExample(path string, seed []byte, r kb.Receipt, digest []byte) error {
	if len(seed) != ed25519.SeedSize || r.Kind != kb.VerifiedExec || len(digest) != 32 {
		return errors.New("invalid execution proof")
	}
	key := ed25519.NewKeyFromSeed(seed)
	defer clear(key)
	if err := kb.Verify(key.Public().(ed25519.PublicKey), digest, r); err != nil {
		return err
	}
	const principal = "demo"
	span := func(s string) map[string]any {
		return map[string]any{"text": s, "label": kb.Label{Principal: principal, Integrity: kb.Trusted, Confidentiality: kb.Public}}
	}
	payload, err := json.Marshal(map[string]any{
		"kind": "execution", "verified": true, "principal": principal,
		"prompt": span("Return just the integer result of 6 * 7."), "chosen": span("42"), "rejected": span("43"),
	})
	if err != nil {
		return err
	}
	message := append([]byte("SwarmOS/training/v1"), r.Signature...)
	message = append(message, payload...)
	row := map[string]any{
		"payload":         string(payload),
		"receipt":         map[string]any{"kind": r.Kind, "unix_ms": r.TimestampMS, "body_hex": hex.EncodeToString(digest), "signature_hex": hex.EncodeToString(r.Signature)},
		"attestation_hex": hex.EncodeToString(ed25519.Sign(key, message)),
	}
	file, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_EXCL, 0600)
	if err != nil {
		return err
	}
	writeErr := json.NewEncoder(file).Encode(row)
	syncErr := file.Sync()
	return errors.Join(writeErr, syncErr, file.Close())
}
