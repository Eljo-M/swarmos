package dag

import (
	"context"
	"crypto/ed25519"
	"errors"
	"strings"
	"sync"
	"testing"
)

type effectProbe struct {
	name                        string
	calls                       *[]string
	voteErr, commitErr, undoErr error
	beforeCommit                func()
	key                         string
}

func (p *effectProbe) record(ctx context.Context, key, op string) error {
	if ctx.Err() != nil {
		return ctx.Err()
	}
	if key == "" || p.key != key {
		return errors.New("bad idempotency key")
	}
	*p.calls = append(*p.calls, op+p.name)
	return nil
}
func (p *effectProbe) Prepare(ctx context.Context, key string, payload []byte) error {
	p.key = key
	if err := p.record(ctx, key, "p"); err != nil {
		return err
	}
	return p.voteErr
}
func (p *effectProbe) Commit(ctx context.Context, key string) error {
	if err := p.record(ctx, key, "c"); err != nil {
		return err
	}
	if p.beforeCommit != nil {
		p.beforeCommit()
	}
	return p.commitErr
}
func (p *effectProbe) Abort(ctx context.Context, key string) error { return p.record(ctx, key, "a") }
func (p *effectProbe) Compensate(ctx context.Context, key string) error {
	if err := p.record(ctx, key, "u"); err != nil {
		return err
	}
	return p.undoErr
}

type effectFixture struct {
	b       *Outbox
	signing ed25519.PrivateKey
	intent  SignedIntent
	r, m, e *effectProbe
	calls   []string
}

