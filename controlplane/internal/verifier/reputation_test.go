package verifier

import (
	"errors"
	"fmt"
	"math"
	"sync"
	"testing"
)

func testAuditor(t *testing.T) *Auditor {
	t.Helper()
	scouts := map[string]string{"one": "team1", "two": "team2", "three": "team3", "alias": "team1"}
	sources := map[string]string{"primary": "a", "reprint": "a", "second": "b", "third": "c"}
	a, err := NewAuditor(scouts, sources)
	if err != nil {
		t.Fatal(err)
	}
	delete(sources, "primary")
	scouts["one"] = "other"
	return a
}

func ballot(who, src, claim string, support bool) Deposit {
	return Deposit{Scout: who, Facts: []Fact{{ID: "fact", Claim: claim, Source: src, Support: support, Weight: 1}}}
}

func TestAuditGroupCaps(t *testing.T) {
	a := testAuditor(t)
	first := ballot("one", "primary", "x", true)
	cases := []struct {
		extra  Deposit
		weight float64
	}{
		{ballot("two", "primary", "x", true), .25},
		{ballot("three", "reprint", "x", true), .25},
		{ballot("alias", "second", "x", true), .25},
		{ballot("two", "second", "x", true), .5},
	}
	for _, c := range cases {
		r, err := a.Audit("x", []Deposit{first, c.extra})
		if err != nil || r.Support != c.weight || r.Opposition != 0 {
			t.Fatal(r, err)
		}
		reversed, err := a.Audit("x", []Deposit{c.extra, first})
		if err != nil || reversed != r {
			t.Fatal("order changed", reversed, err)
		}
	}
	for _, bad := range []Deposit{ballot("outsider", "primary", "x", true), ballot("two", "unregistered", "x", true)} {
		if _, err := a.Audit("x", []Deposit{first, bad}); !errors.Is(err, ErrAuditIdentity) {
			t.Fatal(err)
		}
	}
	if _, err := a.Audit("x", []Deposit{first, first}); !errors.Is(err, ErrAlreadySubmitted) {
		t.Fatal(err)
	}
	unrelated, err := a.Audit("other", []Deposit{first})
	if err != nil || unrelated.Score != .5 || unrelated.Sources != 0 {
		t.Fatal(unrelated, err)
	}
}

func TestAuditLearning(t *testing.T) {
	a := testAuditor(t)
	votes := func(claim string) []Deposit {
		return []Deposit{ballot("one", "primary", claim, true), ballot("two", "second", claim, false)}
	}
	frozen, err := a.NewSearch("future", StopPolicy{MinSources: 2, Patience: 3})
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 5; i++ {
		id := fmt.Sprint("label-", i)
		if err := a.Observe(id, true, votes(id)); err != nil {
			t.Fatal(err)
		}
		if err := a.Observe(id, true, votes(id)); !errors.Is(err, ErrAuditClaim) {
			t.Fatal(err)
		}
		if _, err := a.Audit(id, votes(id)); !errors.Is(err, ErrAuditClaim) {
			t.Fatal(err)
		}
	}
	old, err := frozen.AddRound(votes("future"))
	if err != nil || old.Score != .5 {
		t.Fatal(old, err)
	}
	now, err := a.Audit("future", votes("future"))
	if err != nil || now.Score <= .5 || math.Abs(now.Support-36.0/49) > 1e-12 || math.Abs(now.Opposition-1.0/49) > 1e-12 {
		t.Fatal(now, err)
	}
	// The same scout's apparent reputation should suffer if the source
	// changes to a historically unreliable publisher.
	mixed, err := a.Audit("future", []Deposit{ballot("one", "second", "future", true)})
	if err != nil || mixed.Support >= now.Support || mixed.Support <= now.Opposition {
		t.Fatal(mixed, err)
	}
}

func TestAuditMarginalGain(t *testing.T) {
	a := testAuditor(t)
	for _, p := range []StopPolicy{{}, {1, 1, -1}, {1, 1, math.NaN()}, {1, 1, math.Inf(1)}, {4, 1, 0}} {
		if _, err := a.NewSearch("x", p); !errors.Is(err, ErrSearchPolicy) {
			t.Fatal(err)
		}
	}
	s, err := a.NewSearch("x", StopPolicy{MinSources: 2, Patience: 2})
	if err != nil {
		t.Fatal(err)
	}
	first := ballot("one", "primary", "x", true)
	second := ballot("two", "second", "x", true)
	third := ballot("three", "third", "x", false)
	for i, d := range []Deposit{first, first, first, second, second, third, third, third} {
		r, err := s.AddRound([]Deposit{d})
		if err != nil || r.Stop != (i == 7) || (r.GainBits > 0) != (i == 0 || i == 3 || i == 5) {
			t.Fatal(i, r, err)
		}
		if i == 0 {
			expected := 5.0/9*math.Log2(10.0/9) + 4.0/9*math.Log2(8.0/9)
			if math.Abs(r.GainBits-expected) > 1e-12 {
				t.Fatal(r)
			}
		}
		if i == 4 {
			if _, err := s.AddRound([]Deposit{third, ballot("unknown", "second", "x", false)}); !errors.Is(err, ErrAuditIdentity) {
				t.Fatal(err)
			}
		}
	}
	if _, err := s.AddRound([]Deposit{first}); !errors.Is(err, ErrSearchDone) {
		t.Fatal(err)
	}
}

func TestAuditConcurrentOutcomes(t *testing.T) {
	a := testAuditor(t)
	var wg sync.WaitGroup
	for i := range 20 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			claim := fmt.Sprint(i)
			if err := a.Observe(claim, true, []Deposit{ballot("one", "primary", claim, true), ballot("alias", "reprint", claim, false)}); err != nil {
				t.Error(err)
			}
			if _, err := a.Audit("other", []Deposit{ballot("one", "primary", "other", true)}); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
	result, err := a.Audit("other", []Deposit{ballot("one", "primary", "other", true)})
	if err != nil || math.Abs(result.Support-1.0/484) > 1e-12 {
		t.Fatal(result, err)
	}
}
