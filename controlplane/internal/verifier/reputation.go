package verifier

import (
	"errors"
	"math"
	"slices"
	"sync"
)

var (
	ErrAuditIdentity = errors.New("audit: missing or unregistered identity")
	ErrAuditClaim    = errors.New("audit: invalid or repeated calibration claim")
	ErrSearchPolicy  = errors.New("audit: invalid search policy")
	ErrSearchDone    = errors.New("audit: search has stopped")
)

// Group IDs are assigned by the host before retrieval. Syndicated copies
// share a source group. Scout aliases share a scout group. Credentials,
// ownership and source independence cannot be established from vote counts.
type groupStats struct {
	correct, total uint64
}

// A Laplace-smoothed predictive mean avoids perfect reliability on a
// single observation. A weak source loses influence without being inverted.
func (s groupStats) reliability() float64 {
	return (float64(s.correct) + 1) / (float64(s.total) + 2)
}

type registry struct {
	byName map[string]string
	groups map[string]groupStats
	order  []string
}

func register(entries map[string]string, scout bool) (registry, error) {
	r := registry{byName: make(map[string]string), groups: make(map[string]groupStats)}
	if len(entries) == 0 {
		return registry{}, ErrAuditIdentity
	}
	for name, group := range entries {
		if !validPoolText(name, 4096) || scout && !poolIdentifier.MatchString(name) || !poolIdentifier.MatchString(group) {
			return registry{}, ErrAuditIdentity
		}
		r.byName[name] = group
		if _, ok := r.groups[group]; !ok {
			r.groups[group] = groupStats{}
			r.order = append(r.order, group)
		}
	}
	slices.Sort(r.order)
	return r, nil
}

type Auditor struct {
	mu              sync.RWMutex
	scouts, sources registry
	outcomes        map[string]bool
}

func NewAuditor(scouts, sources map[string]string) (*Auditor, error) {
	people, err := register(scouts, true)
	if err != nil {
		return nil, err
	}
	documents, err := register(sources, false)
	if err != nil {
		return nil, err
	}
	return &Auditor{scouts: people, sources: documents, outcomes: make(map[string]bool)}, nil
}

type signal struct {
	scout, source string
	supports      bool
	weight        float64
}

func (a *Auditor) signals(claim string, ds []Deposit) ([]signal, error) {
	if !validPoolText(claim, 65536) {
		return nil, ErrAuditClaim
	}
	if len(ds) == 0 || len(ds) > maxScouts {
		return nil, ErrInvalidDeposit
	}
	seen := make(map[string]bool)
	var out []signal
	for _, d := range ds {
		who, ok := a.scouts.byName[d.Scout]
		if !ok {
			return nil, ErrAuditIdentity
		}
		if seen[d.Scout] {
			return nil, ErrAlreadySubmitted
		}
		seen[d.Scout] = true
		facts, err := sealFacts(d.Facts)
		if err != nil {
			return nil, err
		}
		for _, f := range facts {
			if f.Claim != claim || f.Weight == 0 {
				continue
			}
			src, ok := a.sources.byName[f.Source]
			if !ok {
				return nil, ErrAuditIdentity
			}
			out = append(out, signal{who, src, f.Support, f.Weight})
		}
	}
	return out, nil
}

func (r registry) learn(groups map[string]bool) {
	for name, correct := range groups {
		s := r.groups[name]
		if correct {
			s.correct++
		}
		s.total++
		r.groups[name] = s
	}
}