func setupEffects(t *testing.T) *effectFixture {
	t.Helper()
	pub, key, err := ed25519.GenerateKey(nil)
	if err != nil {
		t.Fatal(err)
	}
	f := &effectFixture{signing: key}
	probe := func(n string) *effectProbe { return &effectProbe{name: n, calls: &f.calls} }
	f.r, f.m, f.e = probe("r"), probe("m"), probe("e")
	f.b, err = NewOutbox(pub, map[ParticipantKey]Participant{{PureRead, "read"}: f.r, {LocalMutation, "write"}: f.m, {ExternalEffect, "deliver"}: f.e})
	if err != nil {
		t.Fatal(err)
	}
	f.intent, err = SignIntent(key, "t", []Effect{{ExternalEffect, "deliver", []byte("msg")}, {LocalMutation, "write", nil}, {PureRead, "read", nil}})
	if err != nil {
		t.Fatal(err)
	}
	return f
}
func (f *effectFixture) expect(t *testing.T, state OutboxState, calls string) {
	t.Helper()
	got := f.b.Snapshot()
	if len(got) != 1 || got[0] != (OutboxRecord{"t", state, 1, 1, 1}) || strings.Join(f.calls, " ") != calls {
		t.Fatalf("records=%+v calls=%v", got, f.calls)
	}
}
func TestOutboxRejectsTamperingAndWrongPartition(t *testing.T) {
	f := setupEffects(t)
	ctx := context.Background()
	for _, mutate := range []func(*SignedIntent){
		func(i *SignedIntent) { i.Effects[0].Payload[0]++ },
		func(i *SignedIntent) { i.ID = "other" },
		func(i *SignedIntent) { i.Effects = i.Effects[:2] },
		func(i *SignedIntent) { i.Effects[0], i.Effects[1] = i.Effects[1], i.Effects[0] },
		func(i *SignedIntent) { i.Signature = nil },
	} {
		i := f.intent
		i.Effects = cloneEffects(i.Effects)
		mutate(&i)
		if err := f.b.Prepare(ctx, i); !errors.Is(err, ErrIntentSignature) {
			t.Fatal(err)
		}
	}
	i, err := SignIntent(f.signing, "t", []Effect{{PureRead, "deliver", nil}})
	if err != nil {
		t.Fatal(err)
	}
	if err = f.b.Prepare(ctx, i); !errors.Is(err, ErrInvalidIntent) {
		t.Fatal(err)
	}
	if len(f.calls) != 0 || len(f.b.Snapshot()) != 0 {
		t.Fatal("rejected intents reached outbox")
	}
}
func TestOutboxPartitionReplayAndConcurrency(t *testing.T) {
	f := setupEffects(t)
	ctx := context.Background()
	for range 2 {
		if err := f.b.Prepare(ctx, f.intent); err != nil {
			t.Fatal(err)
		}
	}
	f.expect(t, OutboxPrepared, "pr pm pe")
	if f.m.key == f.e.key || f.m.key == f.r.key {
		t.Fatal("key collision")
	}
	other, err := SignIntent(f.signing, "t", f.intent.Effects[:1])
	if err != nil {
		t.Fatal(err)
	}
	if err = f.b.Prepare(ctx, other); !errors.Is(err, ErrTxConflict) {
		t.Fatal(err)
	}
	started, release := make(chan struct{}), make(chan struct{})
	f.m.beforeCommit = func() { close(started); <-release }
	done := make(chan error, 1)
	go func() { done <- f.b.Commit(ctx, "t") }()
	<-started
	var wg sync.WaitGroup
	for range 16 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if f.b.Snapshot()[0].State != OutboxCommitting {
				t.Error("state")
			}
			for _, err := range []error{f.b.Commit(ctx, "t"), f.b.Abort(ctx, "t"), f.b.Prepare(ctx, f.intent)} {
				if !errors.Is(err, ErrTxBusy) {
					t.Errorf("busy: %v", err)
				}
			}
		}()
	}
	wg.Wait()
	close(release)
	if err := <-done; err != nil {
		t.Fatal(err)
	}
	if err := f.b.Prepare(ctx, f.intent); err != nil {
		t.Fatal(err)
	}
	if err := f.b.Commit(ctx, "t"); err != nil {
		t.Fatal(err)
	}
	if err := f.b.Abort(ctx, "t"); !errors.Is(err, ErrTxState) {
		t.Fatal(err)
	}
	f.expect(t, OutboxCommitted, "pr pm pe cr cm ce")
}
func TestOutboxVoteAndRollback(t *testing.T) {
	f := setupEffects(t)
	ctx := context.Background()
	f.m.voteErr = errors.New("vote refused")
	if err := f.b.Prepare(ctx, f.intent); !errors.Is(err, f.m.voteErr) {
		t.Fatal(err)
	}
	f.expect(t, OutboxAborted, "pr pm am ar")
	if err := f.b.Commit(ctx, "t"); !errors.Is(err, ErrTxAborted) {
		t.Fatal(err)
	}
}
func TestOutboxUncertainDelivery(t *testing.T) {
	f := setupEffects(t)
	ctx := context.Background()
	f.e.commitErr = errors.New("lost reply")
	f.e.undoErr = errors.New("undo failed")
	if err := f.b.Prepare(ctx, f.intent); err != nil {
		t.Fatal(err)
	}
	for range 2 {
		err := f.b.Commit(ctx, "t")
		if !errors.Is(err, f.e.commitErr) || !errors.Is(err, f.e.undoErr) {
			t.Fatal(err)
		}
	}
	f.expect(t, OutboxInDoubt, "pr pm pe cr cm ce ue um")
}
func TestOutboxCleanupAfterCancellationOrPanic(t *testing.T) {
	for _, crash := range []bool{true, false} {
		f := setupEffects(t)
		ctx, cancel := context.WithCancel(context.Background())
		f.m.beforeCommit = func() {
			if crash {
				panic("interrupted")
			}
			cancel()
		}
		if err := f.b.Prepare(ctx, f.intent); err != nil {
			cancel()
			t.Fatal(err)
		}
		err := f.b.Commit(ctx, "t")
		cancel()
		if !errors.Is(err, ErrTxAborted) {
			t.Fatal(err)
		}
		f.expect(t, OutboxAborted, "pr pm pe cr cm ae um")
	}
}
func TestOutboxExplicitAbort(t *testing.T) {
	f := setupEffects(t)
	ctx := context.Background()
	if err := f.b.Prepare(ctx, f.intent); err != nil {
		t.Fatal(err)
	}
	for range 2 {
		if err := f.b.Abort(ctx, "t"); err != nil {
			t.Fatal(err)
		}
	}
	f.expect(t, OutboxAborted, "pr pm pe ae am ar")
}
