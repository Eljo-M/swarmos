//go:build !linux || nocgo || !cgo

package kernelbridge

import (
	"bytes"
	"math"
	"sync"
	"testing"
)

func TestPortableSignedExecutionFailsClosed(t *testing.T) {
	h, err := Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	request := []byte(`{"argv":["/usr/bin/true"],"timeout_ms":5000}`)
	raw, r, err := h.CallSigned(Exec, request, make([]byte, 32), receiptTS)
	if err != ErrUnsupported || raw != nil || r.Signature != nil {
		t.Fatal(r, err)
	}
}

func testMirror(t *testing.T) Kernel {
	t.Helper()
	var grants []Grant
	for _, principal := range []string{"planner", "scout"} {
		for _, key := range []string{"a", "b"} {
			for _, op := range []string{"read", "write"} {
				grants = append(grants, Grant{principal, op, key, Secret, true})
			}
		}
	}
	k, err := New(grants)
	if err != nil {
		t.Fatal(err)
	}
	return k
}

func TestJoin(t *testing.T) {
	trusted := Label{"planner", Trusted, Secret}
	untrusted := Label{"planner", Untrusted, Public}
	want := Label{"planner", Untrusted, Secret}
	for _, pair := range [][2]Label{{trusted, untrusted}, {untrusted, trusted}, {want, want}} {
		if got, err := pair[0].Join(pair[1]); err != nil || got != want {
			t.Fatalf("join %v = %v, %v", pair, got, err)
		}
	}
	if _, err := trusted.Join(Label{"scout", Trusted, Public}); err != ErrDenied {
		t.Fatalf("cross-principal join = %v", err)
	}
	if _, err := trusted.Join(Label{}); err != ErrInvalid {
		t.Fatalf("missing label = %v", err)
	}
}

func TestCapabilityEnforcement(t *testing.T) {
	g := Grant{"planner", "publish", "report", Internal, false}
	if _, err := New([]Grant{g, g}); err != ErrInvalid {
		t.Fatalf("duplicate grant = %v", err)
	}
	if _, err := New([]Grant{{}}); err != ErrInvalid {
		t.Fatalf("empty grant = %v", err)
	}
	grants := []Grant{g}
	k, err := New(grants)
	if err != nil {
		t.Fatal(err)
	}
	grants[0].Clearance = Secret
	grants[0].AllowUntrusted = true
	for _, tc := range []struct {
		op, resource string
		label        Label
		want         error
	}{
		{"publish", "report", Label{"planner", Trusted, Public}, nil},
		{"publish", "report", Label{"planner", Trusted, Internal}, nil},
		{"publish", "report", Label{"planner", Trusted, Secret}, ErrDenied},
		{"publish", "report", Label{"planner", Untrusted, Public}, ErrDenied},
		{"publish", "report", Label{"scout", Trusted, Public}, ErrDenied},
		{"publish", "report/1", Label{"planner", Trusted, Public}, ErrDenied},
		{"read", "report", Label{"planner", Trusted, Public}, ErrDenied},
		{"publish", "report", Label{"planner", Trusted, "unknown"}, ErrInvalid},
		{"publish", "report", Label{"planner", "", Public}, ErrInvalid},
		{"publish", "report\x00", Label{"planner", Trusted, Public}, ErrInvalid},
	} {
		if got := k.Check(tc.op, tc.resource, tc.label); got != tc.want {
			t.Errorf("%+v returned %v", tc, got)
		}
	}
}

func TestSnapshotIsolation(t *testing.T) {
	k := testMirror(t)
	original := []byte{0, 1, 255, 2}
	body := bytes.Clone(original)
	low := Label{"planner", Trusted, Public}
	high := Label{"planner", Untrusted, Secret}
	if err := k.Put("a", body, low); err != nil {
		t.Fatal(err)
	}
	body[0] = 12
	id, err := k.Snapshot()
	if err != nil {
		t.Fatal(err)
	}
	if err := k.Put("a", original, high); err != nil {
		t.Fatal(err)
	}
	if next, err := k.Snapshot(); err != nil || id == next {
		t.Fatal("snapshot lost the label change", err)
	}
	if err := k.Put("a", body, low); err != ErrDenied {
		t.Fatal("accepted a label downgrade", err)
	}
	if err := k.Put("a", body, Label{"scout", Untrusted, Secret}); err != ErrDenied {
		t.Fatal("allowed cross-principal overwrite", err)
	}
	if _, _, err := k.Get("a", "scout"); err != ErrDenied {
		t.Fatal("allowed cross-principal read", err)
	}
	for range 2 {
		if err := k.Put("b", body, low); err != nil {
			t.Fatal(err)
		}
		if err := k.Restore(id); err != nil {
			t.Fatal(err)
		}
		if _, _, err := k.Get("b", "planner"); err != ErrMissing {
			t.Fatal("restore retained later data", err)
		}
		if err := k.Restore("unknown"); err != ErrMissing {
			t.Fatal("unknown snapshot", err)
		}
		got, label, err := k.Get("a", "planner")
		if err != nil || !bytes.Equal(got, original) || label != low {
			t.Fatalf("restored %v %v %v", got, label, err)
		}
		got[0]++
		if now, err := k.Snapshot(); err != nil || now != id {
			t.Fatalf("snapshot changed to %q, %v", now, err)
		}
	}
}

func TestSnapshotOrderIndependent(t *testing.T) {
	var previous string
	for _, keys := range [][]string{{"a", "b"}, {"b", "a"}} {
		k := testMirror(t)
		for _, key := range keys {
			if err := k.Put(key, []byte(key), Label{"planner", Trusted, Internal}); err != nil {
				t.Fatal(err)
			}
		}
		id, err := k.Snapshot()
		if err != nil || id == "" || (previous != "" && previous != id) {
			t.Fatalf("id %q after %q, %v", id, previous, err)
		}
		previous = id
	}
}

func TestConcurrentRestore(t *testing.T) {
	k := testMirror(t)
	label := Label{"planner", Trusted, Public}
	var wg sync.WaitGroup
	for i := range 8 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for range 32 {
				if err := k.Put("a", []byte{byte(i)}, label); err != nil {
					t.Error(err)
					return
				}
				id, err := k.Snapshot()
				if err != nil {
					t.Error(err)
					return
				}
				if err := k.Restore(id); err != nil {
					t.Error(err)
					return
				}
				body, got, err := k.Get("a", "planner")
				if err != nil || got != label || len(body) != 1 || body[0] >= 8 {
					t.Errorf("invalid read %v %v %v", body, got, err)
					return
				}
			}
		}()
	}
	wg.Wait()
}

func TestGate(t *testing.T) {
	k := testMirror(t)
	for _, tc := range []struct {
		confidence, threshold float64
		conflict              bool
		want                  Verdict
		err                   error
	}{
		{0.9, 0.9, false, Abstain, nil}, {0.91, 0.9, false, Verified, nil},
		{0.89, 0.9, false, Abstain, nil},
		{1, 1.01, false, Abstain, nil},
		{1, 0.9, true, Contested, nil},
		{math.NaN(), 0.9, false, Abstain, ErrInvalid},
		{1, math.NaN(), false, Abstain, ErrInvalid},
		{1, math.Inf(1), false, Abstain, ErrInvalid},
		{1.1, 1, false, Abstain, ErrInvalid},
		{1, -0.1, false, Abstain, ErrInvalid},
	} {
		if got, err := k.Gate(tc.confidence, tc.threshold, tc.conflict); got != tc.want || err != tc.err {
			t.Errorf("%+v returned %s, %v", tc, got, err)
		}
	}
}
