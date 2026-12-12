package verifier

import (
	"context"
	"crypto/sha256"
	"fmt"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestResearchPipeline(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	const text = "Gate A is open."
	const source = "https://example.org/log"
	a, err := NewAuditor(map[string]string{"alpha": "one", "beta": "two"}, map[string]string{source: "log"})
	if err != nil {
		t.Fatal(err)
	}
	plan := ResearchPlan{Text: text, Scouts: []string{"alpha", "beta"}, Auditor: a, Counter: CounterCorpus{}, Alpha: 0.25, Calibration: []float64{0.1, 0.2, 0.3}}
	record := func(id, body string) Evidence {
		return Evidence{ID: id, SourceURL: source, FetchTimestamp: "2026-01-05T12:00:00Z", Source: body, SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(body))), ByteEnd: len(body), Quote: body}
	}
	gather := func(_ context.Context, scout, query string) ([]Evidence, error) {
		return []Evidence{record(scout, query)}, nil
	}
	r, err := Research(context.Background(), h, plan, gather)
	if err != nil || r.Decision.Verdict != kernelbridge.Verified || r.Audit.Sources != 1 {
		t.Fatal(r, err)
	}
	plan.Counter = CounterCorpus{record("challenge", "Gate A is not open.")}
	r, err = Research(context.Background(), h, plan, gather)
	if err != nil || r.Decision.Verdict != kernelbridge.Contested || len(r.Decision.MUS) != 2 {
		t.Fatal(r, err)
	}
	for _, bad := range []Gather{
		func(context.Context, string, string) ([]Evidence, error) { panic("failed retrieval") },
		func(context.Context, string, string) ([]Evidence, error) {
			e := record("trunc", "Refuted: "+text)
			e.ByteStart = 9
			e.Quote = text
			return []Evidence{e}, nil
		},
	} {
		r, err = Research(context.Background(), h, plan, bad)
		if err == nil || r.Decision.Verdict != kernelbridge.Abstain {
			t.Fatal("unsafe result", r, err)
		}
	}
}
