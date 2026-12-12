// Package workflow runs local research jobs and the repeatable integration
// exercise for the daemon, telemetry replay and benchmarks.
package workflow

import (
	"context"
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"strings"
	"sync"

	"github.com/Eljo-M/swarmos/controlplane/internal/dag"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	v "github.com/Eljo-M/swarmos/controlplane/internal/verifier"
)

type Publish func(string, any) error

type Outcome struct {
	Verdict  kb.Verdict `json:"verdict"`
	Digest   string     `json:"digest"`
	Snapshot string     `json:"snapshot"`
}

type record struct {
	store   kb.Kernel
	payload []byte
	before  string
	key     string
	label   kb.Label
}

func (r *record) Prepare(_ context.Context, k string, b []byte) error {
	if r.key != "" || len(b) != 64 {
		return kb.ErrInvalid
	}
	id, err := r.store.Snapshot()
	if err != nil {
		return err
	}
	r.key = k
	r.payload = b
	r.before = id
	return r.store.Check("write", "audit", r.label)
}
func (r *record) Commit(_ context.Context, k string) error {
	if r.key != k {
		return kb.ErrDenied
	}
	return r.store.Put("audit", r.payload, r.label)
}
func (r *record) Abort(_ context.Context, _ string) error { r.payload = nil; return nil }
func (r *record) Compensate(_ context.Context, k string) error {
	if k != r.key {
		return kb.ErrDenied
	}
	return r.store.Restore(r.before)
}

func entry(id, text string) v.Evidence {
	return v.Evidence{ID: id, SourceURL: "https://example.invalid/fixture/" + id, FetchTimestamp: "2026-01-01T00:00:00Z", Source: text, Quote: text, ByteEnd: len(text), SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(text)))}
}

// Scenario executes a fixed contradictory research case. A committed outbox
// records the digest of the decision, never the truth of the disputed claim.
func Scenario(ctx context.Context, h kb.Handle, publish Publish) (Outcome, error) {
	const claim = "The release is approved."
	q := Review{
		Text: claim, Alpha: .25, Calibration: []float64{.25, .5, .75},
		Supporting: []v.Evidence{entry("minutes", claim), entry("register", claim)},
		Challenges: []v.Evidence{entry("correction", "The release is not approved.")},
	}
	return run(ctx, h, publish, q, true)
}

// Review accepts a local corpus. No supplied URL is fetched. The caller
// explicitly designates quoted statements and identifiers as public.
type Review struct {
	Text        string       `json:"text"`
	Supporting  []v.Evidence `json:"supporting"`
	Challenges  []v.Evidence `json:"challenges"`
	Alpha       float64      `json:"alpha"`
	Calibration []float64    `json:"calibration"`
}

func Submit(ctx context.Context, h kb.Handle, publish Publish, q Review) (Outcome, error) {
	return run(ctx, h, publish, q, false)
}

