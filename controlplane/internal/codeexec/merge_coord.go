package codeexec

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/format"
	"go/parser"
	"go/token"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"unicode/utf8"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

type Variant struct {
	ID     string `json:"id"`
	Source string `json:"source"`
}
type MergeRequest struct {
	Language string    `json:"language"`
	Base     string    `json:"base"`
	Variants []Variant `json:"variants"`
}
type Conflict struct {
	Symbol   string   `json:"symbol"`
	Reason   string   `json:"reason"`
	Variants []string `json:"variants"`
}

type MergeFailure struct {
	Stage     string
	Candidate string
	Conflicts []Conflict
	Cause     error
}

// Compile and Test are mandatory, trusted host callbacks. They must build
// and test the supplied immutable bytes in an isolated workspace. A resolver
// may suggest a new candidate, but it cannot waive either check.
type MergeGate struct {
	Compile, Test  func(context.Context, string) error
	Resolve        func(context.Context, MergeFailure) (string, error)
	MaxResolutions int
}
type MergeResult struct {
	Source    string     `json:"source,omitempty"`
	SHA256    string     `json:"sha256,omitempty"`
	Attempts  int        `json:"attempts"`
	Conflicts []Conflict `json:"conflicts,omitempty"`
}

var (
	ErrMergeInput    = errors.New("merge: invalid request or gate")
	ErrMergeConflict = errors.New("merge: incompatible revisions")
	ErrMergeResponse = errors.New("merge: malformed kernel response")
	ErrMergeCycle    = errors.New("merge: repeated candidate")
	mergeID          = regexp.MustCompile("^[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,127}$")
)

func validSource(s string) bool { return len(s) <= kernelbridge.MaxRequest && utf8.ValidString(s) }

func validateMerge(q MergeRequest) error {
	if !slices.Contains([]string{"cpp", "go", "python", "js"}, q.Language) || !validSource(q.Base) || len(q.Variants) < 2 || len(q.Variants) > 64 {
		return ErrMergeInput
	}
	seen := map[string]bool{}
	size := len(q.Base)
	for _, v := range q.Variants {
		size += len(v.Source)
		if size > kernelbridge.MaxRequest || !validSource(v.Source) || !mergeID.MatchString(v.ID) || seen[v.ID] {
			return ErrMergeInput
		}
		seen[v.ID] = true
	}
	b, e := json.Marshal(q)
	if e != nil || len(b) > kernelbridge.MaxRequest {
		return ErrMergeInput
	}
	return nil
}

func wireMerge(h kernelbridge.Handle, q MergeRequest) (string, []Conflict, error) {
	var obj map[string]json.RawMessage
	if err := kernelbridge.Invoke(h, kernelbridge.Merge, q, &obj); err != nil {
		return "", nil, err
	}
	var c []Conflict
	var src *string
	dec := json.NewDecoder(bytes.NewReader(obj["conflicts"]))
	dec.DisallowUnknownFields()
	if len(obj) != 2 || dec.Decode(&c) != nil || c == nil || len(c) > 4096 || json.Unmarshal(obj["merged"], &src) != nil || (src == nil) != (len(c) > 0) {
		return "", nil, ErrMergeResponse
	}
	if src != nil {
		if !validSource(*src) {
			return "", nil, ErrMergeResponse
		}
		return *src, nil, nil
	}
	known := map[string]bool{}
	for _, v := range q.Variants {
		known[v.ID] = true
	}
	for _, x := range c {
		if x.Reason == "" || x.Symbol == "" || utf8.RuneCountInString(x.Symbol) > 4096 || utf8.RuneCountInString(x.Reason) > 4096 || len(x.Variants) < 2 || len(x.Variants) > len(known) {
			return "", nil, ErrMergeResponse
		}
		seen := map[string]bool{}
		for _, id := range x.Variants {
			if !known[id] || seen[id] {
				return "", nil, ErrMergeResponse
			}
			seen[id] = true
		}
	}
	return "", c, nil
}

type goRevision struct {
	order  []string
	chunks map[string]string
}

