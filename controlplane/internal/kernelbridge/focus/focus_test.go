// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

package focus

import (
	"bufio"
	"context"
	"encoding/json"
	"io"
	"strconv"
	"strings"
	"testing"
	"time"
)

type companion struct {
	*Bridge
	stdout   *io.PipeWriter
	stdin    *io.PipeReader
	requests chan proposal
	events   chan map[string]string
}

func take[T any](t *testing.T, ch <-chan T) T {
	t.Helper()
	select {
	case item := <-ch:
		return item
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for bridge")
		panic("unreachable")
	}
}

func fake(t *testing.T) *companion {
	t.Helper()
	r, in := io.Pipe()
	out, w := io.Pipe()
	f := &companion{stdin: r, stdout: w, requests: make(chan proposal, 100), events: make(chan map[string]string, 100)}
	f.Bridge = connect(context.Background(), in, out, func() {
		r.Close()
		w.Close()
	}, func() error { return nil }, func(kind string, data any) error {
		m := data.(map[string]string)
		if kind != "native" || len(m) != 3 || strings.Contains(m["detail"], "PRIVATE") {
			t.Errorf("unexpected telemetry: %s %v", kind, m)
		}
		f.events <- m
		return nil
	})
	go func() {
		scan := bufio.NewScanner(r)
		for scan.Scan() {
			var p proposal
			if len(scan.Bytes()) >= 4096 || json.Unmarshal(scan.Bytes(), &p) != nil {
				t.Error("invalid request")
				return
			}
			f.requests <- p
		}
	}()
	t.Cleanup(func() { f.Close() })
	return f
}

func (f *companion) send(t *testing.T, id, status string) map[string]string {
	t.Helper()
	if err := json.NewEncoder(f.stdout).Encode(response{id, status, "PRIVATE window title"}); err != nil {
		t.Fatal(err)
	}
	event := take(t, f.events)
	if event["status"] != status {
		t.Fatalf("expected %s, got %v", status, event)
	}
	return event
}

// Wait for admission under the queue mutex so expected FIFO order does not
// depend on the Go scheduler. Submit calls remain concurrent until approval.
func (f *companion) submit(t *testing.T, ctx context.Context, agent string) <-chan error {
	t.Helper()
	f.mu.Lock()
	seq := f.seq
	f.mu.Unlock()
	result := make(chan error, 1)
	go func() {
		result <- f.Submit(ctx, agent, "#4fa2BE", "PRIVATE "+agent)
	}()
	deadline := time.Now().Add(5 * time.Second)
	for {
		f.mu.Lock()
		enqueued := f.seq > seq
		f.mu.Unlock()
		if enqueued {
			return result
		}
		if time.Now().After(deadline) {
			t.Fatal("ticket was not admitted")
		}
		time.Sleep(time.Millisecond)
	}
}

func TestExclusiveFIFO(t *testing.T) {
	f := fake(t)
	f.send(t, "", "ready")
	if f.Armed() || f.Submit(context.Background(), "plan", "#12Ab34", "hello") != ErrDisarmed {
		t.Fatal("ready did not require arming")
	}
	f.send(t, "", "armed")
	agents := []string{"plan", "minutes", "register", "challenge", "rows", "decision"}
	var results []<-chan error
	for _, agent := range agents {
		results = append(results, f.submit(t, context.Background(), agent))
	}
	for i, agent := range agents {
		got := take(t, f.requests)
		if got != (proposal{strconv.Itoa(i + 1), agent, "#4fa2BE", "PRIVATE " + agent}) {
			t.Fatalf("unexpected proposal %+v", got)
		}
		select {
		case <-results[i]:
			t.Fatal("returned before approval")
		case <-f.requests:
			t.Fatal("concurrent focus owners")
		default:
		}
		status, want := "applied", error(nil)
		if i == 1 {
			status, want = "denied", ErrDenied
		}
		if f.send(t, got.ID, status)["agent"] != agent || take(t, results[i]) != want {
			t.Fatal("misdirected reply")
		}
	}
}

