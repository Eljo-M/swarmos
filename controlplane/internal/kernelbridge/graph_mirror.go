//go:build !linux || nocgo || !cgo

package kernelbridge

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"net/url"
	"slices"
	"strings"
	"time"
	"unicode/utf8"
)

func mirrorClaims(b []byte) ([]byte, error) {
	var q struct {
		Evidence, Claims []json.RawMessage
		Invalidated      []string
	}
	if !fields(b, &q, "claims", "evidence", "invalidated") || !namesOK(q.Invalidated, idPattern, 8192) || len(q.Evidence) < 1 || len(q.Evidence) > 4096 || len(q.Claims) < 1 || len(q.Claims) > 4096 {
		return nil, ErrInvalid
	}
	type claim struct {
		ID, Text                        string
		Evidence, Requires, Contradicts []string
	}
	evidence := map[string]bool{}
	nodes := map[string]claim{}
	ids := []string{}
	for _, raw := range q.Evidence {
		var e struct {
			ID, Source, SHA256, Quote string
			URL                       string `json:"source_url"`
			Timestamp                 string `json:"fetch_timestamp"`
			Start                     int    `json:"byte_start"`
			End                       int    `json:"byte_end"`
		}
		if !fields(raw, &e, "id", "source", "sha256", "quote", "source_url", "fetch_timestamp", "byte_start", "byte_end") || !idPattern.MatchString(e.ID) || evidence[e.ID] {
			return nil, ErrInvalid
		}
		u, err := url.Parse(e.URL)
		if err != nil || u.Hostname() == "" || !(u.Scheme == "https" || u.Scheme == "http") || len(e.URL) > 4096 || strings.ContainsAny(e.URL, " \r\n\t") {
			return nil, ErrInvalid
		}
		if _, err := time.Parse("2006-01-02T15:04:05Z", e.Timestamp); err != nil || len(e.Timestamp) != 20 {
			return nil, ErrInvalid
		}
		if e.Start < 0 || e.Start >= e.End || e.End > len(e.Source) || e.Source[e.Start:e.End] != e.Quote || fmt.Sprintf("%x", sha256.Sum256([]byte(e.Source))) != e.SHA256 {
			return nil, ErrInvalid
		}
		evidence[e.ID] = true
	}
	for _, raw := range q.Claims {
		var c claim
		if !fields(raw, &c, "id", "text", "evidence", "requires", "contradicts") || !idPattern.MatchString(c.ID) || evidence[c.ID] || nodes[c.ID].ID != "" || c.Text == "" || utf8.RuneCountInString(c.Text) > 65536 || len(c.Evidence)+len(c.Requires) == 0 {
			return nil, ErrInvalid
		}
		for _, set := range [][]string{c.Evidence, c.Requires, c.Contradicts} {
			if !namesOK(set, idPattern, 8192) {
				return nil, ErrInvalid
			}
		}
		nodes[c.ID] = c
		ids = append(ids, c.ID)
	}
	edges := map[string][]string{}
	indegree := map[string]int{}
	queue := []string{}
	for _, id := range ids {
		c := nodes[id]
		for _, e := range c.Evidence {
			if !evidence[e] {
				return nil, ErrInvalid
			}
			edges[e] = append(edges[e], id)
		}
		for _, p := range c.Requires {
			if nodes[p].ID == "" {
				return nil, ErrInvalid
			}
			edges[p] = append(edges[p], id)
			indegree[id]++
		}
		for _, other := range c.Contradicts {
			if other == id || nodes[other].ID == "" {
				return nil, ErrInvalid
			}
		}
		if indegree[id] == 0 {
			queue = append(queue, id)
		}
	}
	for i := 0; i < len(queue); i++ {
		for _, id := range edges[queue[i]] {
			indegree[id]--
			if indegree[id] == 0 {
				queue = append(queue, id)
			}
		}
	}
	if len(queue) != len(nodes) {
		return nil, ErrInvalid
	}
	dead := map[string]bool{}
	for _, id := range q.Invalidated {
		if !evidence[id] && nodes[id].ID == "" {
			return nil, ErrInvalid
		}
		dead[id] = true
	}
	for i := 0; i < len(q.Invalidated); i++ {
		for _, child := range edges[q.Invalidated[i]] {
			if !dead[child] {
				dead[child] = true
				q.Invalidated = append(q.Invalidated, child)
			}
		}
	}
	mus := []string{}
	for _, id := range ids {
		if dead[id] {
			continue
		}
		for _, other := range nodes[id].Contradicts {
			if !dead[other] {
				mus = []string{id, other}
				break
			}
		}
		if len(mus) != 0 {
			break
		}
	}
	return json.Marshal(map[string]any{"invalidated": q.Invalidated, "mus": mus})
}

// The portable path accepts identical revisions and independent edits to
// stable lines. Shape changes with multiple writers require structural review.
func mirrorMerge(b []byte) ([]byte, error) {
	var q struct {
		Language, Base string
		Variants       []json.RawMessage
	}
	if !fields(b, &q, "language", "base", "variants") || !slices.Contains([]string{"go", "cpp", "python", "js"}, q.Language) || len(q.Variants) < 2 || len(q.Variants) > 64 {
		return nil, ErrInvalid
	}
	seen := map[string]bool{}
	writers := []string{}
	sources := []string{}
	for _, raw := range q.Variants {
		var v struct{ ID, Source string }
		if !fields(raw, &v, "id", "source") || !idPattern.MatchString(v.ID) || seen[v.ID] {
			return nil, ErrInvalid
		}
		seen[v.ID] = true
		if v.Source != q.Base && !slices.Contains(sources, v.Source) {
			writers = append(writers, v.ID)
			sources = append(sources, v.Source)
		}
	}
	success := func(s string) ([]byte, error) { return json.Marshal(map[string]any{"merged": s, "conflicts": []any{}}) }
	conflict := func(symbol string) ([]byte, error) {
		return json.Marshal(map[string]any{"merged": nil, "conflicts": []any{map[string]any{"symbol": symbol, "reason": "overlapping edits", "variants": writers}}})
	}
	if len(sources) == 0 {
		return success(q.Base)
	}
	if len(sources) == 1 {
		return success(sources[0])
	}
	base := strings.Split(q.Base, "\n")
	merged := slices.Clone(base)
	for _, src := range sources {
		lines := strings.Split(src, "\n")
		if len(lines) != len(base) {
			return conflict("document")
		}
		for i, line := range lines {
			if line == base[i] {
				continue
			}
			if merged[i] != base[i] && merged[i] != line {
				return conflict(fmt.Sprintf("line:%d", i+1))
			}
			merged[i] = line
		}
	}
	return success(strings.Join(merged, "\n"))
}
