// Package codeexec coordinates executable assertions with the kernel jail.
package codeexec

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"math/big"
	"regexp"
	"strings"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

type ClaimKind string

const (
	Numeric      ClaimKind = "numeric"
	Statistic    ClaimKind = "statistic"
	Conversion   ClaimKind = "conversion"
	DateDelta    ClaimKind = "date_delta"
	Expression   ClaimKind = "expression"
	VerifiedExec           = "VERIFIED_EXEC"
	RefutedExec            = "REFUTED_EXEC"
)

var (
	ErrClaim        = errors.New("invalid executable claim")
	ErrExecution    = errors.New("assertion failed to execute")
	ErrReceipt      = errors.New("invalid execution receipt")
	decimal         = regexp.MustCompile("^[+-]?[0-9]+([.][0-9]+)?$")
	expressionChars = regexp.MustCompile("^[a-zA-Z0-9_()+*/. \t-]+$")
	receiptDigest   = regexp.MustCompile("^[0-9a-f]{64}$")
)

// Claim uses decimal strings throughout. Tolerance is absolute and defaults
// to zero. A date delta is the second calendar date minus the first, in days.
type Claim struct {
	Kind       ClaimKind         `json:"kind"`
	Values     []string          `json:"values,omitempty"`
	Expected   string            `json:"expected"`
	Tolerance  string            `json:"tolerance,omitempty"`
	Statistic  string            `json:"statistic,omitempty"`
	From       string            `json:"from,omitempty"`
	To         string            `json:"to,omitempty"`
	Expression string            `json:"expression,omitempty"`
	Variables  map[string]string `json:"variables,omitempty"`
}

// Assertion is a wire request for inspection or reproducibility. VerifyClaim
// accepts only a Claim, so a caller cannot substitute arbitrary argv.
type Assertion struct {
	Argv      []string `json:"argv"`
	TimeoutMS int      `json:"timeout_ms"`
}

type Execution struct {
	Verdict       string `json:"verdict"`
	Receipt       string `json:"receipt"`
	RequestSHA256 string `json:"request_sha256"`
}

func literal(s string) (string, error) {
	if len(s) > 64 || !decimal.MatchString(s) {
		return "", ErrClaim
	}
	n, ok := new(big.Rat).SetString(s)
	if !ok {
		return "", ErrClaim
	}
	return "F(" + n.Num().String() + "," + n.Denom().String() + ")", nil
}

// codeExpression compiles a small expression language to rational operations.
// No names, source text, calls or member accesses are passed to Python.
func codeExpression(source string, vars map[string]string) (string, error) {
	if len(source) > 512 || len(vars) > 32 || !expressionChars.MatchString(source) || strings.Contains(source, "//") || strings.Contains(source, "/*") {
		return "", ErrClaim
	}
	e, err := parser.ParseExpr(source)
	if err != nil {
		return "", ErrClaim
	}
	used := map[string]bool{}
	budget := 128
	var visit func(ast.Expr, int) (string, error)
	visit = func(e ast.Expr, depth int) (string, error) {
		budget--
		if budget < 0 || depth > 32 {
			return "", ErrClaim
		}
		switch n := e.(type) {
		case *ast.BasicLit:
			if n.Kind != token.INT && n.Kind != token.FLOAT {
				return "", ErrClaim
			}
			if len(n.Value) > 1 && n.Value[0] == '0' && n.Value[1] != '.' {
				return "", ErrClaim
			}
			return literal(n.Value)
		case *ast.Ident:
			used[n.Name] = true
			return literal(vars[n.Name])
		case *ast.ParenExpr:
			return visit(n.X, depth+1)
		case *ast.UnaryExpr:
			if n.Op != token.ADD && n.Op != token.SUB {
				return "", ErrClaim
			}
			x, err := visit(n.X, depth+1)
			if err != nil {
				return "", err
			}
			return "(" + n.Op.String() + x + ")", nil
		case *ast.BinaryExpr:
			switch n.Op {
			case token.ADD, token.SUB, token.MUL, token.QUO:
			default:
				return "", ErrClaim
			}
			l, err := visit(n.X, depth+1)
			if err != nil {
				return "", err
			}
			r, err := visit(n.Y, depth+1)
			if err != nil {
				return "", err
			}
			return "(" + l + n.Op.String() + r + ")", nil
		default:
			return "", ErrClaim
		}
	}
	out, err := visit(e, 0)
	if err != nil || len(used) != len(vars) {
		return "", ErrClaim
	}
	return out, nil
}

type scale struct {
	dimension string
	factor    string
	offset    string
}

// Each unit maps to its base via (x + offset) * factor.
var units = map[string]scale{
	"m": {"length", "1", "0"}, "km": {"length", "1000", "0"}, "cm": {"length", "F(1,100)", "0"}, "mm": {"length", "F(1,1000)", "0"},
	"in": {"length", "F(127,5000)", "0"}, "ft": {"length", "F(381,1250)", "0"}, "mi": {"length", "F(201168,125)", "0"},
	"s": {"time", "1", "0"}, "min": {"time", "60", "0"}, "h": {"time", "3600", "0"}, "ms": {"time", "F(1,1000)", "0"},
	"kg": {"mass", "1", "0"}, "g": {"mass", "F(1,1000)", "0"}, "lb": {"mass", "F(45359237,100000000)", "0"},
	"K": {"temperature", "1", "0"}, "C": {"temperature", "1", "F(27315,100)"}, "F": {"temperature", "F(5,9)", "F(45967,100)"},
}

