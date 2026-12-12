package main

import (
	"context"
	"encoding/json"
	"os"
	"path/filepath"
	"slices"
	"testing"
	"time"
)

func TestNearestRank(t *testing.T) {
	xs := []int64{41, 9, 23, 15, 16, 8, 13, 100, 7, 2, 1, 6, 5, 3, 18, 12, 4, 11, 17, 10}
	m := summarize(xs)
	if m.Count != 20 || m.Min != 1 || m.P50 != 10 || m.P95 != 41 || m.Max != 100 || !slices.Equal(m.Samples, xs) || xs[0] != 41 {
		t.Fatal(m)
	}
}

func TestFailClosed(t *testing.T) {
	ctx := context.Background()
	path := filepath.Join(t.TempDir(), "result.json")
	for _, args := range [][]string{
		{"-runs", "0"}, {"-runs", "1001"}, {"-runs", "-1"}, {"-replay", path}, {"extra"},
	} {
		if err := run(ctx, append([]string{"-output", path}, args...)); err == nil {
			t.Fatalf("accepted %v", args)
		}
	}
	canceled, cancel := context.WithCancel(ctx)
	cancel()
	if run(canceled, []string{"-output", path, "-runs", "1"}) == nil {
		t.Fatal("accepted canceled run")
	}
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatal("failed run wrote result")
	}
	gate := fixtureGate(t.TempDir())
	if gate.Compile(ctx, base) == nil || gate.Test(ctx, expected) == nil {
		t.Fatal("ran unapproved candidate")
	}
}

func TestBenchmarkAndReplay(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	dir := t.TempDir()
	summary := filepath.Join(dir, "results", "summary.json")
	log := filepath.Join(dir, "replay.json")
	if err := run(ctx, []string{"-runs", "1", "-output", summary, "-replay", log}); err != nil {
		t.Fatal(err)
	}
	read := func(path string, value any) {
		t.Helper()
		b, err := os.ReadFile(path)
		if err != nil {
			t.Fatal(err)
		}
		if err := json.Unmarshal(b, value); err != nil {
			t.Fatal(err)
		}
	}
	var result report
	read(summary, &result)
	if result.At.IsZero() || result.Mode != mode || len(result.Artifact) != 64 || result.Outcome.Verdict != "CONTESTED" {
		t.Fatal(result)
	}
	for _, m := range []measurements{result.Coding, result.Research} {
		if m.Count != 1 || len(m.Samples) != 1 || m.Samples[0] <= 0 || m.P50 != m.Samples[0] || m.P95 != m.P50 {
			t.Fatal(m)
		}
	}
	var tape replay
	read(log, &tape)
	counts := map[string]int{}
	for i, e := range tape.Events {
		if e.Seq != i+1 || e.At.IsZero() || !json.Valid(e.Data) {
			t.Fatal(e)
		}
		counts[e.Kind]++
	}
	if counts["dag"] < 7 || counts["claims"] != 1 || counts["outbox"] != 2 || counts["ifc"] != 1 || counts["checkpoint"] != 1 {
		t.Fatal(counts)
	}
}
