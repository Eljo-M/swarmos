package verifier

import (
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"slices"
	"strings"
	"unicode/utf8"
)

var (
	ErrCounterQuery     = errors.New("red team: invalid query or retrieval limit")
	ErrCounterCollision = errors.New("red team: conflicting node identity")
	ErrCounterCapacity  = errors.New("red team: expanded graph exceeds capacity")
)

// Only the target is visible to a retriever. Other scouts' evidence and
// reputation, votes and intermediate verdicts never enter the query.
type CounterQuery struct {
	TargetID string
	Text     string
	Limit    int
}

type CounterRetriever interface {
	Retrieve(context.Context, CounterQuery) ([]Evidence, error)
}

// CounterCorpus searches local source excerpts in priority order. The
// caller must not mutate the slice during retrieval.
type CounterCorpus []Evidence

const maxCounterResults = 64

// counterForms limits contradiction inference to explicit refutations
// or a single, unqualified copular assertion with its polarity reversed.
// Preserve case, numbers and units. Lexical overlap alone is insufficient.
func counterForms(text string) map[string]bool {
	forms := map[string]bool{}
	if text == "" || strings.ContainsAny(text, "\r\n?") {
		return forms
	}
	text = strings.TrimSuffix(strings.TrimSpace(text), ".")
	if text == "" {
		return forms
	}
	forms["Refuted: "+text] = true
	forms["Not true: "+text] = true
	words := strings.Fields(text)
	if len(words) < 3 || strings.Join(words, " ") != text || strings.ContainsAny(text, ",;:!\"()") {
		return forms
	}
	verb := -1
	for i, w := range words {
		switch strings.ToLower(w) {
		case "is", "are", "was", "were":
			if verb >= 0 || i == 0 || i == len(words)-1 {
				return forms
			}
			verb = i
		case "or", "and", "if", "unless", "that", "but", "notwithstanding", "because", "either", "neither", "only", "never", "no", "all", "some", "every", "any", "most", "few", "more", "less", "refuted":
			return forms
		case "not":
			if verb < 0 || i != verb+1 || w != "not" || i == len(words)-1 {
				return forms
			}
		}
	}
	if verb < 0 {
		return forms
	}
	if words[verb+1] == "not" {
		words = slices.Delete(words, verb+1, verb+2)
	} else {
		words = slices.Insert(words, verb+1, "not")
	}
	forms[strings.Join(words, " ")] = true
	return forms
}

func counterMatch(forms map[string]bool, e Evidence) bool {
	// A snippet cut out of a longer statement could hide a preceding
	// qualification, a negation or a trailing question mark.
	if e.ByteStart < 0 || e.ByteEnd <= e.ByteStart || e.ByteEnd > len(e.Source) {
		return false
	}
	if e.ByteStart > 0 && e.Source[e.ByteStart-1] != '\n' {
		return false
	}
	if tail := e.Source[e.ByteEnd:]; tail != "" && !strings.HasPrefix(tail, "\n") && !strings.HasPrefix(tail, "\r\n") {
		return false
	}
	return forms[strings.TrimSuffix(e.Quote, ".")]
}

