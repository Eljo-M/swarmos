package verifier

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/url"
	"regexp"
	"slices"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

type Evidence struct {
	ID             string `json:"id"`
	SourceURL      string `json:"source_url"`
	FetchTimestamp string `json:"fetch_timestamp"`
	Source         string `json:"source"`
	SHA256         string `json:"sha256"`
	ByteStart      int    `json:"byte_start"`
	ByteEnd        int    `json:"byte_end"`
	Quote          string `json:"quote"`
}

type Claim struct {
	ID          string   `json:"id"`
	Text        string   `json:"text"`
	Evidence    []string `json:"evidence"`
	Requires    []string `json:"requires"`
	Contradicts []string `json:"contradicts"`
}

type Graph struct {
	Evidence    []Evidence `json:"evidence"`
	Claims      []Claim    `json:"claims"`
	Invalidated []string   `json:"invalidated"`
}

var claimNodeID = regexp.MustCompile("^[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,127}$")
var ErrProvenance = errors.New("verifier: invalid evidence provenance")

// ValidateEvidence checks the complete source digest and the quoted interval
// without normalizing Unicode or line endings. It does not authenticate a URL.
func ValidateEvidence(e Evidence) error {
	if !claimNodeID.MatchString(e.ID) || !utf8.ValidString(e.SourceURL) || len(e.SourceURL) > 4096 ||
		(!strings.HasPrefix(e.SourceURL, "https://") && !strings.HasPrefix(e.SourceURL, "http://")) ||
		strings.IndexFunc(e.SourceURL, unicode.IsSpace) >= 0 {
		return ErrProvenance
	}
	u, err := url.Parse(e.SourceURL)
	if err != nil || u.Hostname() == "" {
		return ErrProvenance
	}
	if _, err := time.Parse("2006-01-02T15:04:05Z", e.FetchTimestamp); err != nil || len(e.FetchTimestamp) != 20 {
		return ErrProvenance
	}
	if e.ByteStart < 0 || e.ByteEnd <= e.ByteStart || e.ByteEnd > len(e.Source) || len(e.Source) > kernelbridge.MaxRequest ||
		!utf8.ValidString(e.Source) || !utf8.ValidString(e.Quote) || e.Source[e.ByteStart:e.ByteEnd] != e.Quote {
		return ErrProvenance
	}
	digest := sha256.Sum256([]byte(e.Source))
	if hex.EncodeToString(digest[:]) != e.SHA256 {
		return ErrProvenance
	}
	return nil
}

var (
	ErrGraph       = errors.New("verifier: invalid claim graph")
	ErrCalibration = errors.New("verifier: invalid calibration")
	ErrCertificate = errors.New("verifier: inconsistent kernel certificate")
)

type Calibration struct {
	Alpha       float64   `json:"alpha"`
	Calibration []float64 `json:"calibration"`
	Score       float64   `json:"score"`
}

type Decision struct {
	Verdict     kernelbridge.Verdict    `json:"verdict"`
	Invalidated []string                `json:"invalidated"`
	MUS         []string                `json:"mus"`
	Rank        int                     `json:"rank"`
	Threshold   *float64                `json:"threshold"`
	ACI         *kernelbridge.ACIResult `json:"aci,omitempty"`
}

func validReferences(ids []string, valid func(string) bool) bool {
	if len(ids) > 8192 {
		return false
	}
	seen := make(map[string]bool, len(ids))
	for _, id := range ids {
		if seen[id] || !valid(id) {
			return false
		}
		seen[id] = true
	}
	return true
}

