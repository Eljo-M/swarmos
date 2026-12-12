package codeexec

import (
	"context"
	"encoding/json"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

var claimFixtures = []struct {
	name   string
	claim  Claim
	status int
}{
	{"decimal", Claim{Kind: Numeric, Values: []string{"0.3"}, Expected: "0.300"}, 0},
	{"boundary", Claim{Kind: Numeric, Values: []string{"1000.01"}, Expected: "1000", Tolerance: "0.01"}, 0},
	{"mismatch", Claim{Kind: Numeric, Values: []string{"1000.02"}, Expected: "1000", Tolerance: "0.01"}, 42},
	{"sum", Claim{Kind: Statistic, Values: []string{"0.1", "0.2"}, Statistic: "sum", Expected: "0.3"}, 0},
	{"mean", Claim{Kind: Statistic, Values: []string{"1", "-2", "1"}, Statistic: "mean", Expected: "0"}, 0},
	{"median", Claim{Kind: Statistic, Values: []string{"9", "4", "1", "2"}, Statistic: "median", Expected: "3"}, 0},
	{"min", Claim{Kind: Statistic, Values: []string{"-9", "4"}, Statistic: "min", Expected: "-9"}, 0},
	{"max", Claim{Kind: Statistic, Values: []string{"-9", "4"}, Statistic: "max", Expected: "5"}, 42},
	{"sample", Claim{Kind: Statistic, Values: []string{"1", "3"}, Statistic: "sample_variance", Expected: "2"}, 0},
	{"population", Claim{Kind: Statistic, Values: []string{"1", "3"}, Statistic: "population_variance", Expected: "1"}, 0},
	{"fahrenheit", Claim{Kind: Conversion, Values: []string{"32"}, From: "F", To: "C", Expected: "0"}, 0},
	{"celsius", Claim{Kind: Conversion, Values: []string{"100"}, From: "C", To: "F", Expected: "212"}, 0},
	{"mile", Claim{Kind: Conversion, Values: []string{"1"}, From: "mi", To: "km", Expected: "1.609344"}, 0},
	{"mass", Claim{Kind: Conversion, Values: []string{"1"}, From: "lb", To: "g", Expected: "454"}, 42},
	{"calendar", Claim{Kind: DateDelta, Values: []string{"2024-02-28", "2024-03-01"}, Expected: "2"}, 0},
	{"reverse", Claim{Kind: DateDelta, Values: []string{"2023-03-01", "2023-02-28"}, Expected: "-1"}, 0},
	{"expression", Claim{Kind: Expression, Expression: "-(x + 0.1)*3/2", Variables: map[string]string{"x": "0.2"}, Expected: "-0.45"}, 0},
	{"runtime", Claim{Kind: Expression, Expression: "1/0", Expected: "0"}, 1},
}

func TestClaimCompiler(t *testing.T) {
	for _, tc := range claimFixtures {
		t.Run(tc.name, func(t *testing.T) {
			a, err := CompileClaim(tc.claim)
			if err != nil {
				t.Fatal(err)
			}
			b, err := CompileClaim(tc.claim)
			if err != nil || a.TimeoutMS != 5000 || a.TimeoutMS != b.TimeoutMS || !slices.Equal(a.Argv, b.Argv) || len(a.Argv) != 6 || !slices.Equal(a.Argv[:5], []string{"/usr/bin/python3", "-I", "-B", "-S", "-c"}) || strings.ContainsRune(a.Argv[5], 0) {
				t.Fatal(a, err)
			}
		})
	}
}

// Interpreter conformance test for immutable arithmetic fixtures only.
// Production claims always run through the kernel and never through os/exec.
func TestClaimTrustedFixtures(t *testing.T) {
	py := os.Getenv("SWARM_TEST_PYTHON")
	if py == "" && runtime.GOOS == "linux" {
		py = "/usr/bin/python3"
	}
	if py == "" {
		t.Skip("set SWARM_TEST_PYTHON to an absolute path for interpreter conformance tests")
	}
	if !filepath.IsAbs(py) {
		t.Fatal("interpreter path must be absolute")
	}
	for _, tc := range claimFixtures {
		t.Run(tc.name, func(t *testing.T) {
			a, err := CompileClaim(tc.claim)
			if err != nil {
				t.Fatal(err)
			}
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			defer cancel()
			cmd := exec.CommandContext(ctx, py, "-I", "-B", "-S", "-c", a.Argv[5])
			out, err := cmd.CombinedOutput()
			if cmd.ProcessState == nil || cmd.ProcessState.ExitCode() != tc.status || ctx.Err() != nil || (tc.status == 1 && !strings.Contains(string(out), "ZeroDivisionError")) {
				t.Fatalf("expected status %d, got %v: %s", tc.status, err, out)
			}
		})
	}
}

func TestClaimRejectsAmbiguity(t *testing.T) {
	for _, bad := range []Claim{
		{Kind: Numeric, Values: []string{"0"}, Expected: "NaN"},
		{Kind: Numeric, Values: []string{"1"}, Expected: "0", Tolerance: "-1"},
		{Kind: Numeric, Values: []string{"0", "1"}, Expected: "1"},
		{Kind: Numeric, Values: []string{"1"}, Expression: "0", Expected: "1"},
		{Kind: Statistic, Values: []string{"2"}, Statistic: "sample_variance", Expected: "0"},
		{Kind: Statistic, Values: make([]string, 257), Statistic: "mean", Expected: "0"},
		{Kind: DateDelta, Values: []string{"2023-02-29", "2023-03-01"}, Expected: "1"},
		{Kind: DateDelta, Values: []string{"0000-01-01", "2023-03-01"}, Expected: "1"},
		{Kind: Conversion, Values: []string{"1"}, From: "m", To: "s", Expected: "1"},
		{Kind: Expression, Expression: "x", Variables: map[string]string{"x": "2+2"}, Expected: "4"},
		{Kind: Expression, Expression: "x", Variables: map[string]string{"x": "2", "y": "2"}, Expected: "2"},
		{Kind: "unknown", Values: []string{"2"}, Expected: "2"},
	} {
		if _, err := CompileClaim(bad); !errors.Is(err, ErrClaim) {
			t.Fatalf("accepted %+v", bad)
		}
	}
	for _, expr := range []string{"a.b", "x()", "2**5", "1;2", "1 // note", "0xA", "012", "4e5", "-", "1\x00", "1\n2", "missing", strings.Repeat("1+", 100) + "1", strings.Repeat("9", 513)} {
		if _, err := CompileClaim(Claim{Kind: Expression, Expression: expr, Expected: "1"}); !errors.Is(err, ErrClaim) {
			t.Errorf("accepted %q", expr)
		}
	}
}

func TestClaimReceiptValidation(t *testing.T) {
	a, err := CompileClaim(claimFixtures[0].claim)
	if err != nil {
		t.Fatal(err)
	}
	valid := strings.Repeat("ab", 32)
	for _, tc := range []struct {
		status, receipt string
		want            string
		failure         error
	}{
		{"0", valid, VerifiedExec, nil}, {"42", valid, RefutedExec, nil}, {"1", valid, "", ErrExecution}, {"137", valid, "", ErrExecution}, {"null", valid, "", ErrReceipt}, {"0", strings.ToUpper(valid), "", ErrReceipt}, {"0", valid[:62], "", ErrReceipt}, {"0", strings.Repeat("x", 64), "", ErrReceipt},
	} {
		result, err := interpret(map[string]json.RawMessage{"exit_code": json.RawMessage(tc.status), "receipt": json.RawMessage("\"" + tc.receipt + "\"")}, a)
		if !errors.Is(err, tc.failure) || result.Verdict != tc.want {
			t.Fatal(tc, result, err)
		}
		if err == nil && (!receiptDigest.MatchString(result.RequestSHA256) || result.Receipt != valid) {
			t.Fatal(result)
		}
		if err != nil && result != (Execution{}) {
			t.Fatal("leaked unverified receipt")
		}
	}
}

func TestClaimRequiresJail(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	h.Close()
	got, err := VerifyClaim(h, claimFixtures[0].claim)
	if !errors.Is(err, kernelbridge.ErrClosed) || got != (Execution{}) {
		t.Fatal(got, err)
	}
}
