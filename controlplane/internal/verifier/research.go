package verifier

import (
	"context"
	"errors"
	"slices"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

// ResearchPlan is frozen by the host before the scout callbacks start.
// Each scout returns complete sources with quoted byte ranges, never a vote
// on another scout's work. This pipeline supports literal factual assertions.
type ResearchPlan struct {
	Text        string
	Scouts      []string
	Auditor     *Auditor
	Counter     CounterRetriever
	Alpha       float64
	Calibration []float64
}

type ResearchReport struct {
	Graph    Graph       `json:"graph"`
	Audit    AuditResult `json:"audit"`
	Decision Decision    `json:"decision"`
}

type Gather func(ctx context.Context, scout, question string) ([]Evidence, error)

// Research binds every positive signal to its source URL and exact quote,
// withholds all submissions until the barrier opens, and conducts a separate
// search for explicit refutations before dispatching the decision.
func Research(ctx context.Context, h kernelbridge.Handle, p ResearchPlan, gather Gather) (ResearchReport, error) {
	fail := ResearchReport{Decision: Decision{Verdict: kernelbridge.Abstain}}
	if ctx == nil || h == nil || p.Auditor == nil || p.Counter == nil || gather == nil || !validPoolText(p.Text, 65536) {
		return fail, ErrAuditClaim
	}
	if !validCalibration(Calibration{Alpha: p.Alpha, Calibration: p.Calibration}) {
		return fail, ErrCalibration
	}
	pool, err := NewBlindPool(p.Scouts)
	if err != nil {
		return fail, err
	}
	run, cancel := context.WithCancel(ctx)
	defer cancel()
	type submission struct {
		index int
		data  []Evidence
		err   error
	}
	results := make(chan submission, len(p.Scouts))
	for i, scout := range p.Scouts {
		submit, err := pool.Submitter(scout)
		if err != nil {
			return fail, err
		}
		go func() {
			result := submission{index: i, err: errors.New("scout terminated")}
			defer func() {
				if recover() != nil {
					result.err = errors.New("scout panic")
				}
				results <- result
			}()
			data, e := gather(run, scout, p.Text)
			if e != nil {
				result.err = e
				return
			}
			if len(data) > maxScoutFacts {
				result.err = ErrInvalidDeposit
				return
			}
			result.data = slices.Clone(data)
			facts := make([]Fact, 0, len(data))
			for _, v := range result.data {
				if e := ValidateEvidence(v); e != nil {
					result.err = e
					return
				}
				if v.Quote != p.Text || v.ByteStart != 0 || v.ByteEnd != len(v.Source) {
					result.err = ErrInvalidDeposit
					return
				}
				facts = append(facts, Fact{ID: v.ID, Source: v.SourceURL, Claim: p.Text, Support: true, Weight: 1})
			}
			result.err = submit(facts)
		}()
	}
	byScout := make([][]Evidence, len(p.Scouts))
	for range p.Scouts {
		select {
		case <-ctx.Done():
			return fail, ctx.Err()
		case r := <-results:
			if r.err != nil {
				return fail, r.err
			}
			byScout[r.index] = r.data
		}
	}
	deposits, err := pool.Collect(ctx)
	if err != nil {
		return fail, err
	}
	audit, err := p.Auditor.Audit(p.Text, deposits)
	if err != nil {
		return fail, err
	}
	target := Claim{ID: "target", Text: p.Text, Evidence: []string{}, Contradicts: []string{}, Requires: []string{}}
	g := Graph{Evidence: []Evidence{}, Invalidated: []string{}}
	known := map[string]Evidence{}
	for _, batch := range byScout {
		for _, v := range batch {
			if prev, ok := known[v.ID]; ok {
				if prev != v {
					return fail, ErrGraph
				}
				continue
			}
			known[v.ID] = v
			target.Evidence = append(target.Evidence, v.ID)
			g.Evidence = append(g.Evidence, v)
		}
	}
	if len(g.Evidence) == 0 {
		return fail, nil
	}
	g.Claims = []Claim{target}
	expanded, err := RedTeam(ctx, g, p.Counter, 16)
	if err != nil {
		return fail, err
	}
	decision, err := Verify(h, expanded, target.ID, Calibration{Alpha: p.Alpha, Calibration: p.Calibration, Score: audit.Score})
	if err != nil {
		return fail, err
	}
	if err := ctx.Err(); err != nil {
		return fail, err
	}
	return ResearchReport{Graph: expanded, Audit: audit, Decision: decision}, nil
}
