// Package router dispatches bounded, single-turn text requests.
package router

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"math"
	"regexp"
	"sync"
	"time"
	"unicode/utf8"
)

var (
	ErrInvalid    = errors.New("router: invalid configuration or request")
	ErrRoute      = errors.New("router: unknown route")
	ErrBudget     = errors.New("router: reservation exceeds remaining budget")
	ErrUsage      = errors.New("router: usage missing or outside reservation")
	ErrReplayMiss = errors.New("router: no matching recording")
	ErrBackend    = errors.New("router: backend failed")
)

type Request struct {
	Model           string `json:"model"`
	System          string `json:"system,omitempty"`
	Prompt          string `json:"prompt"`
	MaxOutputTokens int64  `json:"max_output_tokens"`
}

type Response struct {
	Text         string `json:"text"`
	InputTokens  int64  `json:"input_tokens"`
	OutputTokens int64  `json:"output_tokens"`
}

// ModelBackend implementations must honor cancellation, be safe for concurrent
// use, and return the provider's actual usage. Errors may be billable.
type ModelBackend interface {
	Generate(context.Context, Request) (Response, error)
}

type Route struct {
	Backend ModelBackend
	// Pin a model when tariffs vary. If empty, the configured prices and
	// context bound must cover every model accessible through this route.
	Model string
	// MaxInputTokens must cover the provider's entire context window, including
	// invisible framing tokens. The router reserves this amount before dispatch.
	MaxInputTokens int64
	InputNanoUSD   int64
	OutputNanoUSD  int64
}

type Budget struct {
	Tokens     int64
	CostMicros int64
	Timeout    time.Duration // per call
}
type Usage struct {
	Tokens     int64 `json:"tokens"`
	CostMicros int64 `json:"cost_micros"`
	InFlight   int64 `json:"in_flight"`
	Closed     bool  `json:"closed"`
}
type Trace struct {
	Sequence      uint64        `json:"sequence"`
	Start         time.Time     `json:"start"`
	Route         string        `json:"route"`
	RequestHash   string        `json:"request_sha256"`
	ResponseHash  string        `json:"response_sha256,omitempty"`
	Status        string        `json:"status"`
	Elapsed       time.Duration `json:"elapsed_ns"`
	InputTokens   int64         `json:"input_tokens"`
	OutputTokens  int64         `json:"output_tokens"`
	ChargedTokens int64         `json:"charged_tokens"`
	ChargedMicros int64         `json:"charged_micros"`
}

const (
	traceLimit   = 4096
	maxTextBytes = 4 << 20
)

var validRoute = regexp.MustCompile("^[A-Za-z0-9_.-]{1,64}$")

type Router struct {
	routes map[string]Route
	limit  Budget
	mu     sync.Mutex
	usage  Usage
	seq    uint64
	traces []Trace
	start  int
}

func New(b Budget, routes map[string]Route) (*Router, error) {
	if b.Tokens < 1 || b.CostMicros < 0 || b.Timeout <= 0 || len(routes) == 0 {
		return nil, ErrInvalid
	}
	r := &Router{limit: b, routes: make(map[string]Route, len(routes))}
	for name, route := range routes {
		if !validRoute.MatchString(name) || route.Backend == nil || route.InputNanoUSD < 0 || route.OutputNanoUSD < 0 || route.MaxInputTokens <= 0 {
			return nil, ErrInvalid
		}
		if len(route.Model) > 512 || !utf8.ValidString(route.Model) {
			return nil, ErrInvalid
		}
		r.routes[name] = route
	}
	return r, nil
}

func (q Request) valid() bool {
	return q.Prompt != "" && len(q.Prompt) <= maxTextBytes && len(q.System) <= maxTextBytes && q.Model != "" && len(q.Model) <= 512 && q.MaxOutputTokens > 0 && utf8.ValidString(q.Model) && utf8.ValidString(q.System) && utf8.ValidString(q.Prompt)
}

// Cost rounds up once per request, never once per token.
func (r Route) charge(in, out int64) (tokens, micros int64, ok bool) {
	if in < 0 || out < 0 || in > math.MaxInt64-out {
		return
	}
	if in > 0 && r.InputNanoUSD > math.MaxInt64/in {
		return
	}
	n := in * r.InputNanoUSD
	if out > 0 && r.OutputNanoUSD > (math.MaxInt64-n)/out {
		return
	}
	n += out * r.OutputNanoUSD
	micros = n / 1000
	if n%1000 != 0 {
		micros++
	}
	return in + out, micros, true
}

func digest(v any) string {
	b, _ := json.Marshal(v)
	sum := sha256.Sum256(b)
	return hex.EncodeToString(sum[:])
}

