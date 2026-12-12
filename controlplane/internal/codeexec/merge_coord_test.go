package codeexec

import (
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"strings"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

// Compile the fixture with Go's type checker and test its evaluated
// constant without loading imports or executing a generated program.
func mergeChecks(want string, calls *string) MergeGate {
	var pkg *types.Package
	return MergeGate{
		Compile: func(ctx context.Context, s string) error {
			*calls += "C"
			fset := token.NewFileSet()
			f, e := parser.ParseFile(fset, "test.go", s, 0)
			if e != nil {
				return e
			}
			pkg, e = (&types.Config{}).Check("fixture", fset, []*ast.File{f}, nil)
			return e
		},
		Test: func(ctx context.Context, s string) error {
			*calls += "T"
			v, ok := pkg.Scope().Lookup("Answer").(*types.Const)
			if !ok || v.Val().ExactString() != want {
				return errors.New("unexpected answer")
			}
			return nil
		},
	}
}
func TestMergeGoIndependentWriters(t *testing.T) {
	const base = "//go:build example\n\npackage p\n\n// A is the first term.\nconst A = 10\nconst B = 20\nconst Answer = A + B\ntype T int\nfunc (t T) Read() int {return A}"
	q := MergeRequest{"go", base, []Variant{
		{"alpha", strings.Replace(base, "10", "12", 1)},
		{"beta", strings.Replace(base, "20", "30", 1)},
		{"gamma", strings.Replace(base, "return A", "return B", 1)},
		{"delta", strings.Replace(base, "10", "12", 1)},
	}}
	var calls string
	r, e := Merge(context.Background(), nil, q, mergeChecks("42", &calls))
	if e != nil || calls != "CT" || r.Attempts != 1 || r.SHA256 != fmt.Sprintf("%x", sha256.Sum256([]byte(r.Source))) {
		t.Fatal(r, e, calls)
	}
	for _, s := range []string{"//go:build example", "// A is the first term.", "return B", "A = 12", "B = 30"} {
		if !strings.Contains(r.Source, s) {
			t.Fatal(r.Source)
		}
	}
}

func TestMergeDeleteVsEditAndResolution(t *testing.T) {
	q := MergeRequest{"go", "package p; const Answer = 1", []Variant{
		{"a", "package p"}, {"b", "package p; const Answer = 42"},
	}}
	var calls string
	gate := mergeChecks("42", &calls)
	r, e := Merge(context.Background(), nil, q, gate)
	if !errors.Is(e, ErrMergeConflict) || len(r.Conflicts) != 1 || r.Conflicts[0].Symbol != "symbol:Answer" || r.Source != "" || calls != "" {
		t.Fatal(r, e, calls)
	}
	gate.MaxResolutions = 2
	gate.Resolve = func(ctx context.Context, f MergeFailure) (string, error) {
		switch f.Stage {
		case "merge":
			return "package p; const Answer=9", nil
		case "test":
			return "package p; const Answer=42", nil
		default:
			t.Fatal(f)
		}
		return "", nil
	}
	r, e = Merge(context.Background(), nil, q, gate)
	if e != nil || calls != "CTCT" || r.Attempts != 2 || r.Source != "package p; const Answer=42" {
		t.Fatal(r, e, calls)
	}
}
func TestMergeBoundedGates(t *testing.T) {
	ctx := context.Background()
	base := "package p;const Answer = A; const A=1"
	q := MergeRequest{"go", base, []Variant{{"left", "package p; const Answer=A"}, {"right", base}}}
	var calls string
	gate := mergeChecks("42", &calls)
	gate.MaxResolutions = 2
	gate.Resolve = func(_ context.Context, f MergeFailure) (string, error) {
		if f.Stage != "compile" {
			t.Fatal(f)
		}
		return f.Candidate, nil
	}
	r, e := Merge(ctx, nil, q, gate)
	if !errors.Is(e, ErrMergeCycle) || calls != "C" || r.Source != "" || r.SHA256 != "" {
		t.Fatal(r, e, calls)
	}
	calls = ""
	gate.Resolve = func(_ context.Context, f MergeFailure) (string, error) {
		return fmt.Sprintf("package p; const Answer=%d", len(calls)), nil
	}
	r, e = Merge(ctx, nil, q, gate)
	if e == nil || calls != "CCTCT" || r.Attempts != 3 || r.Source != "" || r.SHA256 != "" {
		t.Fatal(r, e, calls)
	}
	gate.Test = nil
	if _, e = Merge(ctx, nil, q, gate); !errors.Is(e, ErrMergeInput) {
		t.Fatal(e)
	}
	q.Variants[1].ID = "left"
	if _, e = Merge(ctx, nil, q, mergeChecks("42", &calls)); !errors.Is(e, ErrMergeInput) {
		t.Fatal(e)
	}
}
func TestMergeCanceledBetweenGates(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	const base = "package p; const Answer=42"
	q := MergeRequest{"go", base, []Variant{{"a", base}, {"b", base}}}
	var calls string
	gate := mergeChecks("42", &calls)
	compile := gate.Compile
	gate.Compile = func(ctx context.Context, s string) error { cancel(); return compile(ctx, s) }
	r, e := Merge(ctx, nil, q, gate)
	if !errors.Is(e, context.Canceled) || calls != "C" || r.Source != "" {
		t.Fatal(r, e, calls)
	}
}

type mergeMalformed string

func (m mergeMalformed) Call(kernelbridge.Operation, []byte) ([]byte, error) { return []byte(m), nil }
func (m mergeMalformed) Close()                                              {}
func TestMergeKernelWire(t *testing.T) {
	h, e := kernelbridge.Open(t.TempDir())
	if e != nil {
		t.Fatal(e)
	}
	defer h.Close()
	q := MergeRequest{"python", "x = 1\ny = 2\n", []Variant{{"left", "x = 3\ny = 2\n"}, {"right", "x = 1\ny = 4\n"}}}
	var calls string
	gate := MergeGate{
		Compile: func(_ context.Context, s string) error {
			calls += "C"
			if !strings.HasPrefix(s, "x = 3\n") {
				return errors.New("invalid assignment")
			}
			return nil
		},
		Test: func(_ context.Context, s string) error {
			calls += "T"
			if s != "x = 3\ny = 4\n" {
				return errors.New("wrong output")
			}
			return nil
		},
	}
	r, e := Merge(context.Background(), h, q, gate)
	if e != nil || r.Source == "" || calls != "CT" {
		t.Fatal(r, e, calls)
	}
	for _, reply := range []string{
		`{"merged":null,"conflicts":[]}`,
		`{"merged":"text","conflicts":null}`,
		`{"conflicts":[{"symbol":"y","reason":"edit","variants":["left","right"]}]}`,
		`{"merged":null,"conflicts":[{"symbol":"y","reason":"edit","variants":["left","forged"]}]}`,
		`{"merged":null,"conflicts":[{"symbol":"y","reason":"edit","variants":["left","left"]}]}`,
	} {
		r, e = Merge(context.Background(), mergeMalformed(reply), q, gate)
		if !errors.Is(e, ErrMergeResponse) || r.Source != "" || calls != "CT" {
			t.Fatal(r, e, calls)
		}
	}
}