// Method receivers are keyed by their declared type even if an edit changes
// pointer syntax, receiver name or generic parameter names.
func receiverName(expr ast.Expr) string {
	for {
		switch x := expr.(type) {
		case *ast.Ident:
			return x.Name
		case *ast.StarExpr:
			expr = x.X
		case *ast.IndexExpr:
			expr = x.X
		case *ast.IndexListExpr:
			expr = x.X
		case *ast.ParenExpr:
			expr = x.X
		default:
			return ""
		}
	}
}

func declarationKey(d ast.Decl) (string, error) {
	switch node := d.(type) {
	case *ast.FuncDecl:
		if node.Recv == nil {
			return "symbol:" + node.Name.Name, nil
		}
		if len(node.Recv.List) != 1 {
			return "", ErrMergeInput
		}
		recv := receiverName(node.Recv.List[0].Type)
		if recv == "" {
			return "", ErrMergeInput
		}
		return "method:" + recv + "." + node.Name.Name, nil
	case *ast.GenDecl:
		names := []string{}
		for _, spec := range node.Specs {
			switch s := spec.(type) {
			case *ast.ValueSpec:
				for _, name := range s.Names {
					names = append(names, name.Name)
				}
			case *ast.TypeSpec:
				names = append(names, s.Name.Name)
			case *ast.ImportSpec:
				name, e := strconv.Unquote(s.Path.Value)
				if e != nil {
					return "", e
				}
				names = append(names, strconv.Quote(name))
			}
		}
		if node.Tok == token.IMPORT {
			return "imports:" + strings.Join(names, ","), nil
		}
		return "symbol:" + strings.Join(names, ","), nil
	}
	return "", ErrMergeInput
}

func parseRevision(s string) (goRevision, error) {
	rev := goRevision{chunks: map[string]string{}}
	formatted, err := format.Source([]byte(s))
	if err != nil {
		return rev, err
	}
	set := token.NewFileSet()
	f, err := parser.ParseFile(set, "source.go", formatted, parser.ParseComments|parser.SkipObjectResolution)
	if err != nil {
		return rev, err
	}
	// Preserve leading doc comments, compiler directives and inline comments
	// with their declaration. Ambiguous repeated keys fail closed.
	start := 0
	previous := "package"
	store := func(end int) {
		rev.chunks[previous] = strings.TrimSpace(string(formatted[start:end]))
		rev.order = append(rev.order, previous)
		start = end
	}
	for _, d := range f.Decls {
		key, e := declarationKey(d)
		if e != nil {
			return rev, e
		}
		pos := d.Pos()
		switch x := d.(type) {
		case *ast.FuncDecl:
			if x.Doc != nil {
				pos = x.Doc.Pos()
			}
		case *ast.GenDecl:
			if x.Doc != nil {
				pos = x.Doc.Pos()
			}
		}
		store(set.PositionFor(pos, false).Offset)
		if _, found := rev.chunks[key]; found {
			return rev, fmt.Errorf("%w: ambiguous Go declaration %s", ErrMergeInput, key)
		}
		previous = key
	}
	store(len(formatted))
	return rev, nil
}

