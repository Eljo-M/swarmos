package workflow

import (
	"context"
	"errors"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestScenario(t *testing.T) {
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	var digest string
	for range 3 {
		counts := map[string]int{}
		result, err := Scenario(context.Background(), h, func(kind string, value any) error { counts[kind]++; return nil })
		if err != nil {
			t.Fatal(err)
		}
		if result.Verdict != kernelbridge.Contested || len(result.Digest) != 64 || len(result.Snapshot) != 64 || digest != "" && digest != result.Digest {
			t.Fatal(result)
		}
		digest = result.Digest
		for key, n := range map[string]int{"dag": 21, "ifc": 1, "outbox": 2, "claims": 1, "checkpoint": 1} {
			if counts[key] != n {
				t.Fatalf("unexpected %s count: %v", key, counts)
			}
		}
	}
	failure := errors.New("stream closed")
	_, err = Scenario(context.Background(), h, func(string, any) error { return failure })
	if !errors.Is(err, failure) {
		t.Fatal(err)
	}
}
