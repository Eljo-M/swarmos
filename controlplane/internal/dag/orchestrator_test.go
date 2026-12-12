package dag

import (
	"context"
	"errors"
	"fmt"
	"runtime"
	"slices"
	"sync/atomic"
	"testing"
	"time"
)

func step(id string, role Role, deps ...string) Task {
	return Task{ID: id, Role: role, DependsOn: deps, Run: func(_ context.Context, in map[string][]byte) ([]byte, error) {
		return []byte(id), nil
	}}
}

func TestOrchestratorRejectsInvalidGraphs(t *testing.T) {
	a := step("a", Planner)
	for name, tasks := range map[string][]Task{
		"empty":         nil,
		"blank":         {step(" ", Planner)},
		"no run":        {{ID: "a", Role: Planner}},
		"duplicate":     {a, a},
		"bad role":      {step("a", "manager")},
		"missing":       {step("b", Coder, "a")},
		"self":          {step("a", Coder, "a")},
		"repeated":      {a, step("b", Coder, "a", "a")},
		"partial cycle": {a, step("b", Coder, "c"), step("c", Verifier, "a", "b")},
	} {
		t.Run(name, func(t *testing.T) {
			if _, err := NewOrchestrator(tasks, 1); err == nil {
				t.Fatal("accepted invalid graph")
			}
		})
	}
	if _, err := NewOrchestrator([]Task{a}, 0); err == nil {
		t.Fatal("accepted zero workers")
	}
}

func TestOrchestratorDependenciesAndTransitions(t *testing.T) {
	tasks := []Task{
		step("plan", Planner),
		step("research", Scout, "plan"),
		step("code", Coder, "plan"),
		step("attack", RedTeam, "research"),
		step("resolve", Resolver, "attack", "code"),
		step("check", Verifier, "resolve"),
	}
	for _, i := range []int{1, 2} {
		id := tasks[i].ID
		tasks[i].Run = func(_ context.Context, in map[string][]byte) ([]byte, error) {
			if len(in) != 1 || string(in["plan"]) != "plan" {
				return nil, errors.New("incorrect input")
			}
			in["plan"][0] = 'X'
			return []byte(id), nil
		}
	}
	tasks[4].Run = func(_ context.Context, in map[string][]byte) ([]byte, error) {
		if len(in) != 2 || string(in["attack"]) != "attack" || string(in["code"]) != "code" {
			return nil, errors.New("missing fan-in results")
		}
		return []byte("resolve"), nil
	}
	o, err := NewOrchestrator(tasks, 3)
	if err != nil {
		t.Fatal(err)
	}
	tasks[4].DependsOn[0] = "unknown"
	tasks[0].Run = nil
	for range 2 {
		history := map[string][]State{}
		var seq uint64
		report, err := o.Run(context.Background(), func(e Transition) {
			seq++
			if e.Sequence != seq || e.At.IsZero() {
				t.Errorf("bad event: %+v", e)
			}
			prev := Pending
			if h := history[e.TaskID]; len(h) > 0 {
				prev = h[len(h)-1]
			}
			if e.From != prev {
				t.Errorf("bad initial state: %+v", e)
			}
			history[e.TaskID] = append(history[e.TaskID], e.To)
		})
		if err != nil {
			t.Fatal(err)
		}
		for _, task := range tasks {
			if !slices.Equal(history[task.ID], []State{Ready, Running, Succeeded}) || string(report.Outputs[task.ID]) != task.ID {
				t.Fatalf("task %s: %v, %q", task.ID, history[task.ID], report.Outputs[task.ID])
			}
		}
	}
}

func TestOrchestratorFailureIsolation(t *testing.T) {
	boom := errors.New("rejected")
	tasks := []Task{
		step("broken", Coder),
		step("other", Planner),
		step("skip", Verifier, "broken"),
		step("skip2", Scout, "skip", "other"),
		step("ok", Resolver, "other"),
		step("panic", RedTeam),
		step("exit", Scout),
	}
	tasks[0].Run = func(context.Context, map[string][]byte) ([]byte, error) { return []byte("partial"), boom }
	tasks[5].Run = func(context.Context, map[string][]byte) ([]byte, error) { panic("bad worker") }
	tasks[6].Run = func(context.Context, map[string][]byte) ([]byte, error) { runtime.Goexit(); return nil, nil }
	o, err := NewOrchestrator(tasks, 2)
	if err != nil {
		t.Fatal(err)
	}
	report, err := o.Run(context.Background(), nil)
	if !errors.Is(err, boom) {
		t.Fatalf("missing cause: %v", err)
	}
	for id, want := range map[string]State{"broken": Failed, "skip": Blocked, "skip2": Blocked, "ok": Succeeded, "other": Succeeded, "panic": Failed, "exit": Failed} {
		if report.States[id] != want {
			t.Errorf("%s = %s, want %s", id, report.States[id], want)
		}
	}
	if len(report.Outputs) != 2 {
		t.Fatalf("leaked partial output: %v", report.Outputs)
	}
}

func TestOrchestratorBoundAndDrain(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	started := make(chan struct{}, 8)
	var active atomic.Int32
	var tasks []Task
	for i := range 8 {
		task := step(fmt.Sprint(i), Scout)
		task.Run = func(ctx context.Context, _ map[string][]byte) ([]byte, error) {
			active.Add(1)
			defer active.Add(-1)
			started <- struct{}{}
			<-ctx.Done()
			return nil, ctx.Err()
		}
		tasks = append(tasks, task)
	}
	tasks = append(tasks, step("join", Resolver, "1", "2"))
	o, err := NewOrchestrator(tasks, 2)
	if err != nil {
		t.Fatal(err)
	}
	var report Report
	var runErr error
	done := make(chan struct{})
	var runs int
	go func() {
		defer close(done)
		report, runErr = o.Run(ctx, func(e Transition) {
			if e.To == Running {
				runs++
			}
		})
	}()
	for range 2 {
		select {
		case <-started:
		case <-ctx.Done():
			t.Fatal("two workers did not run concurrently")
		}
	}
	cancel()
	select {
	case <-done:
	case <-time.After(5 * time.Second):
		t.Fatal("cancellation stalled")
	}
	if !errors.Is(runErr, context.Canceled) || active.Load() != 0 || runs != 2 {
		t.Fatalf("err=%v active=%d runs=%d", runErr, active.Load(), runs)
	}
	for _, task := range tasks {
		if report.States[task.ID] != Canceled {
			t.Errorf("task %s: %s", task.ID, report.States[task.ID])
		}
	}
	report, err = o.Run(ctx, func(e Transition) {
		if e.To == Running {
			t.Error("dispatched after cancellation")
		}
	})
	if !errors.Is(err, context.Canceled) || len(report.States) != len(tasks) {
		t.Fatal("bad canceled report")
	}
}
