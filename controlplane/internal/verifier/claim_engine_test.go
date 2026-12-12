package verifier

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"math"
	"slices"
	"strings"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func provenanceFixture() Graph {
	source := "a\r\né 東京"
	digest := sha256.Sum256([]byte(source))
	return Graph{
		Evidence: []Evidence{{ID: "e", SourceURL: "https://example.org/utf8", FetchTimestamp: "2024-02-29T12:02:30Z", Source: source, SHA256: hex.EncodeToString(digest[:]), ByteStart: 3, ByteEnd: 5, Quote: "é"}},
		Claims: []Claim{
			{ID: "child", Text: "The span covers two bytes.", Requires: []string{"root"}},
			{ID: "root", Text: "The source has an accented character.", Evidence: []string{"e"}},
		},
	}
}

func TestProvenanceExactSpan(t *testing.T) {
	good := provenanceFixture().Evidence[0]
	if err := ValidateEvidence(good); err != nil {
		t.Fatal(err)
	}
	for name, alter := range map[string]func(*Evidence){
		"outside quote changed": func(e *Evidence) { e.Source += "\n" },
		"combining mark":        func(e *Evidence) { e.Quote = "e\u0301" },
		"invalid source encoding": func(e *Evidence) {
			e.Source += "\xff"
			sum := sha256.Sum256([]byte(e.Source))
			e.SHA256 = hex.EncodeToString(sum[:])
		},
		"bisected codepoint":   func(e *Evidence) { e.ByteStart++; e.Quote = e.Source[e.ByteStart:e.ByteEnd] },
		"negative":             func(e *Evidence) { e.ByteStart = -1 },
		"empty":                func(e *Evidence) { e.ByteEnd = e.ByteStart; e.Quote = "" },
		"overflow":             func(e *Evidence) { e.ByteEnd = math.MaxInt },
		"timestamp":            func(e *Evidence) { e.FetchTimestamp = "2025-02-29T12:02:30Z" },
		"uppercase hash":       func(e *Evidence) { e.SHA256 = strings.ToUpper(e.SHA256) },
		"filesystem":           func(e *Evidence) { e.SourceURL = "file:///tmp/evidence" },
		"incomplete authority": func(e *Evidence) { e.SourceURL = "https://:443/x" },
		"bad id":               func(e *Evidence) { e.ID = "a\n" },
	} {
		t.Run(name, func(t *testing.T) {
			e := good
			alter(&e)
			if !errors.Is(ValidateEvidence(e), ErrProvenance) {
				t.Fatal("untrustworthy provenance accepted")
			}
		})
	}
}

func TestClaimGraphValidation(t *testing.T) {
	for name, alter := range map[string]func(*Graph){
		"duplicate node":         func(g *Graph) { g.Claims[0].ID = "e" },
		"unknown source":         func(g *Graph) { g.Claims[1].Evidence = []string{"foreign"} },
		"unknown parent":         func(g *Graph) { g.Claims[0].Requires = []string{"foreign"} },
		"unknown invalidation":   func(g *Graph) { g.Invalidated = []string{"foreign"} },
		"duplicate dependency":   func(g *Graph) { g.Claims[0].Requires = []string{"root", "root"} },
		"self contradiction":     func(g *Graph) { g.Claims[0].Contradicts = []string{"child"} },
		"cycle":                  func(g *Graph) { g.Claims[1].Requires = []string{"child"} },
		"unsupported":            func(g *Graph) { g.Claims[1].Evidence = nil },
		"invalid claim encoding": func(g *Graph) { g.Claims[0].Text = "\xff" },
	} {
		t.Run(name, func(t *testing.T) {
			g := provenanceFixture()
			alter(&g)
			if !errors.Is(ValidateGraph(g), ErrGraph) {
				t.Fatal("invalid graph accepted")
			}
		})
	}
}

