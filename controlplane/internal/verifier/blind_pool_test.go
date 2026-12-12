package verifier

import (
	"context"
	"fmt"
	"math"
	"strings"
	"sync"
	"testing"
	"time"
)

func poolFact(id string) Fact {
	return Fact{ID: id, Source: "primary", Claim: "delivery arrived", Support: true, Weight: 0.75}
}

func TestBlindPoolIsolation(t *testing.T) {
	roster := []string{"one", "two", "three"}
	p, err := NewBlindPool(roster)
	if err != nil {
		t.Fatal(err)
	}
	roster[0] = "attacker"
	if _, err = p.Submitter("attacker"); err != ErrUnknownScout {
		t.Fatal(err)
	}
	if err = p.Submit(Deposit{Scout: "attacker"}); err != ErrUnknownScout {
		t.Fatal(err)
	}
	send, err := p.Submitter("two")
	if err != nil {
		t.Fatal(err)
	}
	input := []Fact{poolFact("x")}
	if err = send(input); err != nil {
		t.Fatal(err)
	}
	input[0].Claim = "tampered"
	if err = send(nil); err != ErrAlreadySubmitted {
		t.Fatal(err)
	}
	// A scout must not be able to probe for a peer's evidence by
	// submitting the same identifier or the same observation.
	if err = p.Submit(Deposit{"one", []Fact{poolFact("x")}}); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 15*time.Millisecond)
	defer cancel()
	if rows, err := p.Collect(ctx); err != context.DeadlineExceeded || rows != nil {
		t.Fatalf("partial disclosure: %v, %v", rows, err)
	}
	if err = p.Submit(Deposit{Scout: "three"}); err != nil {
		t.Fatal(err)
	}
	if rows, err := p.Collect(ctx); err != context.DeadlineExceeded || rows != nil {
		t.Fatal("ignored canceled reader")
	}
	fresh, stop := context.WithTimeout(context.Background(), time.Second)
	defer stop()
	for range 2 {
		rows, err := p.Collect(fresh)
		if err != nil || len(rows) != 3 || rows[0].Scout != "one" || rows[1].Scout != "two" || rows[2].Scout != "three" ||
			len(rows[1].Facts) != 1 || rows[1].Facts[0] != poolFact("x") || len(rows[2].Facts) != 0 {
			t.Fatalf("corrupt snapshot: %#v, %v", rows, err)
		}
		rows[0].Scout = "attacker"
		rows[1].Facts[0].Claim = "rewritten"
	}
}

func TestBlindPoolValidationAtomic(t *testing.T) {
	for _, roster := range [][]string{nil, {""}, {"a", "a"}, {"bad id"}, {"x\n"}, make([]string, maxScouts+1)} {
		if p, err := NewBlindPool(roster); err != ErrInvalidRoster || p != nil {
			t.Errorf("invalid roster accepted: %q", roster)
		}
	}
	p, err := NewBlindPool([]string{"one"})
	if err != nil {
		t.Fatal(err)
	}
	a, b := poolFact("a"), poolFact("b")
	sameID := a
	sameID.Claim = "other"
	for _, dup := range []Fact{a, b, sameID} {
		if err = p.Submit(Deposit{"one", []Fact{a, dup}}); err != ErrDuplicateFact {
			t.Fatal(err)
		}
	}
	invalid := [][]Fact{make([]Fact, maxScoutFacts+1)}
	for _, weight := range []float64{-1, 2, math.Inf(1), math.Inf(-1), math.NaN()} {
		f := a
		f.Weight = weight
		invalid = append(invalid, []Fact{f})
	}
	for _, text := range []string{"", " x", "x\x00", "\xff", strings.Repeat("x", 65537)} {
		f := a
		f.Claim = text
		invalid = append(invalid, []Fact{f})
	}
	var large []Fact
	for i := range 4 {
		f := poolFact(fmt.Sprintf("f%d", i))
		f.Claim = strings.Repeat(f.ID, 32768)
		large = append(large, f)
	}
	invalid = append(invalid, large)
	for i, facts := range invalid {
		if err = p.Submit(Deposit{"one", facts}); err != ErrInvalidDeposit {
			t.Errorf("invalid case %d: %v", i, err)
		}
	}
	b.Support = false
	if err = p.Submit(Deposit{"one", []Fact{a, b}}); err != nil {
		t.Fatal(err)
	}
}

func TestBlindPoolRacingWritersAndReaders(t *testing.T) {
	roster := make([]string, 32)
	for i := range roster {
		roster[i] = fmt.Sprintf("scout-%d", i)
	}
	p, err := NewBlindPool(roster)
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	var group sync.WaitGroup
	accepted := make(chan string, 4*len(roster))
	for range 16 {
		group.Add(1)
		go func() {
			defer group.Done()
			rows, e := p.Collect(ctx)
			if e != nil || len(rows) != len(roster) {
				t.Errorf("incomplete results %d, %v", len(rows), e)
				return
			}
			for i, d := range rows {
				if d.Scout != roster[i] || len(d.Facts) != 1 || d.Facts[0].Source != "primary" {
					t.Errorf("corrupt result: %+v", d)
					return
				}
				d.Facts[0].Source = "mutated"
			}
		}()
	}
	for _, scout := range roster {
		for i := range 4 {
			group.Add(1)
			go func() {
				defer group.Done()
				e := p.Submit(Deposit{scout, []Fact{poolFact(fmt.Sprintf("id-%d", i))}})
				if e == nil {
					accepted <- scout
				} else if e != ErrAlreadySubmitted {
					t.Error(e)
				}
			}()
		}
	}
	group.Wait()
	close(accepted)
	counts := map[string]int{}
	for scout := range accepted {
		counts[scout]++
	}
	for _, scout := range roster {
		if counts[scout] != 1 {
			t.Errorf("accepted %s %d times", scout, counts[scout])
		}
	}
}
