// Command bench measures two local, deterministic workloads with real gates.
package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"go/format"
	"io"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/codeexec"
	"github.com/Eljo-M/swarmos/controlplane/internal/dag"
	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
)

type measurements struct {
	Count   int     `json:"count"`
	Samples []int64 `json:"samples_ns"`
	Min     int64   `json:"min_ns"`
	P50     int64   `json:"p50_ns"`
	P95     int64   `json:"p95_ns"`
	Max     int64   `json:"max_ns"`
}

func summarize(samples []int64) measurements {
	values := slices.Clone(samples)
	slices.Sort(values)
	n := len(values)
	rank := func(p int) int64 { return values[(n*p+99)/100-1] }
	return measurements{n, samples, values[0], rank(50), rank(95), values[n-1]}
}

type environment struct {
	OS          string `json:"os"`
	Arch        string `json:"arch"`
	Go          string `json:"go"`
	CPU         int    `json:"logical_cpu"`
	Parallelism int    `json:"gomaxprocs"`
	ABI         int    `json:"abi"`
}

type report struct {
	At          time.Time        `json:"started_at"`
	Mode        string           `json:"mode"`
	Environment environment      `json:"environment"`
	Method      string           `json:"method"`
	Coding      measurements     `json:"coding"`
	Research    measurements     `json:"research"`
	Artifact    string           `json:"merged_sha256"`
	Outcome     workflow.Outcome `json:"last_research_outcome"`
}

type event struct {
	Seq  int             `json:"seq"`
	At   time.Time       `json:"at"`
	Kind string          `json:"kind"`
	Data json.RawMessage `json:"data"`
}

type replay struct {
	Events []event `json:"events"`
}

func (r *replay) publish(kind string, data any) error {
	encoded, err := json.Marshal(data)
	if err != nil {
		return err
	}
	r.Events = append(r.Events, event{len(r.Events) + 1, time.Now().UTC(), kind, encoded})
	return nil
}

// Each coder changes a distinct declaration. The oracle is independent of
// the merge implementation, and only that exact formatted program may run.
const base = `package fixture

func Twice(x int) int { return x }

func Shift(x int) int { return x }

func Flip(x int) int { return x }
`
const expected = `package fixture

func Twice(x int) int { return x * 2 }

func Shift(x int) int { return x + 7 }

func Flip(x int) int { return -x }
`
const checks = `package fixture
import "testing"
func TestFixture(t *testing.T) {
 for i := -128; i <= 128; i++ {
  if Twice(i) != i+i || Shift(i)-7 != i || Flip(i)+i != 0 || Flip(Shift(Twice(i))) != -2*i-7 {
   t.Fatalf("failed composition on %d",i)
  }
 }
}
`

func execute(ctx context.Context, dir, program string, args ...string) error {
	cmd := exec.CommandContext(ctx, program, args...)
	cmd.Dir = dir
	cmd.Env = append(os.Environ(), "GOENV=off", "GOFLAGS=", "GO111MODULE=on", "GOWORK=off", "GOTOOLCHAIN=local", "GOPROXY=off", "GOSUMDB=off", "CGO_ENABLED=0")
	out, err := cmd.CombinedOutput()
	if err != nil {
		return fmt.Errorf("%s: %w: %s", filepath.Base(program), err, out)
	}
	return nil
}

func fixtureGate(dir string) codeexec.MergeGate {
	binary := filepath.Join(dir, "fixture.test")
	if runtime.GOOS == "windows" {
		binary += ".exe"
	}
	var built string
	return codeexec.MergeGate{
		Compile: func(ctx context.Context, source string) error {
			oracle, err := format.Source([]byte(expected))
			if err != nil {
				return err
			}
			if !bytes.Equal([]byte(source), oracle) {
				return errors.New("unexpected merged program")
			}
			for _, file := range []struct{ name, body string }{
				{"go.mod", "module fixture\n\ngo 1.22\n"}, {"fixture.go", source}, {"fixture_test.go", checks},
			} {
				if err := os.WriteFile(filepath.Join(dir, file.name), []byte(file.body), 0600); err != nil {
					return err
				}
			}
			if err := execute(ctx, dir, filepath.Join(runtime.GOROOT(), "bin", "go"), "test", "-c", "-vet=off", "-o", binary, "."); err != nil {
				return err
			}
			built = source
			return nil
		},
		Test: func(ctx context.Context, source string) error {
			if built == "" || source != built {
				return errors.New("test candidate differs from compiled bytes")
			}
			return execute(ctx, dir, binary, "-test.run=^TestFixture$", "-test.count=1")
		},
	}
}

func coding(ctx context.Context, h kernelbridge.Handle) (string, error) {
	dir, err := os.MkdirTemp("", "swarmos-coding-*")
	if err != nil {
		return "", err
	}
	defer os.RemoveAll(dir)
	jobs := []dag.Task{{ID: "plan", Role: dag.Planner, Run: func(context.Context, map[string][]byte) ([]byte, error) { return []byte(base), nil }}}
	var names []string
	for _, edit := range []struct{ name, expr string }{{"Twice", "x * 2"}, {"Shift", "x + 7"}, {"Flip", "-x"}} {
		names = append(names, edit.name)
		jobs = append(jobs, dag.Task{ID: edit.name, Role: dag.Coder, DependsOn: []string{"plan"}, Run: func(_ context.Context, in map[string][]byte) ([]byte, error) {
			prefix := "func " + edit.name + "(x int) int { return "
			return []byte(strings.Replace(string(in["plan"]), prefix+"x }", prefix+edit.expr+" }", 1)), nil
		}})
	}
	jobs = append(jobs, dag.Task{ID: "merge", Role: dag.Resolver, DependsOn: names, Run: func(ctx context.Context, in map[string][]byte) ([]byte, error) {
		q := codeexec.MergeRequest{Language: "go", Base: base}
		for _, id := range names {
			q.Variants = append(q.Variants, codeexec.Variant{ID: id, Source: string(in[id])})
		}
		m, err := codeexec.Merge(ctx, h, q, fixtureGate(dir))
		if err != nil {
			return nil, err
		}
		return []byte(m.SHA256), nil
	}})
	plan, err := dag.NewOrchestrator(jobs, 3)
	if err != nil {
		return "", err
	}
	run, err := plan.Run(ctx, nil)
	if err != nil {
		return "", err
	}
	return string(run.Outputs["merge"]), nil
}

