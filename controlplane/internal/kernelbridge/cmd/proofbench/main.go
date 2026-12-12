// Command proofbench compares prequential decisions with an independent
// reference stream and times detached signatures on distinct SHA-256 inputs.
package main

import (
	"bufio"
	"crypto/rand"
	"crypto/sha256"
	"encoding/binary"
	"encoding/json"
	"errors"
	"fmt"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"io"
	"os"
	"sort"
	"time"
)

type counts struct {
	Trials       int `json:"observations"`
	Diverged     int `json:"disagreements"`
	FalseAccepts int `json:"false_accepts"`
	Supported    int `json:"supported_accepts"`
}

func compare(in io.Reader, target float64) (counts, error) {
	var totals counts
	var n, k uint32
	read := func(v any) error { return binary.Read(in, binary.BigEndian, v) }
	if err := read(&n); err != nil {
		return totals, err
	}
	if err := read(&k); err != nil {
		return totals, err
	}
	if n < 1 || n > 1048576 || k < 1 || k > 1000000 {
		return totals, errors.New("invalid experiment size")
	}
	cal := make([]float64, n)
	if err := read(cal); err != nil {
		return totals, err
	}
	stream, err := kb.OpenACI(cal, target, .02, 0, 0)
	if err != nil {
		return totals, err
	}
	defer stream.Close()
	for i := uint32(0); i < k; i++ {
		var trial struct {
			Unsupported, Supported float64
			Error, Hit             uint8
		}
		if err = read(&trial); err != nil {
			return totals, err
		}
		if trial.Error > 1 || trial.Hit > 1 {
			return totals, errors.New("invalid reference")
		}
		hit, err := stream.Evaluate(trial.Supported, false)
		if err != nil {
			return totals, err
		}
		obs, err := stream.Evaluate(trial.Unsupported, true)
		if err != nil {
			return totals, err
		}
		if hit.Observations != uint64(i) || obs.Observations != uint64(i+1) || hit.LevelBefore != obs.LevelBefore {
			return totals, errors.New("counter mismatch")
		}
		if hit.Accepted {
			totals.Supported++
		}
		if obs.Accepted {
			totals.FalseAccepts++
		}
		if hit.Accepted != (trial.Hit == 1) || obs.Accepted != (trial.Error == 1) {
			totals.Diverged++
		}
		totals.Trials++
	}
	return totals, nil
}

func percentiles(ns []int64) map[string]int64 {
	sort.Slice(ns, func(i, j int) bool { return ns[i] < ns[j] })
	return map[string]int64{"p50_ns": ns[(len(ns)-1)/2], "p95_ns": ns[(95*len(ns)+99)/100-1]}
}

func signatures() (map[string]any, error) {
	seed := make([]byte, 32)
	defer clear(seed)
	if _, err := rand.Read(seed); err != nil {
		return nil, err
	}
	pk, err := kb.PublicKey(seed)
	if err != nil {
		return nil, err
	}
	sign, verify := make([]int64, 1000), make([]int64, 1000)
	for i := range sign {
		digest := sha256.Sum256([]byte(fmt.Sprintf("timing-input-%d", i)))
		ts := uint64(time.Now().UnixMilli())
		start := time.Now()
		r, err := kb.Sign(seed, kb.VerifiedExec, ts, digest[:])
		sign[i] = time.Since(start).Nanoseconds()
		if err != nil {
			return nil, err
		}
		start = time.Now()
		err = kb.Verify(pk, digest[:], r)
		verify[i] = time.Since(start).Nanoseconds()
		if err != nil {
			return nil, err
		}
		digest[i%32] ^= 1
		if !errors.Is(kb.Verify(pk, digest[:], r), kb.ErrDenied) {
			return nil, errors.New("invalid mutation outcome")
		}
	}
	return map[string]any{"inputs": len(sign), "valid": len(verify), "altered_rejected": len(verify), "sign": percentiles(sign), "verify": percentiles(verify), "method": "Low-level detached signatures over distinct synthetic 32-byte digests. One bit changed per negative control. Wall clock per operation, nearest rank, no warmup, excludes actual execution."}, nil
}

func run() error {
	in := bufio.NewReader(os.Stdin)
	var rows []counts
	for {
		if _, err := in.Peek(1); err == io.EOF {
			break
		} else if err != nil {
			return err
		}
		for _, alpha := range []float64{.10, .09} {
			r, err := compare(in, alpha)
			if err != nil {
				return err
			}
			rows = append(rows, r)
		}
	}
	if len(rows) == 0 {
		return errors.New("missing reference data")
	}
	proof, err := signatures()
	if err != nil {
		return err
	}
	return json.NewEncoder(os.Stdout).Encode(map[string]any{"receipts": proof, "aci_by_seed_alternating_nominal_and_conservative": rows})
}
func main() {
	if err := run(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
