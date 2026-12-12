// Package kernelbridge defines the control plane's boundary with the local kernel.
package kernelbridge

import (
	"errors"
	"strings"
	"unicode/utf8"
)

var (
	ErrInvalid = errors.New("kernel: invalid input")
	ErrDenied  = errors.New("kernel: policy denied")
	ErrMissing = errors.New("kernel: object not found")
)

type Integrity string
type Confidentiality string

const (
	Untrusted Integrity = "untrusted"
	Trusted   Integrity = "trusted"

	Public   Confidentiality = "public"
	Internal Confidentiality = "internal"
	Secret   Confidentiality = "secret"
)

type Label struct {
	Principal       string          `json:"principal"`
	Integrity       Integrity       `json:"integrity"`
	Confidentiality Confidentiality `json:"confidentiality"`
}

func validName(name string) bool {
	return name != "" && utf8.ValidString(name) && !strings.ContainsRune(name, 0) && name == strings.TrimSpace(name)
}

func rank(c Confidentiality) int {
	switch c {
	case Public:
		return 1
	case Internal:
		return 2
	case Secret:
		return 3
	default:
		return 0
	}
}

func (l Label) Valid() bool {
	return validName(l.Principal) && (l.Integrity == Trusted || l.Integrity == Untrusted) && rank(l.Confidentiality) > 0
}

// Join preserves the least trusted and most confidential input. Combining
// different principals requires an explicit delegation outside this lattice.
func (l Label) Join(other Label) (Label, error) {
	if !l.Valid() || !other.Valid() {
		return Label{}, ErrInvalid
	}
	if l.Principal != other.Principal {
		return Label{}, ErrDenied
	}
	if other.Integrity == Untrusted {
		l.Integrity = Untrusted
	}
	if rank(other.Confidentiality) > rank(l.Confidentiality) {
		l.Confidentiality = other.Confidentiality
	}
	return l, nil
}

// Grant authorizes one exact operation on one exact resource. By default
// untrusted inputs are denied, even when the principal has the capability.
type Grant struct {
	Principal      string          `json:"principal"`
	Operation      string          `json:"operation"`
	Resource       string          `json:"resource"`
	Clearance      Confidentiality `json:"clearance"`
	AllowUntrusted bool            `json:"allow_untrusted"`
}

type Verdict string

const (
	Verified  Verdict = "VERIFIED"
	Contested Verdict = "CONTESTED"
	Abstain   Verdict = "ABSTAIN"
)

// Kernel is owned by the trusted control plane. Snapshot and Restore apply
// atomically to the entire workspace, never to the authorization policy.
type Kernel interface {
	Check(operation, resource string, input Label) error
	Put(key string, body []byte, input Label) error
	Get(key, principal string) ([]byte, Label, error)
	Snapshot() (string, error)
	Restore(id string) error
	Gate(confidence, threshold float64, conflict bool) (Verdict, error)
}