func (r *Router) reserve(t *Trace, tokens, cost int64) bool {
	r.mu.Lock()
	defer r.mu.Unlock()
	r.seq++
	t.Sequence = r.seq
	if r.usage.Closed || tokens > r.limit.Tokens-r.usage.Tokens || cost > r.limit.CostMicros-r.usage.CostMicros {
		return false
	}
	r.usage.Tokens += tokens
	r.usage.CostMicros += cost
	r.usage.InFlight++
	return true
}

func (r *Router) finish(t Trace, tokens, cost int64, dispatched bool) {
	r.mu.Lock()
	defer r.mu.Unlock()
	if dispatched {
		r.usage.InFlight--
		r.usage.Tokens -= tokens - t.ChargedTokens
		r.usage.CostMicros -= cost - t.ChargedMicros
		if t.Status == "invalid_usage" {
			r.usage.Closed = true
		}
	}
	t.Elapsed = time.Since(t.Start)
	t.Start = t.Start.UTC()
	if len(r.traces) < traceLimit {
		r.traces = append(r.traces, t)
	} else {
		r.traces[r.start] = t
		r.start = (r.start + 1) % traceLimit
	}
}

// Call charges the full reservation on ambiguous failures. Never retry a
// billable request implicitly. Untrustworthy accounting closes admission.
func (r *Router) Call(ctx context.Context, name string, q Request) (Response, error) {
	route, ok := r.routes[name]
	if !ok {
		return Response{}, ErrRoute
	}
	if !q.valid() || ctx == nil || (route.Model != "" && q.Model != route.Model) {
		return Response{}, ErrInvalid
	}
	if err := ctx.Err(); err != nil {
		return Response{}, err
	}
	tokens, cost, ok := route.charge(route.MaxInputTokens, q.MaxOutputTokens)
	if !ok {
		return Response{}, ErrBudget
	}
	ctx, cancel := context.WithTimeout(ctx, r.limit.Timeout)
	defer cancel()
	t := Trace{Route: name, Start: time.Now(), RequestHash: digest(q), Status: "budget"}
	if err := ctx.Err(); err != nil {
		return Response{}, err
	}
	if !r.reserve(&t, tokens, cost) {
		r.finish(t, 0, 0, false)
		return Response{}, ErrBudget
	}
	t.Status = "error"
	t.ChargedTokens, t.ChargedMicros = tokens, cost
	defer func() { r.finish(t, tokens, cost, true) }()
	response, err := route.Backend.Generate(ctx, q)
	if ctx.Err() != nil {
		t.Status = "canceled"
		return Response{}, ctx.Err()
	}
	if err != nil {
		if errors.Is(err, ErrUsage) {
			t.Status = "invalid_usage"
		}
		return Response{}, err
	}
	t.InputTokens, t.OutputTokens = response.InputTokens, response.OutputTokens
	if response.InputTokens < 1 || response.OutputTokens < 0 || response.InputTokens > route.MaxInputTokens || response.OutputTokens > q.MaxOutputTokens || (response.Text != "" && response.OutputTokens == 0) {
		t.Status = "invalid_usage"
		return Response{}, ErrUsage
	}
	if len(response.Text) > maxTextBytes || !utf8.ValidString(response.Text) {
		return Response{}, ErrBackend
	}
	t.ChargedTokens, t.ChargedMicros, _ = route.charge(response.InputTokens, response.OutputTokens)
	t.Status = "ok"
	t.ResponseHash = digest(response)
	return response, nil
}

// Usage includes reservations for running requests and charges for completed ones.
func (r *Router) Usage() Usage {
	r.mu.Lock()
	defer r.mu.Unlock()
	return r.usage
}

// Traces returns completed calls in completion order. Sequence numbers denote
// admission order. Neither prompts, responses nor backend errors are retained.
func (r *Router) Traces() []Trace {
	r.mu.Lock()
	defer r.mu.Unlock()
	out := make([]Trace, 0, len(r.traces))
	out = append(out, r.traces[r.start:]...)
	return append(out, r.traces[:r.start]...)
}

// Replay matches the entire request. It has no clock, external calls or
// mutable cursor, so concurrent calls cannot consume each other's responses.
type Replay struct{ records map[Request]Response }

func NewReplay(records map[Request]Response) (*Replay, error) {
	if len(records) == 0 {
		return nil, ErrInvalid
	}
	r := &Replay{records: make(map[Request]Response, len(records))}
	for k, v := range records {
		if !k.valid() || v.InputTokens < 1 || v.OutputTokens < 0 || v.OutputTokens > k.MaxOutputTokens || len(v.Text) > maxTextBytes || !utf8.ValidString(v.Text) || (v.Text != "" && v.OutputTokens == 0) {
			return nil, ErrInvalid
		}
		r.records[k] = v
	}
	return r, nil
}
func (r *Replay) Generate(ctx context.Context, q Request) (Response, error) {
	if err := ctx.Err(); err != nil {
		return Response{}, err
	}
	v, ok := r.records[q]
	if !ok {
		return Response{}, ErrReplayMiss
	}
	return v, nil
}
