// Package verifier collects independent evidence for claim verification.
package verifier

import (
	"context"
	"errors"
	"math"
	"regexp"
	"slices"
	"strings"
	"sync"
	"unicode/utf8"
)

// Fact IDs are scoped to one scout. Agreement across scouts belongs in
// the audit, where corroboration can be distinguished from a shared source.
type Fact struct {
	ID      string  `json:"id"`
	Source  string  `json:"source"`
	Claim   string  `json:"claim"`
	Support bool    `json:"support"`
	Weight  float64 `json:"weight"` // confidence in [0,1]
}

type Deposit struct {
	Scout string `json:"scout"`
	Facts []Fact `json:"facts"`
}

const (
	maxScouts     = 128
	maxScoutFacts = 512
	maxScoutBytes = 256 << 10
)

var (
	ErrInvalidRoster    = errors.New("blind pool: invalid scout roster")
	ErrUnknownScout     = errors.New("blind pool: unregistered scout")
	ErrInvalidDeposit   = errors.New("blind pool: invalid or oversized deposit")
	ErrDuplicateFact    = errors.New("blind pool: duplicate fact")
	ErrAlreadySubmitted = errors.New("blind pool: deposit already sealed")
	poolIdentifier      = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,127}$`)
)

// BlindPool accepts exactly one submission per scout, including an empty
// submission when no evidence was found. The roster and per-scout quotas
// are frozen before discovery. No response to a submission depends on the
// content of another scout's contribution.
type BlindPool struct {
	index     map[string]int
	ready     chan struct{}
	mu        sync.Mutex
	remaining int
	sealed    []Deposit
}

func NewBlindPool(scouts []string) (*BlindPool, error) {
	n := len(scouts)
	if n == 0 || n > maxScouts {
		return nil, ErrInvalidRoster
	}
	p := &BlindPool{index: make(map[string]int, n), ready: make(chan struct{}), remaining: n, sealed: make([]Deposit, n)}
	for i, scout := range scouts {
		if !poolIdentifier.MatchString(scout) {
			return nil, ErrInvalidRoster
		}
		if _, exists := p.index[scout]; exists {
			return nil, ErrInvalidRoster
		}
		p.index[strings.Clone(scout)] = i
	}
	return p, nil
}

func validPoolText(s string, limit int) bool {
	return len(s) > 0 && len(s) <= limit && utf8.ValidString(s) &&
		strings.TrimSpace(s) == s && !strings.ContainsRune(s, 0)
}

func sealFacts(facts []Fact) ([]Fact, error) {
	if len(facts) > maxScoutFacts {
		return nil, ErrInvalidDeposit
	}
	type observation struct {
		source, claim string
		support       bool
	}
	ids := make(map[string]bool, len(facts))
	observations := make(map[observation]bool, len(facts))
	budget := maxScoutBytes
	sealed := make([]Fact, len(facts))
	for i, f := range facts {
		if !poolIdentifier.MatchString(f.ID) ||
			!validPoolText(f.Source, 4096) || !validPoolText(f.Claim, 65536) ||
			math.IsNaN(f.Weight) || f.Weight < 0 || f.Weight > 1 {
			return nil, ErrInvalidDeposit
		}
		budget -= len(f.ID) + len(f.Source) + len(f.Claim)
		if budget < 0 {
			return nil, ErrInvalidDeposit
		}
		key := observation{f.Source, f.Claim, f.Support}
		if ids[f.ID] || observations[key] {
			return nil, ErrDuplicateFact
		}
		ids[f.ID], observations[key] = true, true
		// Small substrings must not pin the scout's entire input corpus.
		f.ID = strings.Clone(f.ID)
		f.Source = strings.Clone(f.Source)
		f.Claim = strings.Clone(f.Claim)
		sealed[i] = f
	}
	return sealed, nil
}

// Submit is the coordinator entry point. Bind each worker to its own
// write-only callback with Submitter instead of exposing the coordinator.
func (p *BlindPool) Submit(d Deposit) error {
	i, ok := p.index[d.Scout]
	if !ok {
		return ErrUnknownScout
	}
	facts, err := sealFacts(d.Facts)
	if err != nil {
		return err
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.sealed[i].Scout != "" {
		return ErrAlreadySubmitted
	}
	p.sealed[i] = Deposit{Scout: strings.Clone(d.Scout), Facts: facts}
	p.remaining--
	if p.remaining == 0 {
		close(p.ready)
	}
	return nil
}

// Submitter gives one worker a capability with no read or impersonation API.
func (p *BlindPool) Submitter(scout string) (func([]Fact) error, error) {
	if _, ok := p.index[scout]; !ok {
		return nil, ErrUnknownScout
	}
	return func(facts []Fact) error { return p.Submit(Deposit{Scout: scout, Facts: facts}) }, nil
}

// Collect returns a fresh snapshot in roster order, independent of arrival
// order. Canceling a read releases no partial data and leaves the round intact.
func (p *BlindPool) Collect(ctx context.Context) ([]Deposit, error) {
	select {
	case <-ctx.Done():
		return nil, ctx.Err()
	case <-p.ready:
	}
	// Closing ready publishes every sealed slot. They are immutable afterward.
	result := make([]Deposit, len(p.sealed))
	for i, d := range p.sealed {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		result[i] = Deposit{Scout: d.Scout, Facts: slices.Clone(d.Facts)}
	}
	return result, nil
}