// goMerge compares whole AST declarations against the same base. Deleting a
// declaration and editing it are incompatible writes. Branch order constraints
// are combined with a stable topological sort to preserve initializer order.
func goMerge(ctx context.Context, q MergeRequest) (string, []Conflict, error) {
	base, e := parseRevision(q.Base)
	if e != nil {
		return "", nil, e
	}
	allIDs := make([]string, len(q.Variants))
	revisions := make([]goRevision, len(q.Variants))
	keys := slices.Clone(base.order)
	known := map[string]bool{}
	for _, key := range keys {
		known[key] = true
	}
	for i, v := range q.Variants {
		if err := ctx.Err(); err != nil {
			return "", nil, err
		}
		allIDs[i] = v.ID
		r, e := parseRevision(v.Source)
		if e != nil {
			return "", nil, fmt.Errorf("variant %q: %w", v.ID, e)
		}
		revisions[i] = r
		for _, key := range r.order {
			if !known[key] {
				known[key] = true
				keys = append(keys, key)
			}
		}
	}
	chosen := map[string]string{}
	var conflicts []Conflict
	for _, key := range keys {
		original := base.chunks[key]
		value := original
		var writers []string
		conflict := false
		for i, r := range revisions {
			edit := r.chunks[key]
			if edit == original {
				continue
			}
			if len(writers) > 0 && edit != value {
				conflict = true
			}
			value = edit
			writers = append(writers, allIDs[i])
		}
		if conflict {
			conflicts = append(conflicts, Conflict{key, "different edits to one declaration", writers})
			if len(conflicts) >= 4096 {
				break
			}
		}
		if value != "" {
			chosen[key] = value
		}
	}
	if len(conflicts) > 0 {
		return "", conflicts, nil
	}
	edges := map[string][]string{}
	degree := map[string]int{}
	for _, r := range revisions {
		prev := ""
		for _, k := range r.order {
			if chosen[k] == "" {
				continue
			}
			if prev != "" && !slices.Contains(edges[prev], k) {
				edges[prev] = append(edges[prev], k)
				degree[k]++
			}
			prev = k
		}
	}
	var order []string
	for _, k := range keys {
		if chosen[k] != "" && degree[k] == 0 {
			order = append(order, k)
		}
	}
	chunks := make([]string, 0, len(chosen))
	for i := 0; i < len(order); i++ {
		k := order[i]
		chunks = append(chunks, chosen[k])
		for _, child := range edges[k] {
			degree[child]--
			if degree[child] == 0 {
				order = append(order, child)
			}
		}
	}
	if len(chunks) != len(chosen) {
		return "", []Conflict{{"file", "incompatible declaration order", allIDs}}, nil
	}
	src, err := format.Source([]byte(strings.Join(chunks, "\n\n") + "\n"))
	if err != nil {
		return "", []Conflict{{"file", "merged syntax is invalid", allIDs}}, nil
	}
	return string(src), nil, nil
}

func Merge(ctx context.Context, h kernelbridge.Handle, q MergeRequest, gate MergeGate) (MergeResult, error) {
	var result MergeResult
	if ctx == nil || gate.Compile == nil || gate.Test == nil || gate.MaxResolutions < 0 || gate.MaxResolutions > 2 || (gate.MaxResolutions > 0 && gate.Resolve == nil) {
		return result, ErrMergeInput
	}
	if err := ctx.Err(); err != nil {
		return result, err
	}
	if err := validateMerge(q); err != nil {
		return result, err
	}
	build := wireMerge
	if q.Language == "go" {
		build = func(_ kernelbridge.Handle, r MergeRequest) (string, []Conflict, error) { return goMerge(ctx, r) }
	}
	candidate, conflicts, err := build(h, q)
	if err != nil {
		return result, err
	}
	result.Conflicts = conflicts
	tried := map[[32]byte]bool{}
	for round := 0; ; round++ {
		if err := ctx.Err(); err != nil {
			return result, err
		}
		failure := MergeFailure{Stage: "merge", Conflicts: conflicts, Cause: ErrMergeConflict}
		if len(conflicts) == 0 {
			if !validSource(candidate) {
				return result, ErrMergeInput
			}
			digest := sha256.Sum256([]byte(candidate))
			if tried[digest] {
				return result, ErrMergeCycle
			}
			tried[digest] = true
			result.Attempts++
			failure = MergeFailure{Stage: "compile", Candidate: candidate}
			if q.Language == "go" {
				_, failure.Cause = parser.ParseFile(token.NewFileSet(), "candidate.go", candidate, parser.SkipObjectResolution)
			}
			if failure.Cause == nil {
				failure.Cause = gate.Compile(ctx, candidate)
			}
			if err := ctx.Err(); err != nil {
				return result, err
			}
			if failure.Cause == nil {
				failure.Stage = "test"
				failure.Cause = gate.Test(ctx, candidate)
			}
			if err := ctx.Err(); err != nil {
				return result, err
			}
			if failure.Cause == nil {
				result.Source = candidate
				result.SHA256 = hex.EncodeToString(digest[:])
				return result, nil
			}
		}
		if round >= gate.MaxResolutions {
			return result, fmt.Errorf("%s gate: %w", failure.Stage, failure.Cause)
		}
		candidate, err = gate.Resolve(ctx, failure)
		if err != nil {
			return result, err
		}
		conflicts = nil
	}
}
