package dag

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"slices"
	"strings"
	"time"
)

type Role string

const (
	Planner  Role = "planner"
	Coder    Role = "coder"
	Scout    Role = "scout"
	RedTeam  Role = "red-team"
	Resolver Role = "resolver"
	Verifier Role = "verifier"
)

type State string

const (
	Pending   State = "pending"
	Ready     State = "ready"
	Running   State = "running"
	Succeeded State = "succeeded"
	Failed    State = "failed"
	Blocked   State = "blocked"
	Canceled  State = "canceled"
)

// Task.Run receives private copies of its direct parents' outputs. It must
// honor cancellation and relinquish ownership of the bytes it returns.
type Task struct {
	ID        string                                                   `json:"id"`
	Role      Role                                                     `json:"role"`
	DependsOn []string                                                 `json:"depends_on"`
	Run       func(context.Context, map[string][]byte) ([]byte, error) `json:"-"`
}

type Transition struct {
	Sequence uint64    `json:"sequence"`
	TaskID   string    `json:"task_id"`
	Role     Role      `json:"role"`
	From     State     `json:"from"`
	To       State     `json:"to"`
	At       time.Time `json:"at"`
	Reason   string    `json:"reason,omitempty"`
}

type Report struct {
	States  map[string]State  `json:"states"`
	Outputs map[string][]byte `json:"outputs"`
}

// Orchestrator owns an immutable, validated execution plan. Each invocation
// builds independent run state. Concurrent invocations require reentrant tasks.
type Orchestrator struct {
	tasks    []Task
	children [][]int
	workers  int
}

func NewOrchestrator(tasks []Task, workers int) (*Orchestrator, error) {
	if workers < 1 || len(tasks) == 0 {
		return nil, errors.New("dag: need at least one task and one worker")
	}
	o := &Orchestrator{
		tasks:    slices.Clone(tasks),
		children: make([][]int, len(tasks)),
		workers:  min(workers, len(tasks)),
	}
	ids := make(map[string]int, len(tasks))
	for i, t := range tasks {
		if t.ID == "" || strings.TrimSpace(t.ID) != t.ID || t.Run == nil {
			return nil, fmt.Errorf("dag: invalid task at index %d", i)
		}
		if _, ok := ids[t.ID]; ok {
			return nil, fmt.Errorf("dag: duplicate task %q", t.ID)
		}
		switch t.Role {
		case Planner, Coder, Scout, RedTeam, Resolver, Verifier:
		default:
			return nil, fmt.Errorf("dag: unknown role %q for %q", t.Role, t.ID)
		}
		ids[t.ID] = i
		o.tasks[i].DependsOn = slices.Clone(t.DependsOn)
	}
	for i, t := range o.tasks {
		seen := make(map[string]bool, len(t.DependsOn))
		for _, dep := range t.DependsOn {
			p, ok := ids[dep]
			if !ok || p == i || seen[dep] {
				return nil, fmt.Errorf("dag: invalid dependency %q for %q", dep, t.ID)
			}
			seen[dep] = true
			o.children[p] = append(o.children[p], i)
		}
	}
	// Check the entire graph before allowing even independent roots to run.
	counts, order := o.roots()
	for i := 0; i < len(order); i++ {
		for _, child := range o.children[order[i]] {
			counts[child]--
			if counts[child] == 0 {
				order = append(order, child)
			}
		}
	}
	if len(order) != len(tasks) {
		for i, count := range counts {
			if count > 0 {
				return nil, fmt.Errorf("dag: cycle prevents scheduling %q", tasks[i].ID)
			}
		}
	}
	return o, nil
}

func (o *Orchestrator) roots() ([]int, []int) {
	counts := make([]int, len(o.tasks))
	var queue []int
	for i, t := range o.tasks {
		counts[i] = len(t.DependsOn)
		if counts[i] == 0 {
			queue = append(queue, i)
		}
	}
	return counts, queue
}