// ValidateGraph accepts nil Go lists as empty sets. Requires edges are
// directed and acyclic. Contradictions are symmetric even if listed once.
func ValidateGraph(g Graph) error {
	if len(g.Evidence) < 1 || len(g.Evidence) > 4096 || len(g.Claims) < 1 || len(g.Claims) > 4096 {
		return ErrGraph
	}
	evidence := make(map[string]bool, len(g.Evidence))
	claims := make(map[string]Claim, len(g.Claims))
	budget := kernelbridge.MaxRequest
	for _, e := range g.Evidence {
		budget -= len(e.Source) + len(e.Quote) + len(e.SourceURL)
		if budget < 0 {
			return kernelbridge.ErrLimit
		}
		if err := ValidateEvidence(e); err != nil {
			return err
		}
		if evidence[e.ID] {
			return ErrGraph
		}
		evidence[e.ID] = true
	}
	for _, c := range g.Claims {
		if !claimNodeID.MatchString(c.ID) || evidence[c.ID] || claims[c.ID].ID != "" || !utf8.ValidString(c.Text) || len(c.Text) == 0 || utf8.RuneCountInString(c.Text) > 65536 || len(c.Evidence)+len(c.Requires) == 0 {
			return ErrGraph
		}
		budget -= len(c.Text)
		for _, refs := range [][]string{c.Evidence, c.Requires, c.Contradicts} {
			if len(refs) > 8192 {
				return ErrGraph
			}
			for _, id := range refs {
				budget -= len(id) + 2
			}
		}
		if budget < 0 {
			return kernelbridge.ErrLimit
		}
		claims[c.ID] = c
	}
	if !validReferences(g.Invalidated, func(id string) bool { return evidence[id] || claims[id].ID != "" }) {
		return ErrGraph
	}
	for _, c := range g.Claims {
		other := func(id string) bool { return id != c.ID && claims[id].ID != "" }
		if !validReferences(c.Evidence, func(id string) bool { return evidence[id] }) || !validReferences(c.Requires, other) || !validReferences(c.Contradicts, other) {
			return ErrGraph
		}
	}
	state := map[string]uint8{}
	var acyclic func(string) bool
	acyclic = func(id string) bool {
		if state[id] != 0 {
			return state[id] == 2
		}
		state[id] = 1
		for _, p := range claims[id].Requires {
			if !acyclic(p) {
				return false
			}
		}
		state[id] = 2
		return true
	}
	for _, c := range g.Claims {
		if !acyclic(c.ID) {
			return ErrGraph
		}
	}
	return nil
}

func wireGraph(g Graph) Graph {
	nonNil := func(ids []string) []string {
		if ids == nil {
			return []string{}
		}
		return ids
	}
	g.Invalidated = nonNil(g.Invalidated)
	g.Claims = slices.Clone(g.Claims)
	for i := range g.Claims {
		c := &g.Claims[i]
		c.Requires = nonNil(c.Requires)
		c.Evidence = nonNil(c.Evidence)
		c.Contradicts = nonNil(c.Contradicts)
	}
	return g
}

// Check the kernel's proposed certificate locally. On a DAG, closure is
// uniquely characterized by this per-node rule. No second search is needed.
func validateClosure(g Graph, d Decision) bool {
	if d.Invalidated == nil || d.MUS == nil || len(d.MUS) != 0 && len(d.MUS) != 2 {
		return false
	}
	seed := map[string]bool{}
	dead := map[string]bool{}
	for _, id := range g.Invalidated {
		seed[id] = true
	}
	for _, id := range d.Invalidated {
		if dead[id] {
			return false
		}
		dead[id] = true
	}
	remaining := len(dead)
	for _, e := range g.Evidence {
		if dead[e.ID] != seed[e.ID] {
			return false
		}
		if dead[e.ID] {
			remaining--
		}
	}
	hasDead := func(id string) bool { return dead[id] }
	conflict, witness := false, false
	for _, c := range g.Claims {
		required := seed[c.ID] || slices.ContainsFunc(c.Requires, hasDead) || slices.ContainsFunc(c.Evidence, hasDead)
		if dead[c.ID] != required {
			return false
		}
		if required {
			remaining--
			continue
		}
		for _, other := range c.Contradicts {
			if dead[other] {
				continue
			}
			conflict = true
			if len(d.MUS) == 2 && ((c.ID == d.MUS[0] && other == d.MUS[1]) || (c.ID == d.MUS[1] && other == d.MUS[0])) {
				witness = true
			}
		}
	}
	return remaining == 0 && conflict == (len(d.MUS) != 0) && conflict == witness
}