func (corpus CounterCorpus) Retrieve(ctx context.Context, q CounterQuery) ([]Evidence, error) {
	if ctx == nil || !claimNodeID.MatchString(q.TargetID) || !utf8.ValidString(q.Text) || q.Text == "" || utf8.RuneCountInString(q.Text) > 65536 || q.Limit < 1 || q.Limit > maxCounterResults {
		return nil, ErrCounterQuery
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	forms := counterForms(q.Text)
	hits := make([]Evidence, 0, q.Limit)
	seen := make(map[string]bool)
	for _, e := range corpus {
		if err := ctx.Err(); err != nil {
			return nil, err
		}
		if !counterMatch(forms, e) {
			continue
		}
		if err := ValidateEvidence(e); err != nil {
			return nil, err
		}
		if seen[e.SHA256] {
			continue
		}
		seen[e.SHA256] = true
		hits = append(hits, e)
		if len(hits) == q.Limit {
			break
		}
	}
	return hits, nil
}

func redTeamTargets(g Graph) map[string]bool {
	// Avoid disclosing a stale claim to the retriever even if the invalidated
	// node is several dependency edges upstream.
	children := map[string][]string{}
	for _, c := range g.Claims {
		for _, parents := range [][]string{c.Requires, c.Evidence} {
			for _, p := range parents {
				children[p] = append(children[p], c.ID)
			}
		}
	}
	suppressed := map[string]bool{}
	queue := slices.Clone(g.Invalidated)
	for _, id := range queue {
		suppressed[id] = true
	}
	for len(queue) > 0 {
		next := queue[0]
		queue = queue[1:]
		for _, id := range children[next] {
			if !suppressed[id] {
				suppressed[id] = true
				queue = append(queue, id)
			}
		}
	}
	return suppressed
}

// RedTeam performs one bounded pass over the original claims. A valid
// contradiction adds a new evidence-backed claim and two opposing edges,
// never an automatic verdict. Errors leave the input graph untouched.
func RedTeam(ctx context.Context, g Graph, r CounterRetriever, perClaim int) (Graph, error) {
	if ctx == nil || r == nil || perClaim < 1 || perClaim > maxCounterResults {
		return Graph{}, ErrCounterQuery
	}
	if err := ctx.Err(); err != nil {
		return Graph{}, err
	}
	if err := ValidateGraph(g); err != nil {
		return Graph{}, err
	}
	suppressed := redTeamTargets(g)
	out := Graph{Evidence: slices.Clone(g.Evidence), Invalidated: append([]string{}, g.Invalidated...), Claims: slices.Clone(g.Claims)}
	evidence := map[string]Evidence{}
	disputed := map[string]bool{}
	for _, e := range g.Evidence {
		evidence[e.ID] = e
		if suppressed[e.ID] {
			disputed[e.SHA256] = true
		}
	}
	claims := map[string]int{}
	for i, c := range g.Claims {
		claims[c.ID] = i
		out.Claims[i].Requires = append([]string{}, c.Requires...)
		out.Claims[i].Evidence = append([]string{}, c.Evidence...)
		out.Claims[i].Contradicts = append([]string{}, c.Contradicts...)
	}
	for i, c := range g.Claims {
		if err := ctx.Err(); err != nil {
			return Graph{}, err
		}
		if suppressed[c.ID] {
			continue
		}
		hits, err := r.Retrieve(ctx, CounterQuery{TargetID: c.ID, Text: c.Text, Limit: perClaim})
		if err != nil {
			return Graph{}, fmt.Errorf("red team query %s: %w", c.ID, err)
		}
		if err := ctx.Err(); err != nil {
			return Graph{}, err
		}
		if len(hits) > perClaim {
			return Graph{}, ErrCounterQuery
		}
		forms := counterForms(c.Text)
		seen := map[string]bool{}
		for _, e := range hits {
			if err := ValidateEvidence(e); err != nil {
				return Graph{}, err
			}
			if disputed[e.SHA256] || !counterMatch(forms, e) || seen[e.SHA256] {
				continue
			}
			if _, ok := claims[e.ID]; ok {
				return Graph{}, ErrCounterCollision
			}
			previous, exists := evidence[e.ID]
			if exists && previous != e {
				return Graph{}, ErrCounterCollision
			}
			seen[e.SHA256] = true
			// A mirror of the same source cannot manufacture a second challenge.
			id := fmt.Sprintf("counter:%x", sha256.Sum256([]byte(c.ID+"\x00"+e.SHA256)))
			if j, ok := claims[id]; ok {
				old := out.Claims[j]
				if old.Text != e.Quote || len(old.Evidence) != 1 || evidence[old.Evidence[0]].SHA256 != e.SHA256 || !slices.Contains(old.Contradicts, c.ID) || !slices.Contains(out.Claims[i].Contradicts, id) {
					return Graph{}, ErrCounterCollision
				}
				continue
			}
			if _, ok := evidence[id]; ok || id == e.ID {
				return Graph{}, ErrCounterCollision
			}
			if len(out.Claims) >= 4096 || (!exists && len(out.Evidence) >= 4096) {
				return Graph{}, ErrCounterCapacity
			}
			if !exists {
				out.Evidence = append(out.Evidence, e)
				evidence[e.ID] = e
			}
			claims[id] = len(out.Claims)
			out.Claims[i].Contradicts = append(out.Claims[i].Contradicts, id)
			out.Claims = append(out.Claims, Claim{ID: id, Text: e.Quote, Evidence: []string{e.ID}, Requires: []string{}, Contradicts: []string{c.ID}})
		}
	}
	if err := ValidateGraph(out); err != nil {
		return Graph{}, err
	}
	return out, nil
}