type taskResult struct {
	index  int
	output []byte
	err    error
}

func (o *Orchestrator) execute(ctx context.Context, i int, inputs map[string][]byte, done chan<- taskResult) {
	// A task panic or Goexit must still release the worker slot.
	r := taskResult{index: i, err: errors.New("task exited without a result")}
	defer func() {
		if p := recover(); p != nil {
			r.err = fmt.Errorf("task panic: %v", p)
		}
		done <- r
	}()
	if err := ctx.Err(); err != nil {
		r.err = err
		return
	}
	r.output, r.err = o.tasks[i].Run(ctx, inputs)
}

// Run dispatches ready tasks in FIFO order. A failure blocks only descendants.
// The observer runs synchronously on the scheduler goroutine in sequence order.
// Cancellation stops dispatch and drains workers before returning the report.
func (o *Orchestrator) Run(ctx context.Context, observe func(Transition)) (Report, error) {
	n := len(o.tasks)
	report := Report{States: make(map[string]State, n), Outputs: make(map[string][]byte, n)}
	var seq uint64
	transition := func(i int, to State, reason string) {
		t := o.tasks[i]
		from := report.States[t.ID]
		report.States[t.ID] = to
		if observe != nil {
			seq++
			observe(Transition{Sequence: seq, TaskID: t.ID, Role: t.Role, From: from, To: to, At: time.Now().UTC(), Reason: reason})
		}
	}
	counts, queue := o.roots()
	for _, t := range o.tasks {
		report.States[t.ID] = Pending
	}
	for _, i := range queue {
		transition(i, Ready, "")
	}
	done := make(chan taskResult, o.workers)
	var failures []error
	active := 0
	canceled := false
	processCancellation := func() {
		if !canceled && ctx.Err() != nil {
			canceled = true
			cause := context.Cause(ctx)
			failures = append(failures, cause)
			queue = nil
			for i, t := range o.tasks {
				switch report.States[t.ID] {
				case Pending, Ready:
					transition(i, Canceled, cause.Error())
				}
			}
		}
	}
	for len(queue) > 0 || active > 0 {
		processCancellation()
		if len(queue) > 0 && active < o.workers {
			i := queue[0]
			queue = queue[1:]
			deps := o.tasks[i].DependsOn
			inputs := make(map[string][]byte, len(deps))
			for _, dep := range deps {
				inputs[dep] = bytes.Clone(report.Outputs[dep])
			}
			transition(i, Running, "")
			active++
			go o.execute(ctx, i, inputs, done)
			continue
		}
		if active == 0 {
			break
		}
		var r taskResult
		if canceled {
			r = <-done
		} else {
			select {
			case <-ctx.Done():
				continue
			case r = <-done:
			}
		}
		active--
		id := o.tasks[r.index].ID
		if r.err != nil {
			if ctx.Err() != nil && (errors.Is(r.err, ctx.Err()) || errors.Is(r.err, context.Cause(ctx))) {
				transition(r.index, Canceled, context.Cause(ctx).Error())
				processCancellation()
				continue
			}
			failures = append(failures, fmt.Errorf("task %q: %w", id, r.err))
			transition(r.index, Failed, r.err.Error())
			// Iterative traversal avoids stack growth on long failure chains.
			pending := slices.Clone(o.children[r.index])
			for len(pending) > 0 {
				child := pending[0]
				pending = pending[1:]
				if report.States[o.tasks[child].ID] != Pending {
					continue
				}
				transition(child, Blocked, "failed ancestor: "+id)
				pending = append(pending, o.children[child]...)
			}
			continue
		}
		report.Outputs[id] = bytes.Clone(r.output)
		transition(r.index, Succeeded, "")
		for _, child := range o.children[r.index] {
			counts[child]--
			if counts[child] == 0 && report.States[o.tasks[child].ID] == Pending {
				transition(child, Ready, "")
				queue = append(queue, child)
			}
		}
	}
	return report, errors.Join(failures...)
}