func run(ctx context.Context, h kb.Handle, publish Publish, q Review, fixture bool) (Outcome, error) {
	var result Outcome
	if h == nil || publish == nil || ctx == nil || q.Text == "" || len(q.Text) > 8192 ||
		len(q.Supporting) < 1 || len(q.Supporting) > 32 || len(q.Challenges) > 128 ||
		len(q.Calibration) == 0 || len(q.Calibration) > 65536 || !(q.Alpha > 0 && q.Alpha < 1) {
		return result, kb.ErrInvalid
	}
	for _, x := range q.Calibration {
		if !(x >= 0 && x <= 1) {
			return result, kb.ErrInvalid
		}
	}
	question := q.Text
	target := "target"
	if fixture {
		target = "release"
	}
	reserved := map[string]bool{target: true, "plan": true, "synthesis": true, "challenge": true, "decision": true, "audit": true}
	scouts := []string{}
	people := map[string]string{}
	sources := map[string]string{}
	for group, items := range [][]v.Evidence{q.Supporting, q.Challenges} {
		for _, e := range items {
			if v.ValidateEvidence(e) != nil || reserved[e.ID] || strings.HasPrefix(e.ID, "counter:") {
				return result, kb.ErrInvalid
			}
			reserved[e.ID] = true
			if group == 1 {
				continue
			}
			// Automatic votes require the entire attestation. A substring
			// could conceal a preceding negation or trailing qualification.
			if e.Source != question || e.Quote != question {
				return result, kb.ErrInvalid
			}
			u, _ := url.Parse(e.SourceURL)
			host := strings.TrimSuffix(strings.ToLower(u.Hostname()), ".")
			if host == "" {
				return result, kb.ErrInvalid
			}
			groupID := fmt.Sprintf("publisher-%x", sha256.Sum256([]byte(host)))
			if fixture {
				groupID = e.ID
			}
			people[e.ID] = e.ID
			sources[e.SourceURL] = groupID
			scouts = append(scouts, e.ID)
		}
	}
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	var mu sync.Mutex
	var failure error
	emit := func(kind string, data any) {
		mu.Lock()
		defer mu.Unlock()
		if failure == nil {
			failure = publish(kind, data)
			if failure != nil {
				cancel()
			}
		}
	}
	label := kb.Label{Principal: "auditor", Integrity: kb.Trusted, Confidentiality: kb.Internal}
	store, err := kb.New([]kb.Grant{{Principal: "auditor", Operation: "write", Resource: "audit", Clearance: kb.Internal}, {Principal: "auditor", Operation: "read", Resource: "audit", Clearance: kb.Internal}})
	if err != nil {
		return result, err
	}
	public, private, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		return result, err
	}
	participant := &record{store: store, label: label}
	box, err := dag.NewOutbox(public, map[dag.ParticipantKey]dag.Participant{{Class: dag.LocalMutation, Target: "audit"}: participant})
	if err != nil {
		return result, err
	}
	pool, err := v.NewBlindPool(scouts)
	if err != nil {
		return result, err
	}
	auditor, err := v.NewAuditor(people, sources)
	if err != nil {
		return result, err
	}
	tasks := []dag.Task{{ID: "plan", Role: dag.Planner, Run: func(context.Context, map[string][]byte) ([]byte, error) { return []byte(question), nil }}}
	for _, e := range q.Supporting {
		submit, err := pool.Submitter(e.ID)
		if err != nil {
			return result, err
		}
		tasks = append(tasks, dag.Task{ID: e.ID, Role: dag.Scout, DependsOn: []string{"plan"}, Run: func(ctx context.Context, in map[string][]byte) ([]byte, error) {
			if err := v.ValidateEvidence(e); err != nil {
				return nil, err
			}
			if string(in["plan"]) != e.Quote {
				return nil, kb.ErrInvalid
			}
			return []byte(e.ID), submit([]v.Fact{{ID: e.ID, Source: e.SourceURL, Claim: e.Quote, Support: true, Weight: 1}})
		}})
	}
	var graph v.Graph
	var score float64
	tasks = append(tasks, dag.Task{ID: "synthesis", Role: dag.Resolver, DependsOn: scouts, Run: func(ctx context.Context, in map[string][]byte) ([]byte, error) {
		ds, err := pool.Collect(ctx)
		if err != nil {
			return nil, err
		}
		report, err := auditor.Audit(question, ds)
		if err != nil {
			return nil, err
		}
		score = report.Score
		graph = v.Graph{Evidence: q.Supporting, Claims: []v.Claim{{ID: target, Text: question, Evidence: scouts, Requires: []string{}, Contradicts: []string{}}}, Invalidated: []string{}}
		return json.Marshal(report)
	}}, dag.Task{ID: "challenge", Role: dag.RedTeam, DependsOn: []string{"synthesis"}, Run: func(ctx context.Context, _ map[string][]byte) ([]byte, error) {
		expanded, err := v.RedTeam(ctx, graph, v.CounterCorpus(q.Challenges), 4)
		if err != nil {
			return nil, err
		}
		graph = expanded
		return json.Marshal(graph)
	}}, dag.Task{ID: "decision", Role: dag.Verifier, DependsOn: []string{"challenge"}, Run: func(ctx context.Context, _ map[string][]byte) ([]byte, error) {
		decision, err := v.Verify(h, graph, target, v.Calibration{Alpha: q.Alpha, Calibration: q.Calibration, Score: score})
		if err != nil {
			return nil, err
		}
		if fixture && (decision.Verdict != kb.Contested || len(decision.MUS) != 2) {
			return nil, errors.New("missing contradiction witness")
		}
		result.Verdict = decision.Verdict
		if !fixture {
			for i, e := range graph.Evidence {
				u, _ := url.Parse(e.SourceURL)
				graph.Evidence[i].SourceURL = u.Scheme + "://" + u.Host
				graph.Evidence[i].Source = ""
			}
		}
		emit("claims", map[string]any{"graph": graph, "target": target, "decision": decision, "fixture": fixture, "score": score})
		return json.Marshal(struct {
			Graph    v.Graph
			Decision v.Decision
			Score    float64
		}{graph, decision, score})
	}}, dag.Task{ID: "audit", Role: dag.Coder, DependsOn: []string{"decision"}, Run: func(ctx context.Context, in map[string][]byte) ([]byte, error) {
		// The egress result must be negative for a non-public decision.
		var check struct {
			Allowed *bool  `json:"allowed"`
			Reason  string `json:"reason"`
		}
		request := map[string]any{"principal": label.Principal, "domain": "example.invalid", "allow": []string{"example.invalid"}, "delegated": []string{"example.invalid"}, "labels": []kb.Label{label}}
		if err := kb.Invoke(h, kb.IFC, request, &check); err != nil {
			return nil, err
		}
		if check.Allowed == nil || *check.Allowed || check.Reason == "" {
			return nil, errors.New("egress policy invariant failed")
		}
		emit("ifc", map[string]any{"label": label, "operation": "publish", "resource": "example.invalid", "allowed": false, "reason": check.Reason})
		digest := sha256.Sum256(in["decision"])
		tx, err := dag.SignIntent(private, "audit-"+hex.EncodeToString(digest[:8]), []dag.Effect{{Class: dag.LocalMutation, Target: "audit", Payload: []byte(hex.EncodeToString(digest[:]))}})
		if err != nil {
			return nil, err
		}
		if err := box.Prepare(ctx, tx); err != nil {
			return nil, err
		}
		emit("outbox", box.Snapshot())
		if err := box.Commit(ctx, tx.ID); err != nil {
			return nil, err
		}
		emit("outbox", box.Snapshot())
		body, _, err := store.Get("audit", label.Principal)
		if err != nil {
			return nil, err
		}
		result.Digest = string(body)
		if result.Digest != hex.EncodeToString(digest[:]) {
			return nil, errors.New("audit digest mismatch")
		}
		var snap struct {
			Root string `json:"root"`
		}
		if err := kb.Invoke(h, kb.Snapshot, struct{}{}, &snap); err != nil {
			return nil, err
		}
		if b, e := hex.DecodeString(snap.Root); e != nil || len(b) != 32 {
			return nil, kb.ErrInvalid
		}
		result.Snapshot = snap.Root
		emit("checkpoint", snap)
		return body, nil
	}})
	plan, err := dag.NewOrchestrator(tasks, 3)
	if err != nil {
		return result, err
	}
	dependencies := make(map[string][]string, len(tasks))
	for _, task := range tasks {
		dependencies[task.ID] = append([]string{}, task.DependsOn...)
	}
	_, err = plan.Run(ctx, func(t dag.Transition) {
		if !fixture && t.Reason != "" {
			t.Reason = "local operation failed"
		}
		emit("dag", struct {
			dag.Transition
			DependsOn []string `json:"depends_on"`
		}{t, dependencies[t.TaskID]})
	})
	return result, errors.Join(err, failure)
}