func TestEscapeAndChildFailure(t *testing.T) {
	for _, cause := range []string{"stopped", "exit", "wrong-id", "oversize", "partial", "invalid"} {
		t.Run(cause, func(t *testing.T) {
			f := fake(t)
			f.send(t, "", "armed")
			first := f.submit(t, context.Background(), "plan")
			take(t, f.requests)
			second := f.submit(t, context.Background(), "rows")
			switch cause {
			case "stopped":
				f.send(t, "", "stopped")
			case "exit":
				f.stdout.Close()
			case "wrong-id":
				json.NewEncoder(f.stdout).Encode(response{"2", "applied", ""})
			case "oversize":
				io.WriteString(f.stdout, strings.Repeat("x", 4096))
			case "partial":
				io.WriteString(f.stdout, `{"id":"1","status":"applied"}`)
				f.stdout.Close()
			case "invalid":
				io.WriteString(f.stdout, "!\n")
			}
			take(t, f.done)
			if f.Running() || f.Armed() || take(t, first) != ErrDisarmed || take(t, second) != ErrDisarmed || len(f.requests) != 0 {
				t.Fatal("failed to revoke focus and reject pending work")
			}
			if err := f.Submit(context.Background(), "rows", "#abcdef", "hi"); err != ErrDisarmed {
				t.Fatal("restarted after stop")
			}
		})
	}
}

func TestDisarmAndCancel(t *testing.T) {
	f := fake(t)
	f.send(t, "", "armed")
	first := f.submit(t, context.Background(), "minutes")
	take(t, f.requests)
	ctx, cancel := context.WithCancel(context.Background())
	second := f.submit(t, ctx, "rows")
	third := f.submit(t, context.Background(), "plan")
	cancel()
	if take(t, second) != context.Canceled || !f.Armed() {
		t.Fatal("queued cancellation affected current prompt")
	}
	f.send(t, "", "disarmed")
	if f.Armed() || take(t, first) != ErrDisarmed || take(t, third) != ErrDisarmed {
		t.Fatal("incomplete flush")
	}
	f.send(t, "", "armed")
	ctx, cancel = context.WithCancel(context.Background())
	active := f.submit(t, ctx, "decision")
	if take(t, f.requests).Agent != "decision" {
		t.Fatal("stale proposal reached companion after rearming")
	}
	cancel()
	if take(t, active) != context.Canceled || f.Armed() {
		t.Fatal("active cancellation failed to revoke session")
	}
	take(t, f.done)
}

func TestBrokenInput(t *testing.T) {
	f := fake(t)
	f.send(t, "", "armed")
	f.stdin.Close()
	if f.Submit(context.Background(), "plan", "#123456", "test") != ErrDisarmed || f.Armed() {
		t.Fatal("write failure did not stop session")
	}
}

func TestProposalLimits(t *testing.T) {
	if !valid("rows", "#0123AB", strings.Repeat("😀", 128)) || !valid("plan", "#abcdef", strings.Repeat("界", 160)) {
		t.Fatal("rejected valid printable text")
	}
	for _, text := range []string{"", "a\nb", "\r", "\t", "\x00", "\xff", "\u2028", "\u202e", strings.Repeat("x", 161), strings.Repeat("😀", 129)} {
		if valid("plan", "#aAbBcC", text) {
			t.Fatalf("invalid text accepted %q", text)
		}
	}
	if valid("other", "#aabbcc", "hi") || valid("plan", "#zzz111", "hi") || valid("plan", "1234567", "hi") {
		t.Fatal("invalid agent or color accepted")
	}
}

func TestStrictArmEvent(t *testing.T) {
	for _, line := range []string{
		`{"id":"","status":"disarmed","stat\u0075s":"armed","detail":""}`,
		`{"id":"","status":"armed"}`,
		`{"id":null,"status":"armed","detail":""}`,
		`{"id":"","Status":"armed","detail":""}`,
		`{"id":"","status":"armed","detail":"","extra":true}`,
		`{"id":"","status":"armed","detail":""}{}`,
	} {
		if _, ok := decode([]byte(line)); ok {
			t.Fatal("accepted ambiguous event", line)
		}
	}
}