// Observe accepts independent adjudications from the host. A group gets
// one trial per claim, and cannot earn credit by reporting both answers.
// Keep adjudicated claims disjoint from the active evaluation set.
func (a *Auditor) Observe(claim string, truth bool, heldOut []Deposit) error {
	samples, err := a.signals(claim, heldOut)
	if err != nil {
		return err
	}
	if len(samples) == 0 {
		return ErrAuditClaim
	}
	scouts, sources := map[string]bool{}, map[string]bool{}
	update := func(groups map[string]bool, key string, correct bool) {
		prior, ok := groups[key]
		groups[key] = correct && (!ok || prior)
	}
	for _, s := range samples {
		update(scouts, s.scout, s.supports == truth)
		update(sources, s.source, s.supports == truth)
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if _, ok := a.outcomes[claim]; ok {
		return ErrAuditClaim
	}
	a.outcomes[claim] = truth
	a.scouts.learn(scouts)
	a.sources.learn(sources)
	return nil
}

type AuditResult struct {
	Score      float64 `json:"score"`
	Support    float64 `json:"support"`
	Opposition float64 `json:"opposition"`
	Sources    int     `json:"sources"`
	Scouts     int     `json:"scouts"`
}

type StopPolicy struct {
	MinSources  int
	Patience    int
	MinGainBits float64
}

type RoundReport struct {
	AuditResult
	GainBits float64 `json:"gain_bits"`
	Stop     bool    `json:"stop"`
}

type vote struct{ yes, no float64 }
type tally struct {
	order       []string
	reliability map[string]float64
	votes       map[string]vote
}

func freeze(r registry) tally {
	t := tally{order: r.order, reliability: make(map[string]float64), votes: make(map[string]vote)}
	for id, stats := range r.groups {
		t.reliability[id] = stats.reliability()
	}
	return t
}

// Credit only the strongest observation on each side per group. Votes
// are monotone across rounds and replaying a deposit adds no weight.
func (t tally) add(key string, support bool, w float64) {
	v := t.votes[key]
	if support {
		v.yes = max(v.yes, w)
	} else {
		v.no = max(v.no, w)
	}
	t.votes[key] = v
}
func (t tally) sum() vote {
	var total vote
	for _, id := range t.order {
		v := t.votes[id]
		total.yes += v.yes
		total.no += v.no
	}
	return total
}

// Search freezes the calibration state. Concurrent adjudications on the
// parent cannot change the apparent information gained between rounds.
type Search struct {
	mu              sync.Mutex
	auditor         *Auditor
	claim           string
	policy          StopPolicy
	scouts, sources tally
	last            AuditResult
	quiet           int
	stopped         bool
}

func (a *Auditor) NewSearch(claim string, p StopPolicy) (*Search, error) {
	if p.MinSources < 1 || p.MinSources > len(a.sources.order) || p.Patience < 1 ||
		math.IsNaN(p.MinGainBits) || math.IsInf(p.MinGainBits, 0) || p.MinGainBits < 0 {
		return nil, ErrSearchPolicy
	}
	a.mu.RLock()
	defer a.mu.RUnlock()
	if _, leaked := a.outcomes[claim]; leaked || !validPoolText(claim, 65536) {
		return nil, ErrAuditClaim
	}
	return &Search{auditor: a, claim: claim, policy: p, scouts: freeze(a.scouts), sources: freeze(a.sources), last: AuditResult{Score: 0.5}}, nil
}

func (a *Auditor) Audit(claim string, deposits []Deposit) (AuditResult, error) {
	s, err := a.NewSearch(claim, StopPolicy{MinSources: 1, Patience: 1})
	if err != nil {
		return AuditResult{}, err
	}
	report, err := s.AddRound(deposits)
	return report.AuditResult, err
}

// Marginal gain is the Bernoulli KL divergence in bits between successive
// smoothed beliefs. A low-gain stop ends retrieval only. A split vote still
// needs conflict resolution, and a high score still needs calibration.
func (s *Search) AddRound(ds []Deposit) (RoundReport, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.stopped {
		return RoundReport{}, ErrSearchDone
	}
	samples, err := s.auditor.signals(s.claim, ds)
	if err != nil {
		return RoundReport{}, err
	}
	for _, v := range samples {
		w := v.weight * s.scouts.reliability[v.scout] * s.sources.reliability[v.source]
		if w <= 0 {
			continue
		}
		s.scouts.add(v.scout, v.supports, w)
		s.sources.add(v.source, v.supports, w)
	}
	a, b := s.scouts.sum(), s.sources.sum()
	// The smaller total bounds influence by both independent scouts and
	// independent sources. Repeating one citation across scouts has one cap.
	yes, no := min(a.yes, b.yes), min(a.no, b.no)
	result := AuditResult{Score: (1 + yes) / (2 + yes + no), Support: yes, Opposition: no, Sources: len(s.sources.votes), Scouts: len(s.scouts.votes)}
	p, q := result.Score, s.last.Score
	gain := max(0, p*math.Log2(p/q)+(1-p)*math.Log2((1-p)/(1-q)))
	if result.Sources >= s.policy.MinSources && gain <= s.policy.MinGainBits {
		s.quiet++
	} else {
		s.quiet = 0
	}
	s.stopped = s.quiet >= s.policy.Patience
	s.last = result
	return RoundReport{result, gain, s.stopped}, nil
}