func validCalibration(q Calibration) bool {
	if !(q.Alpha > 0 && q.Alpha < 1 && q.Score >= 0 && q.Score <= 1) || len(q.Calibration) < 1 || len(q.Calibration) > 1048576 {
		return false
	}
	for _, v := range q.Calibration {
		if !(v >= 0 && v <= 1) {
			return false
		}
	}
	return true
}

// Check the order statistic by counting its two tails, without sorting the
// calibration set or silently accepting a more permissive kernel threshold.
func dispatchGate(h kernelbridge.Handle, q Calibration, d *Decision) error {
	var raw map[string]json.RawMessage
	if err := kernelbridge.Invoke(h, kernelbridge.Conformal, q, &raw); err != nil {
		return err
	}
	var accepted *bool
	if len(raw) != 3 || json.Unmarshal(raw["rank"], &d.Rank) != nil || json.Unmarshal(raw["threshold"], &d.Threshold) != nil ||
		json.Unmarshal(raw["accepted"], &accepted) != nil || accepted == nil {
		return ErrCertificate
	}
	n := len(q.Calibration)
	rank, err := kernelbridge.ConformalRank(n, q.Alpha)
	if err != nil || d.Rank != rank {
		return ErrCertificate
	}
	if d.Rank > n {
		if d.Threshold != nil || *accepted {
			return ErrCertificate
		}
		return nil
	}
	if d.Threshold == nil {
		return ErrCertificate
	}
	threshold := *d.Threshold
	below, atMost := 0, 0
	for _, score := range q.Calibration {
		if score < threshold {
			below++
		}
		if score <= threshold {
			atMost++
		}
	}
	if below >= d.Rank || atMost < d.Rank || *accepted != (q.Score > threshold) {
		return ErrCertificate
	}
	if *accepted {
		d.Verdict = kernelbridge.Verified
	}
	return nil
}

// Verify treats a graph as one research question. An invalidated target
// abstains and a surviving conflict blocks verification across this graph.
// The static gate reports rank zero when it was never reached.
func Verify(h kernelbridge.Handle, g Graph, target string, gate Calibration) (Decision, error) {
	fail := Decision{Verdict: kernelbridge.Abstain}
	if err := validateTarget(g, target); err != nil {
		return fail, err
	}
	if !validCalibration(gate) {
		return fail, ErrCalibration
	}
	request, err := json.Marshal(wireGraph(g))
	if err != nil {
		return fail, err
	}
	return decide(h, request, g, target, func(d *Decision) error { return dispatchGate(h, gate, d) })
}

func validateTarget(g Graph, target string) error {
	if err := ValidateGraph(g); err != nil {
		return err
	}
	if !slices.ContainsFunc(g.Claims, func(c Claim) bool { return c.ID == target }) {
		return ErrGraph
	}
	return nil
}

// Always validate the certificate locally, including when the input graph
// carries a valid signature. Only uncontested live targets reach a gate.
func decide(h kernelbridge.Handle, request []byte, g Graph, target string, gate func(*Decision) error) (Decision, error) {
	fail := Decision{Verdict: kernelbridge.Abstain}
	if h == nil {
		return fail, kernelbridge.ErrInvalid
	}
	response, err := h.Call(kernelbridge.Claims, request)
	if err != nil {
		return fail, err
	}
	var raw map[string]json.RawMessage
	if kernelbridge.ValidateObject(response) != nil || json.Unmarshal(response, &raw) != nil {
		return fail, ErrCertificate
	}
	d := fail
	if len(raw) != 2 || json.Unmarshal(raw["invalidated"], &d.Invalidated) != nil || json.Unmarshal(raw["mus"], &d.MUS) != nil || !validateClosure(g, d) {
		return fail, ErrCertificate
	}
	if slices.Contains(d.Invalidated, target) {
		return d, nil
	}
	if len(d.MUS) > 0 {
		d.Verdict = kernelbridge.Contested
		return d, nil
	}
	if err := gate(&d); err != nil {
		return fail, err
	}
	return d, nil
}
