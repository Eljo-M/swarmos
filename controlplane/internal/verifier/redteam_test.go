package verifier

import (
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

type counterRetrieveFunc func(context.Context, CounterQuery) ([]Evidence, error)

func (f counterRetrieveFunc) Retrieve(ctx context.Context, q CounterQuery) ([]Evidence, error) {
	return f(ctx, q)
}

func counterExcerpt(id, source, quote string) Evidence {
	start := strings.Index(source, quote)
	return Evidence{ID: id, SourceURL: "https://example.org/" + id, FetchTimestamp: "2026-01-01T00:00:00Z",
		Source: source, Quote: quote, ByteStart: start, ByteEnd: start + len(quote), SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(source)))}
}

func counterGraph() Graph {
	const text = "Gate A is open."
	return Graph{Evidence: []Evidence{counterExcerpt("original", text, text)}, Claims: []Claim{{ID: "entry", Text: text, Evidence: []string{"original"}}}}
}

func TestRedTeamCorpusInjection(t *testing.T) {
	g := counterGraph()
	const inverse = "Gate A is not open."
	denied := counterExcerpt("denial", "Résultats\r\n"+inverse+"\r\n", inverse)
	mirror := denied
	mirror.ID = "copy"
	mirror.SourceURL = "https://mirror.example.org"
	corpus := CounterCorpus{
		counterExcerpt("unrelated", "Gate B is not open.", "Gate B is not open."),
		counterExcerpt("fragment", "Incorrect report: "+inverse, inverse),
		counterExcerpt("partial", inverse+" Or is it?", inverse),
		denied, mirror,
	}
	out, err := RedTeam(context.Background(), g, corpus, 8)
	if err != nil {
		t.Fatal(err)
	}
	if len(out.Evidence) != 2 || len(out.Claims) != 2 || out.Evidence[1] != denied {
		t.Fatalf("unexpected expansion: %+v", out)
	}
	counter := out.Claims[1]
	if !slices.Equal(out.Claims[0].Contradicts, []string{counter.ID}) || !slices.Equal(counter.Contradicts, []string{"entry"}) || !slices.Equal(counter.Evidence, []string{"denial"}) || counter.Text != inverse {
		t.Fatal(out)
	}
	repeated, err := RedTeam(context.Background(), out, corpus, 8)
	if err != nil || !reflect.DeepEqual(out, repeated) {
		t.Fatal("challenge did not deduplicate", err, repeated)
	}
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	var certificate struct {
		MUS         []string `json:"mus"`
		Invalidated []string `json:"invalidated"`
	}
	if err := kernelbridge.Invoke(h, kernelbridge.Claims, out, &certificate); err != nil || len(certificate.MUS) != 2 || !slices.Contains(certificate.MUS, "entry") || !slices.Contains(certificate.MUS, counter.ID) {
		t.Fatal("missing conflict certificate", err, certificate)
	}
	out.Claims[0].Evidence[0] = "changed"
	out.Evidence[0].Source = "changed"
	if !reflect.DeepEqual(g, counterGraph()) {
		t.Fatal("input graph aliased")
	}
}

func TestRedTeamCounterForms(t *testing.T) {
	for _, tc := range []struct {
		text, quote string
		want        bool
	}{
		{"Delta is 7 m.", "Refuted: Delta is 7 m.", true},
		{"Delta is 7 m.", "Not true: Delta is 7 m.", true},
		{"Delta is 7 m.", "Refuted: Delta is 7 M.", false},
		{"Delta is 7 m.", "Delta is not 7 cm.", false},
		{"Delta is not 7 m.", "Delta is 7 m.", true},
		{"All signals are stable.", "All signals are not stable.", false},
		{"X is low and Y is high.", "X is not low and Y is high.", false},
		{"X is low.", "X is not low?", false},
		{"X is low.", "X is not low unless calibrated.", false},
		{"If X is low, retry.", "If X is not low, retry.", false},
	} {
		hits, err := (CounterCorpus{counterExcerpt("raw", tc.quote, tc.quote)}).Retrieve(context.Background(), CounterQuery{"q", tc.text, 1})
		if err != nil || (len(hits) > 0) != tc.want {
			t.Errorf("%q -> %q: %v %v", tc.text, tc.quote, hits, err)
		}
	}
}

func TestRedTeamUntrustedRetriever(t *testing.T) {
	const inverse = "Gate A is not open."
	hit := counterExcerpt("e2", inverse, inverse)
	g := counterGraph()
	for _, tc := range []struct {
		name   string
		tamper func(*Evidence)
		want   error
	}{
		{"digest", func(e *Evidence) { e.SHA256 = strings.Repeat("0", 64) }, ErrProvenance},
		{"quote", func(e *Evidence) { e.Quote = "Gate A is open." }, ErrProvenance},
		{"span", func(e *Evidence) { e.ByteStart-- }, ErrProvenance},
		{"collision", func(e *Evidence) { e.ID = "original" }, ErrCounterCollision},
		{"claim-as-evidence", func(e *Evidence) { e.ID = "entry" }, ErrCounterCollision},
	} {
		t.Run(tc.name, func(t *testing.T) {
			bad := hit
			tc.tamper(&bad)
			r := counterRetrieveFunc(func(context.Context, CounterQuery) ([]Evidence, error) { return []Evidence{bad}, nil })
			out, err := RedTeam(context.Background(), g, r, 1)
			if !errors.Is(err, tc.want) || len(out.Claims) != 0 || !reflect.DeepEqual(g, counterGraph()) {
				t.Fatal(err, out)
			}
		})
	}
	over := counterRetrieveFunc(func(context.Context, CounterQuery) ([]Evidence, error) { return []Evidence{hit, hit}, nil })
	if _, err := RedTeam(context.Background(), g, over, 1); !errors.Is(err, ErrCounterQuery) {
		t.Fatal(err)
	}
	r := counterRetrieveFunc(func(ctx context.Context, q CounterQuery) ([]Evidence, error) {
		if q.TargetID != "entry" || q.Limit != 1 || q.Text != "Gate A is open." {
			t.Fatal(q)
		}
		return []Evidence{counterExcerpt("irrelevant", "Gate B is not open.", "Gate B is not open.")}, nil
	})
	if out, err := RedTeam(context.Background(), g, r, 1); err != nil || len(out.Claims) != 1 {
		t.Fatal(err, out)
	}
}

func TestRedTeamInvalidationAndCancellation(t *testing.T) {
	g := counterGraph()
	g.Claims = append(g.Claims, Claim{ID: "dependent", Text: "Travel is possible.", Requires: []string{"entry"}})
	g.Invalidated = []string{"original"}
	mustNotRun := counterRetrieveFunc(func(context.Context, CounterQuery) ([]Evidence, error) {
		t.Fatal("retrieved invalidated claim")
		return nil, nil
	})
	if _, err := RedTeam(context.Background(), g, mustNotRun, 1); err != nil {
		t.Fatal(err)
	}
	g.Invalidated = nil
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	r := counterRetrieveFunc(func(context.Context, CounterQuery) ([]Evidence, error) { cancel(); return nil, nil })
	if _, err := RedTeam(ctx, g, r, 1); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
	if _, err := RedTeam(ctx, g, mustNotRun, 1); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
}