func calculation(c Claim) (string, error) {
	if len(c.Values) > 256 || (c.Kind != Statistic && c.Statistic != "") || (c.Kind != Conversion && (c.From != "" || c.To != "")) || (c.Kind != Expression && (c.Expression != "" || len(c.Variables) > 0)) {
		return "", ErrClaim
	}
	if c.Kind == Expression {
		if len(c.Values) != 0 {
			return "", ErrClaim
		}
		code, err := codeExpression(c.Expression, c.Variables)
		if err != nil {
			return "", err
		}
		return "actual=" + code, nil
	}
	if c.Kind == DateDelta {
		if len(c.Values) != 2 {
			return "", ErrClaim
		}
		for _, s := range c.Values {
			d, err := time.Parse(time.DateOnly, s)
			if err != nil || d.Year() < 1 {
				return "", ErrClaim
			}
		}
		return fmt.Sprintf("from datetime import date\nactual=(date.fromisoformat('%s')-date.fromisoformat('%s')).days", c.Values[1], c.Values[0]), nil
	}
	if len(c.Values) == 0 || (c.Kind != Statistic && len(c.Values) != 1) {
		return "", ErrClaim
	}
	values := make([]string, len(c.Values))
	for i, s := range c.Values {
		v, err := literal(s)
		if err != nil {
			return "", err
		}
		values[i] = v
	}
	switch c.Kind {
	case Numeric:
		return "actual=" + values[0], nil
	case Statistic:
		base := "xs=[" + strings.Join(values, ",") + "]\nn=len(xs)\nmean=sum(xs)/n\nactual="
		switch c.Statistic {
		case "sum":
			return base + "sum(xs)", nil
		case "mean":
			return base + "mean", nil
		case "median":
			return base + "(sorted(xs)[(n-1)//2]+sorted(xs)[n//2])/2", nil
		case "min":
			return base + "min(xs)", nil
		case "max":
			return base + "max(xs)", nil
		case "population_variance":
			return base + "sum((x-mean)**2 for x in xs)/n", nil
		case "sample_variance":
			if len(values) < 2 {
				return "", ErrClaim
			}
			return base + "sum((x-mean)**2 for x in xs)/(n-1)", nil
		}
	case Conversion:
		f, okF := units[c.From]
		t, okT := units[c.To]
		if !okF || !okT || f.dimension != t.dimension {
			return "", ErrClaim
		}
		return fmt.Sprintf("actual=(%s+%s)*%s/%s-%s", values[0], f.offset, f.factor, t.factor, t.offset), nil
	}
	return "", ErrClaim
}

// CompileClaim emits a direct, isolated interpreter invocation. A reserved
// exit status distinguishes a false assertion from interpreter failures.
func CompileClaim(c Claim) (Assertion, error) {
	expected, err := literal(c.Expected)
	if err != nil {
		return Assertion{}, err
	}
	if c.Tolerance == "" {
		c.Tolerance = "0"
	}
	tol, err := literal(c.Tolerance)
	if err != nil || strings.HasPrefix(c.Tolerance, "-") {
		return Assertion{}, ErrClaim
	}
	body, err := calculation(c)
	if err != nil {
		return Assertion{}, err
	}
	script := "from fractions import Fraction as F\n" + body + "\nraise SystemExit(0 if abs(actual-(" + expected + "))<=" + tol + " else 42)\n"
	return Assertion{Argv: []string{"/usr/bin/python3", "-I", "-B", "-S", "-c", script}, TimeoutMS: 5000}, nil
}

func interpret(result map[string]json.RawMessage, request Assertion) (Execution, error) {
	var code *int
	var digest string
	if len(result) != 2 || json.Unmarshal(result["exit_code"], &code) != nil || code == nil || json.Unmarshal(result["receipt"], &digest) != nil || !receiptDigest.MatchString(digest) {
		return Execution{}, ErrReceipt
	}
	var verdict string
	switch *code {
	case 0:
		verdict = VerifiedExec
	case 42:
		verdict = RefutedExec
	default:
		return Execution{}, fmt.Errorf("%w: status %d", ErrExecution, *code)
	}
	raw, err := json.Marshal(request)
	if err != nil {
		return Execution{}, err
	}
	hash := sha256.Sum256(raw)
	return Execution{Verdict: verdict, Receipt: digest, RequestSHA256: hex.EncodeToString(hash[:])}, nil
}

// VerifyClaim invokes the kernel exactly once. ABI v1 makes the receipt
// opaque, so only its encoding and the synchronous kernel status can be
// checked here. The request digest is separately available for audit.
func VerifyClaim(h kernelbridge.Handle, c Claim) (Execution, error) {
	assertion, err := CompileClaim(c)
	if err != nil {
		return Execution{}, err
	}
	var result map[string]json.RawMessage
	if err := kernelbridge.Invoke(h, kernelbridge.Exec, assertion, &result); err != nil {
		return Execution{}, err
	}
	return interpret(result, assertion)
}