func TestVerifyGraphAndGate(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	g := provenanceFixture()
	q := Calibration{Alpha: 0.25, Calibration: []float64{0.75, 0.5, 0.25}, Score: 0.75}
	d, err := Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Abstain || d.Rank != 3 || d.Threshold == nil || *d.Threshold != 0.75 {
		t.Fatal(d, err)
	}
	q.Score = math.Nextafter(0.75, 1)
	d, err = Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Verified {
		t.Fatal(d, err)
	}
	if g.Claims[0].Evidence != nil || g.Invalidated != nil || q.Calibration[0] != 0.75 {
		t.Fatal("mutated caller-owned input")
	}
	q.Alpha = 0.01
	d, err = Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Abstain || d.Rank != 4 || d.Threshold != nil {
		t.Fatal(d, err)
	}
	q.Alpha = 0.25
	g.Claims = append(g.Claims, Claim{ID: "opposing", Text: "No accent.", Evidence: []string{"e"}, Contradicts: []string{"root"}})
	g.Claims[1].Contradicts = []string{"opposing"}
	d, err = Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Contested || len(d.MUS) != 2 || !slices.Contains(d.MUS, "root") || !slices.Contains(d.MUS, "opposing") || d.Rank != 0 {
		t.Fatal(d, err)
	}
	g.Invalidated = []string{"opposing"}
	d, err = Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Verified || len(d.MUS) != 0 {
		t.Fatal(d, err)
	}
	g.Invalidated = []string{"e"}
	d, err = Verify(h, g, "child", q)
	if err != nil || d.Verdict != kernelbridge.Abstain || len(d.Invalidated) != 4 || d.Rank != 0 {
		t.Fatal(d, err)
	}
}

// Fault injection mutates a single kernel response. All other operations
// pass through to the actual bridge.
type corruptCertificate struct {
	kernelbridge.Handle
	operation kernelbridge.Operation
	response  string
}

func (h corruptCertificate) Call(op kernelbridge.Operation, req []byte) ([]byte, error) {
	if h.operation == op {
		return []byte(h.response), nil
	}
	return h.Handle.Call(op, req)
}

func TestVerifyRejectsDishonestKernel(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	q := Calibration{Alpha: 0.5, Calibration: []float64{0.5, 0.5, 0.1}, Score: 0.5}
	g := provenanceFixture()
	check := func(g Graph, op kernelbridge.Operation, s string) {
		t.Helper()
		d, err := Verify(corruptCertificate{h, op, s}, g, "child", q)
		if err == nil || d.Verdict != kernelbridge.Abstain {
			t.Fatal(s, d, err)
		}
	}
	for _, s := range []string{
		`{"threshold":0.5,"rank":2,"accepted":true}`,
		`{"threshold":0.1,"rank":2,"accepted":true}`,
		`{"threshold":0.5,"rank":1,"accepted":false}`,
		`{"threshold":null,"rank":2,"accepted":false}`,
		`{"threshold":0.5,"rank":2}`,
		`{"threshold":0.5,"rank":2,"accepted":false,"accepted":true}`,
	} {
		check(g, kernelbridge.Conformal, s)
	}
	for _, s := range []string{
		`{"invalidated":[],"mus":["child","root"]}`,
		`{"invalidated":["ghost"],"mus":[]}`,
		`{"invalidated":["child"],"mus":[]}`,
		`{"invalidated":[],"mus":null}`,
		`{"invalidated":[],"mus":[],"allow":true}`,
		`{"Invalidated":[],"mus":[]}`,
	} {
		check(g, kernelbridge.Claims, s)
	}
	g.Invalidated = []string{"root"}
	check(g, kernelbridge.Claims, `{"invalidated":["root"],"mus":[]}`)
	g.Invalidated = nil
	g.Claims[1].Contradicts = []string{"child"}
	check(g, kernelbridge.Claims, `{"invalidated":[],"mus":[]}`)
}

func TestVerifyFailClosed(t *testing.T) {
	g := provenanceFixture()
	q := Calibration{Alpha: 0.5, Calibration: []float64{0}, Score: 1}
	for _, bad := range []Calibration{
		{0, []float64{0}, 1},
		{1, []float64{0}, 1},
		{0.5, nil, 1},
		{0.5, []float64{math.NaN()}, 1},
		{0.5, []float64{0}, math.Inf(1)},
	} {
		d, err := Verify(nil, g, "child", bad)
		if !errors.Is(err, ErrCalibration) || d.Verdict != kernelbridge.Abstain {
			t.Fatal(d, err)
		}
	}
	if d, err := Verify(nil, g, "e", q); !errors.Is(err, ErrGraph) || d.Verdict != kernelbridge.Abstain {
		t.Fatal(d, err)
	}
	if d, err := Verify(nil, g, "child", q); err == nil || d.Verdict != kernelbridge.Abstain {
		t.Fatal(d, err)
	}
}