func measure(ctx context.Context, n int, record bool) (report, replay, error) {
	var r report
	var tape replay
	if n < 1 || n > 1000 {
		return r, tape, errors.New("runs must be between 1 and 1000")
	}
	dir, err := os.MkdirTemp("", "swarmos-research-*")
	if err != nil {
		return r, tape, err
	}
	defer os.RemoveAll(dir)
	workspace := filepath.Join(dir, "workspace")
	if err := os.Mkdir(workspace, 0700); err != nil {
		return r, tape, err
	}
	h, err := kernelbridge.Open(workspace)
	if err != nil {
		return r, tape, err
	}
	defer h.Close()
	r.At = time.Now().UTC()
	r.Environment = environment{runtime.GOOS, runtime.GOARCH, runtime.Version(), runtime.NumCPU(), runtime.GOMAXPROCS(0), kernelbridge.ABIVersion}
	r.Mode = mode
	r.Method = "Paired wall-clock samples, nearest-rank percentiles, no discarded runs. Three fixed Go edits, AST merge, go test -c with normal build cache, fresh test process. Synthetic seven-task contradictory research DAG on one open workspace. Replay is a separate untimed run."
	batch := 1
	if runtime.GOOS == "windows" {
		// A single portable scenario can finish inside a Windows timer tick.
		batch = 32
		r.Method += " Each Windows research sample is the mean of 32 complete scenarios to exceed the system timer resolution."
	}
	code, study := make([]int64, n), make([]int64, n)
	for i := range n {
		started := time.Now()
		digest, err := coding(ctx, h)
		code[i] = time.Since(started).Nanoseconds()
		if err != nil {
			return r, tape, fmt.Errorf("coding run %d: %w", i+1, err)
		}
		if len(digest) != 64 || i > 0 && digest != r.Artifact {
			return r, tape, errors.New("inconsistent coding result")
		}
		r.Artifact = digest
		started = time.Now()
		for j := range batch {
			result, err := workflow.Scenario(ctx, h, func(string, any) error { return nil })
			if err != nil {
				return r, tape, fmt.Errorf("research run %d.%d: %w", i+1, j+1, err)
			}
			if result.Verdict != kernelbridge.Contested || len(result.Digest) != 64 || len(result.Snapshot) != 64 {
				return r, tape, errors.New("missing research proof")
			}
			r.Outcome = result
		}
		study[i] = time.Since(started).Nanoseconds() / int64(batch)
		if study[i] <= 0 {
			return r, tape, errors.New("research measurement below clock resolution")
		}
	}
	r.Coding = summarize(code)
	r.Research = summarize(study)
	if record {
		if _, err := workflow.Scenario(ctx, h, tape.publish); err != nil {
			return r, tape, fmt.Errorf("replay: %w", err)
		}
	}
	return r, tape, nil
}

func writeJSON(name string, data any) error {
	body, err := json.MarshalIndent(data, "", "  ")
	if err != nil {
		return err
	}
	body = append(body, '\n')
	if name == "" || name == "-" {
		_, err = os.Stdout.Write(body)
		return err
	}
	dir := filepath.Dir(name)
	if err := os.MkdirAll(dir, 0755); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(dir, ".swarmos-*.tmp")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	_, err = tmp.Write(body)
	if err := errors.Join(err, tmp.Close()); err != nil {
		return err
	}
	return os.Rename(tmp.Name(), name)
}

func run(ctx context.Context, args []string) error {
	flags := flag.NewFlagSet("bench", flag.ContinueOnError)
	flags.SetOutput(io.Discard)
	runs := flags.Int("runs", 5, "number of paired samples")
	output := flags.String("output", "", "report JSON path (default stdout)")
	record := flags.String("replay", "", "optional event replay JSON path")
	if err := flags.Parse(args); err != nil {
		return err
	}
	if flags.NArg() != 0 {
		return errors.New("unexpected positional arguments")
	}
	if *record != "" {
		a, e := filepath.Abs(*record)
		if e != nil {
			return e
		}
		b, e := filepath.Abs(*output)
		if e != nil {
			return e
		}
		if *record == "-" || strings.EqualFold(a, b) {
			return errors.New("replay needs a separate file")
		}
	}
	r, tape, err := measure(ctx, *runs, *record != "")
	if err != nil {
		return err
	}
	if *record != "" {
		if err := writeJSON(*record, tape); err != nil {
			return err
		}
	}
	return writeJSON(*output, r)
}

func main() {
	ctx, cancel := signal.NotifyContext(context.Background(), os.Interrupt)
	defer cancel()
	if err := run(ctx, os.Args[1:]); err != nil {
		if errors.Is(err, flag.ErrHelp) {
			fmt.Println("bench [-runs 5] [-output report.json] [-replay events.json]")
			return
		}
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
