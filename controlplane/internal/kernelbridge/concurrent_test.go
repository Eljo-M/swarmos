package kernelbridge

import (
	"encoding/json"
	"fmt"
	"math/rand"
	"slices"
	"sync"
	"testing"
)

// The small discrete score lattice deliberately creates ties. Integer
// arithmetic on tenths is an independent oracle for the order statistic.
// Each worker has its own seed. Scheduling may vary, the inputs cannot.
func TestConcurrentWireReplay(t *testing.T) {
	h := testHandle(t)
	const workers = 8
	const iterations = 1250
	start := make(chan struct{})
	var wg sync.WaitGroup
	for worker := range workers {
		wg.Add(1)
		go func() {
			defer wg.Done()
			r := rand.New(rand.NewSource(int64(7171 + worker)))
			<-start
			for i := range iterations {
				var err error
				switch i % 5 {
				case 0, 1, 2:
					err = checkRank(h, r)
				case 3:
					err = checkEgress(h, r)
				case 4:
					if i%2 == 0 {
						out, e := h.Call(Conformal, []byte(`{"alpha":0.75,"score":1,"calibration":[0,1],"score":0}`))
						if e != ErrInvalid || out != nil {
							err = fmt.Errorf("duplicate field: %s %v", out, e)
						}
					} else {
						out, e := h.Call(Operation(1024), []byte("{}"))
						if e != ErrUnsupported || out != nil {
							err = fmt.Errorf("unknown operation: %s %v", out, e)
						}
					}
				}
				if err != nil {
					t.Errorf("worker %d operation %d: %v", worker, i, err)
					return
				}
			}
		}()
	}
	close(start)
	wg.Wait()
}

func checkRank(h Handle, r *rand.Rand) error {
	n := 1 + r.Intn(25)
	alpha := 1 + r.Intn(9)
	score := float64(r.Intn(11)) / 10
	calibration := make([]float64, n)
	for i := range calibration {
		calibration[i] = float64(r.Intn(11)) / 10
	}
	request := map[string]any{"alpha": float64(alpha) / 10, "calibration": calibration, "score": score}
	var fields map[string]json.RawMessage
	if err := Invoke(h, Conformal, request, &fields); err != nil {
		return err
	}
	rank := ((n+1)*(10-alpha) + 9) / 10
	var actualRank int
	var threshold *float64
	var accepted *bool
	if len(fields) != 3 || json.Unmarshal(fields["rank"], &actualRank) != nil || actualRank != rank || json.Unmarshal(fields["threshold"], &threshold) != nil || json.Unmarshal(fields["accepted"], &accepted) != nil || accepted == nil {
		return fmt.Errorf("invalid rank or fields for %v: %s", request, fields)
	}
	slices.Sort(calibration)
	if rank > n {
		if threshold != nil || *accepted {
			return fmt.Errorf("unbounded quantile accepted for %v", request)
		}
	} else if threshold == nil || *threshold != calibration[rank-1] || *accepted != (score > calibration[rank-1]) {
		return fmt.Errorf("wrong gate decision for %v: %s", request, fields)
	}
	return nil
}

func checkEgress(h Handle, r *rand.Rand) error {
	labels := []Label{{"auditor", Trusted, Public}, {"auditor", Trusted, Public}}
	delegated := []string{"example.org"}
	reason := r.Intn(7)
	switch reason {
	case 1:
		labels[0].Integrity = Untrusted
	case 2:
		labels[1].Confidentiality = Secret
	case 3:
		labels[1].Principal = "other"
	case 4:
		delegated = []string{}
	}
	var reply struct {
		Allowed *bool  `json:"allowed"`
		Reason  string `json:"reason"`
	}
	request := map[string]any{"principal": "auditor", "domain": "example.org", "allow": []string{"example.org"}, "delegated": delegated, "labels": labels}
	if err := Invoke(h, IFC, request, &reply); err != nil {
		return err
	}
	if reply.Allowed == nil || *reply.Allowed != (reason == 0 || reason >= 5) || reply.Reason == "" {
		return fmt.Errorf("wrong egress decision for %v", request)
	}
	return nil
}
