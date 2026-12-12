package dag

import (
	"context"
	"errors"
	"fmt"
	"net"
	"os"
	"path/filepath"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func leaseBrokerForTest(t *testing.T, root string) *LeaseBroker {
	t.Helper()
	b, err := NewLeaseBroker(root)
	if err != nil {
		t.Fatal(err)
	}
	return b
}

func TestLeaseAllOrNothing(t *testing.T) {
	root := t.TempDir()
	a, b := leaseBrokerForTest(t, root), leaseBrokerForTest(t, root)
	ctx := context.Background()
	symbol := Resource{SymbolWrite, "github.com/pkg.(*Item).Write"}
	lock := Resource{Lockfile, "build.lock"}
	schema := Resource{DatabaseSchema, "Dev/Sales"}
	first, err := a.TryAcquire(ctx, "first", symbol)
	if err != nil {
		t.Fatal(err)
	}
	defer first.Release()
	if _, err := b.TryAcquire(ctx, "second", symbol, schema, lock); !errors.Is(err, ErrLeaseBusy) {
		t.Fatal(err)
	}
	if _, err := os.Stat(filepath.Join(root, lock.Name)); !os.IsNotExist(err) {
		t.Fatalf("leaked lock %v", err)
	}
	next, err := b.TryAcquire(ctx, "third", lock, schema)
	if err != nil {
		t.Fatal(err)
	}
	defer next.Release()
	for _, r := range []Resource{lock, {DatabaseSchema, "dev/sales"}} {
		if _, err := a.TryAcquire(ctx, "fourth", r); !errors.Is(err, ErrLeaseBusy) {
			t.Fatalf("%v: %v", r, err)
		}
	}
	if err := next.Release(); err != nil {
		t.Fatal(err)
	}
	if err := first.Release(); err != nil {
		t.Fatal(err)
	}
	if files, err := os.ReadDir(root); err != nil || len(files) != 0 {
		t.Fatalf("leftovers %v %v", files, err)
	}
}

func TestLeaseRealLoopback(t *testing.T) {
	b := leaseBrokerForTest(t, t.TempDir())
	ctx := context.Background()
	first, err := b.TryAcquire(ctx, "server", Port(0))
	if err != nil {
		t.Fatal(err)
	}
	defer first.Release()
	socket, ok := first.Listener(0)
	if !ok {
		t.Fatal("missing listener")
	}
	addr := socket.Addr().(*net.TCPAddr)
	if !addr.IP.IsLoopback() || addr.Port == 0 {
		t.Fatal(addr)
	}
	requested := Port(uint16(addr.Port))
	if _, err := b.TryAcquire(ctx, "collision", requested); !errors.Is(err, ErrLeaseBusy) {
		t.Fatalf("expected contention, got %v", err)
	}
	if err := first.Release(); err != nil {
		t.Fatal(err)
	}
	again, err := b.TryAcquire(ctx, "next", requested)
	if err != nil {
		t.Fatal(err)
	}
	defer again.Release()
	if _, ok := again.Listener(0); ok {
		t.Fatal("unexpected listener")
	}
	if _, ok := again.Listener(uint16(addr.Port)); !ok {
		t.Fatal("missing fixed listener")
	}
}

func TestLeaseRejectInvalid(t *testing.T) {
	b := leaseBrokerForTest(t, t.TempDir())
	for _, r := range [][]Resource{
		nil, {{Lockfile, "../escape"}}, {{Lockfile, "C:\\escape"}}, {{Lockfile, ".schema-1.lock"}},
		{{Lockfile, "escape."}}, {{DatabaseSchema, "ab;drop"}}, {{SymbolWrite, "x\x00y"}},
		{{LoopbackPort, "01"}}, {{LoopbackPort, "65536"}}, {{"unknown", "test"}},
		{{DatabaseSchema, "MyDB"}, {DatabaseSchema, "mydb"}}, {Port(0), Port(0)},
	} {
		if _, err := b.TryAcquire(context.Background(), "test", r...); !errors.Is(err, ErrLeaseInvalid) {
			t.Errorf("%v: %v", r, err)
		}
	}
	if _, err := b.TryAcquire(context.Background(), " ", Port(0)); !errors.Is(err, ErrLeaseInvalid) {
		t.Fatal(err)
	}
}

func TestLeaseCancellation(t *testing.T) {
	b := leaseBrokerForTest(t, t.TempDir())
	ctx, cancel := context.WithCancel(context.Background())
	resource := Resource{SymbolWrite, "main.Handler"}
	held, err := b.Acquire(ctx, "writer", resource)
	if err != nil {
		t.Fatal(err)
	}
	defer held.Release()
	cancel()
	if _, err := b.Acquire(ctx, "canceled", Port(0)); !errors.Is(err, context.Canceled) {
		t.Fatal(err)
	}
	wait, stop := context.WithTimeout(context.Background(), 40*time.Millisecond)
	defer stop()
	if _, err := b.Acquire(wait, "reader", resource); !errors.Is(err, context.DeadlineExceeded) {
		t.Fatal(err)
	}
}

func TestLeaseParallelWriters(t *testing.T) {
	root := t.TempDir()
	brokers := []*LeaseBroker{leaseBrokerForTest(t, root), leaseBrokerForTest(t, root)}
	ctx, cancel := context.WithTimeout(context.Background(), 8*time.Second)
	defer cancel()
	var writers, completed atomic.Int32
	var wg sync.WaitGroup
	for i := 0; i < 12; i++ {
		wg.Add(1)
		go func(i int) {
			defer wg.Done()
			resources := []Resource{{DatabaseSchema, "audit"}, {SymbolWrite, "audit.Save"}}
			if i%2 == 1 {
				resources[0], resources[1] = resources[1], resources[0]
			}
			err := brokers[i%2].WithLease(ctx, fmt.Sprint(i), resources, func(l *Lease) error {
				if writers.Add(1) != 1 {
					t.Error("concurrent write")
				}
				time.Sleep(time.Millisecond)
				writers.Add(-1)
				completed.Add(1)
				return nil
			})
			if err != nil {
				t.Error(err)
			}
		}(i)
	}
	wg.Wait()
	if completed.Load() != 12 {
		t.Fatal(completed.Load())
	}
}

func TestLeaseCleanupAfterPanicAndFailure(t *testing.T) {
	b := leaseBrokerForTest(t, t.TempDir())
	r := []Resource{{Lockfile, "audit.lock"}}
	ctx := context.Background()
	failure := errors.New("abort")
	func() {
		defer func() {
			if recover() != failure {
				t.Error("panic lost")
			}
		}()
		_ = b.WithLease(ctx, "panic", r, func(*Lease) error { panic(failure) })
	}()
	ctx, stop := context.WithTimeout(ctx, time.Second)
	defer stop()
	if err := b.WithLease(ctx, "error", r, func(*Lease) error { return failure }); !errors.Is(err, failure) {
		t.Fatal(err)
	}
	l, err := b.TryAcquire(ctx, "final", r...)
	if err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for i := 0; i < 8; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if err := l.Release(); err != nil {
				t.Error(err)
			}
		}()
	}
	wg.Wait()
}

func TestLeaseProtectExistingFile(t *testing.T) {
	root := t.TempDir()
	b := leaseBrokerForTest(t, root)
	name := filepath.Join(root, "owner.lock")
	if err := os.WriteFile(name, []byte("existing"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := b.TryAcquire(context.Background(), "other", Resource{Lockfile, "owner.lock"}); !errors.Is(err, ErrLeaseBusy) {
		t.Fatal(err)
	}
	if data, err := os.ReadFile(name); err != nil || string(data) != "existing" {
		t.Fatalf("file modified: %s %v", data, err)
	}
}
