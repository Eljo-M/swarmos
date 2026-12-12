package router

import (
	"context"
	"encoding/json"
	"errors"
	"math"
	"strings"
	"sync"
	"testing"
	"time"
)

type backendFunc func(context.Context, Request) (Response, error)

func (b backendFunc) Generate(c context.Context, q Request) (Response, error) { return b(c, q) }

var question = Request{Model: "small", Prompt: "sensitive prompt", System: "system instruction", MaxOutputTokens: 7}
var answer = Response{Text: "private response", InputTokens: 3, OutputTokens: 2}

func setup(t *testing.T, backend ModelBackend, b Budget) *Router {
	t.Helper()
	r, err := New(b, map[string]Route{"ci": {Backend: backend, MaxInputTokens: 10, InputNanoUSD: 101, OutputNanoUSD: 601}})
	if err != nil {
		t.Fatal(err)
	}
	return r
}

func TestReplayAndTraceIntegrity(t *testing.T) {
	data := map[Request]Response{question: answer}
	replay, err := NewReplay(data)
	if err != nil {
		t.Fatal(err)
	}
	delete(data, question)
	r := setup(t, replay, Budget{Tokens: 50, CostMicros: 10, Timeout: time.Second})
	ctx := context.Background()
	for i := 0; i < 3; i++ {
		got, err := r.Call(ctx, "ci", question)
		if got != answer || err != nil {
			t.Fatalf("got %v, %v", got, err)
		}
	}
	// Each success costs ceil((3*101 + 2*601)/1000) = 2. The fourth
	// reservation of 6 cannot fit in the remaining 4 microdollars.
	if _, err := r.Call(ctx, "ci", question); !errors.Is(err, ErrBudget) {
		t.Fatal(err)
	}
	if u := r.Usage(); u != (Usage{Tokens: 15, CostMicros: 6}) {
		t.Fatal(u)
	}
	traces := r.Traces()
	if len(traces) != 4 || traces[3].Status != "budget" || traces[3].ChargedTokens != 0 || traces[0].ResponseHash == "" || traces[0].RequestHash != traces[1].RequestHash {
		t.Fatal(traces)
	}
	traces[0].Status = "tampered"
	if r.Traces()[0].Status != "ok" {
		t.Fatal("trace alias")
	}
	raw, _ := json.Marshal(traces)
	for _, s := range []string{question.Prompt, question.System, answer.Text} {
		if strings.Contains(string(raw), s) {
			t.Fatal("trace reveals private content")
		}
	}
	miss := question
	miss.System += "!"
	if _, err := replay.Generate(ctx, miss); !errors.Is(err, ErrReplayMiss) {
		t.Fatal(err)
	}
}

func TestConcurrentReservations(t *testing.T) {
	ready := make(chan struct{})
	release := make(chan struct{})
	b := backendFunc(func(ctx context.Context, _ Request) (Response, error) {
		close(ready)
		select {
		case <-release:
			return answer, nil
		case <-ctx.Done():
			return Response{}, ctx.Err()
		}
	})
	r := setup(t, b, Budget{Tokens: 17, CostMicros: 100, Timeout: 5 * time.Second})
	done := make(chan error)
	go func() { _, err := r.Call(context.Background(), "ci", question); done <- err }()
	select {
	case <-ready:
	case <-time.After(time.Second):
		t.Fatal("no dispatch")
	}
	var wg sync.WaitGroup
	for range 50 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if _, err := r.Call(context.Background(), "ci", question); !errors.Is(err, ErrBudget) {
				t.Errorf("concurrent call: %v", err)
			}
			if u := r.Usage(); u.Tokens != 17 || u.InFlight != 1 {
				t.Error(u)
			}
			_ = r.Traces()
		}()
	}
	wg.Wait()
	close(release)
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	if u := r.Usage(); u.InFlight != 0 || u.Tokens != 5 {
		t.Fatal(u)
	}
	if traces := r.Traces(); len(traces) != 51 || traces[50].Sequence != 1 {
		t.Fatal("incorrect completion order")
	}
}

func TestUntrustedAccounting(t *testing.T) {
	for _, resp := range []Response{{}, {InputTokens: 11}, {InputTokens: 1, OutputTokens: 8}, {InputTokens: 1, OutputTokens: -1}, {Text: "answer", InputTokens: 1}} {
		r := setup(t, backendFunc(func(context.Context, Request) (Response, error) { return resp, nil }), Budget{Tokens: 1000, CostMicros: 100, Timeout: time.Second})
		ctx := context.Background()
		if _, err := r.Call(ctx, "ci", question); !errors.Is(err, ErrUsage) {
			t.Fatal(err)
		}
		if _, err := r.Call(ctx, "ci", question); !errors.Is(err, ErrBudget) {
			t.Fatal(err)
		}
		if u := r.Usage(); !u.Closed || u.Tokens != 17 || u.InFlight != 0 {
			t.Fatal(u)
		}
	}
}

func TestCancellationAndOverflow(t *testing.T) {
	r := setup(t, backendFunc(func(c context.Context, _ Request) (Response, error) { <-c.Done(); return answer, nil }), Budget{Tokens: 100, CostMicros: 10, Timeout: 10 * time.Millisecond})
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := r.Call(ctx, "ci", question); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
	huge := question
	huge.MaxOutputTokens = math.MaxInt64
	if _, err := r.Call(context.Background(), "ci", huge); !errors.Is(err, ErrBudget) {
		t.Fatal(err)
	}
	if u := r.Usage(); u != (Usage{}) {
		t.Fatal(u)
	}
	if _, err := r.Call(context.Background(), "ci", question); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatal(err)
	}
	if u := r.Usage(); u.Tokens != 17 || u.CostMicros != 6 || u.InFlight != 0 {
		t.Fatal(u)
	}
	if _, _, ok := (Route{OutputNanoUSD: math.MaxInt64}).charge(0, 2); ok {
		t.Fatal("cost overflow")
	}
}

func TestTraceRing(t *testing.T) {
	replay, err := NewReplay(map[Request]Response{question: answer})
	if err != nil {
		t.Fatal(err)
	}
	r := setup(t, replay, Budget{Tokens: 1, CostMicros: 0, Timeout: time.Second})
	for range traceLimit + 2 {
		_, _ = r.Call(context.Background(), "ci", question)
	}
	traces := r.Traces()
	if len(traces) != traceLimit || traces[0].Sequence != 3 || traces[len(traces)-1].Sequence != traceLimit+2 {
		t.Fatal("wrong ring order")
	}
}

func TestPinnedModel(t *testing.T) {
	replay, err := NewReplay(map[Request]Response{question: answer})
	if err != nil {
		t.Fatal(err)
	}
	routes := map[string]Route{"ci": {Model: question.Model, Backend: replay, MaxInputTokens: 20}}
	r, err := New(Budget{Tokens: 100, Timeout: time.Second}, routes)
	if err != nil {
		t.Fatal(err)
	}
	delete(routes, "ci")
	other := question
	other.Model = "unpriced"
	if _, err := r.Call(context.Background(), "ci", other); !errors.Is(err, ErrInvalid) {
		t.Fatal(err)
	}
	if u := r.Usage(); u != (Usage{}) {
		t.Fatal(u)
	}
	if _, err := r.Call(context.Background(), "ci", question); err != nil {
		t.Fatal(err)
	}
}
