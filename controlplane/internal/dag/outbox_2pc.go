package dag

import (
	"context"
	"crypto/ed25519"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"sort"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

type EffectClass string

const (
	PureRead       EffectClass = "PURE_READ"
	LocalMutation  EffectClass = "LOCAL_MUTATION"
	ExternalEffect EffectClass = "EXTERNAL_EFFECT"
)

var (
	ErrInvalidIntent   = errors.New("outbox: invalid intent")
	ErrIntentSignature = errors.New("outbox: invalid signature")
	ErrTxConflict      = errors.New("outbox: transaction ID already bound to different effects")
	ErrTxState         = errors.New("outbox: invalid transaction state")
	ErrTxBusy          = errors.New("outbox: transition in progress")
	ErrTxAborted       = errors.New("outbox: aborted")
)

// Effect order is significant within each partition. Payload is opaque.
type Effect struct {
	Class   EffectClass
	Target  string
	Payload []byte
}

// A single signature binds the whole ordered batch, preventing deletion,
// reordering, or splicing of otherwise individually authorized effects.
type SignedIntent struct {
	ID        string
	Effects   []Effect
	Signature []byte
}

func cloneEffects(effects []Effect) []Effect {
	batch := append([]Effect(nil), effects...)
	for i := range batch {
		batch[i].Payload = append([]byte(nil), batch[i].Payload...)
	}
	return batch
}

func intentDigest(id string, effects []Effect) ([32]byte, error) {
	valid := func(s string) bool {
		return s != "" && strings.TrimSpace(s) == s && utf8.ValidString(s) && !strings.ContainsRune(s, 0)
	}
	if !valid(id) || len(effects) == 0 {
		return [32]byte{}, ErrInvalidIntent
	}
	for _, e := range effects {
		if !valid(e.Target) || (e.Class != PureRead && e.Class != LocalMutation && e.Class != ExternalEffect) {
			return [32]byte{}, ErrInvalidIntent
		}
	}
	body, err := json.Marshal(struct {
		Domain, ID string
		Effects    []Effect
	}{"swarmos:outbox:v1", id, effects})
	if err != nil {
		return [32]byte{}, err
	}
	return sha256.Sum256(body), nil
}

func SignIntent(key ed25519.PrivateKey, id string, effects []Effect) (SignedIntent, error) {
	if len(key) != ed25519.PrivateKeySize {
		return SignedIntent{}, ErrIntentSignature
	}
	batch := cloneEffects(effects)
	digest, err := intentDigest(id, batch)
	if err != nil {
		return SignedIntent{}, err
	}
	return SignedIntent{id, batch, ed25519.Sign(key, digest[:])}, nil
}

// Participant.Prepare reserves resources without visible side effects. A
// failed vote may be followed by Abort, which must tolerate missing
// reservations. Commit and Compensate must
// deduplicate by key, including after a process restart. Compensate must
// tolerate an uncertain Commit result and undo only effects actually applied.
// Read commits must be side-effect free and release their reservations.
type Participant interface {
	Prepare(ctx context.Context, key string, payload []byte) error
	Commit(ctx context.Context, key string) error
	Abort(ctx context.Context, key string) error
	Compensate(ctx context.Context, key string) error
}

// ParticipantKey prevents a read-only grant from invoking a mutation handler.
type ParticipantKey struct {
	Class  EffectClass
	Target string
}
type OutboxState string

const (
	OutboxPreparing   OutboxState = "PREPARING"
	OutboxPrepared    OutboxState = "PREPARED"
	OutboxCommitting  OutboxState = "COMMITTING"
	OutboxCommitted   OutboxState = "COMMITTED"
	OutboxRollingBack OutboxState = "ROLLING_BACK"
	OutboxAborted     OutboxState = "ABORTED"
	OutboxInDoubt     OutboxState = "IN_DOUBT"
)

// OutboxRecord deliberately excludes payloads and handler errors.
type OutboxRecord struct {
	ID        string      `json:"id"`
	State     OutboxState `json:"state"`
	Reads     int         `json:"reads"`
	Mutations int         `json:"mutations"`
	External  int         `json:"external"`
}

type effectStep struct {
	class       EffectClass
	key         string
	participant Participant
	body        []byte
}

type outboxTx struct {
	record  OutboxRecord
	digest  [32]byte
	steps   []effectStep
	failure error
}

// Outbox serializes transitions per transaction, without holding a mutex
// across participant callbacks. The coordinator's journal is process-local.
type Outbox struct {
	mu           sync.Mutex
	trusted      ed25519.PublicKey
	participants map[ParticipantKey]Participant
	txs          map[string]*outboxTx
}

func NewOutbox(key ed25519.PublicKey, participants map[ParticipantKey]Participant) (*Outbox, error) {
	if len(key) != ed25519.PublicKeySize {
		return nil, ErrIntentSignature
	}
	b := &Outbox{trusted: append(ed25519.PublicKey(nil), key...), participants: make(map[ParticipantKey]Participant), txs: make(map[string]*outboxTx)}
	for k, p := range participants {
		if p == nil {
			return nil, ErrInvalidIntent
		}
		b.participants[k] = p
	}
	return b, nil
}

func (b *Outbox) Snapshot() []OutboxRecord {
	b.mu.Lock()
	records := make([]OutboxRecord, 0, len(b.txs))
	for _, tx := range b.txs {
		records = append(records, tx.record)
	}
	b.mu.Unlock()
	sort.Slice(records, func(i, j int) bool { return records[i].ID < records[j].ID })
	return records
}

func (b *Outbox) transition(tx *outboxTx, state OutboxState, failure error) {
	b.mu.Lock()
	tx.record.State = state
	tx.failure = failure
	b.mu.Unlock()
}

// Participant panics are failed votes or uncertain writes, never successful commits.
func invokeEffect(fn func() error) (err error) {
	defer func() {
		if recover() != nil {
			err = errors.New("outbox: participant panic")
		}
	}()
	return fn()
}

func (b *Outbox) Prepare(ctx context.Context, intent SignedIntent) error {
	batch := cloneEffects(intent.Effects)
	digest, err := intentDigest(intent.ID, batch)
	if err != nil {
		return err
	}
	if !ed25519.Verify(b.trusted, digest[:], intent.Signature) {
		return ErrIntentSignature
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	tx := &outboxTx{digest: digest, record: OutboxRecord{ID: intent.ID, State: OutboxPreparing}}
	for _, class := range []EffectClass{PureRead, LocalMutation, ExternalEffect} {
		for i, e := range batch {
			if e.Class != class {
				continue
			}
			p, ok := b.participants[ParticipantKey{class, e.Target}]
			if !ok {
				return fmt.Errorf("%w: unregistered participant", ErrInvalidIntent)
			}
			key := hex.EncodeToString(digest[:]) + fmt.Sprintf(":%d", i)
			tx.steps = append(tx.steps, effectStep{class, key, p, e.Payload})
			switch class {
			case PureRead:
				tx.record.Reads++
			case LocalMutation:
				tx.record.Mutations++
			case ExternalEffect:
				tx.record.External++
			}
		}
	}
	b.mu.Lock()
	if old := b.txs[intent.ID]; old != nil {
		defer b.mu.Unlock()
		if old.digest != digest {
			return ErrTxConflict
		}
		switch old.record.State {
		case OutboxPrepared, OutboxCommitted:
			return nil
		case OutboxAborted, OutboxInDoubt:
			return old.failure
		default:
			return ErrTxBusy
		}
	}
	b.txs[intent.ID] = tx
	b.mu.Unlock()
	for i, s := range tx.steps {
		if err := ctx.Err(); err != nil {
			return b.rollback(ctx, tx, i, 0, err)
		}
		err := invokeEffect(func() error { return s.participant.Prepare(ctx, s.key, s.body) })
		tx.steps[i].body = nil
		if err != nil {
			return b.rollback(ctx, tx, i+1, 0, fmt.Errorf("vote %s: %w", s.key, err))
		}
	}
	if err := ctx.Err(); err != nil {
		return b.rollback(ctx, tx, len(tx.steps), 0, err)
	}
	b.transition(tx, OutboxPrepared, nil)
	return nil
}

func (b *Outbox) begin(id string, desired OutboxState) (*outboxTx, error) {
	b.mu.Lock()
	defer b.mu.Unlock()
	tx := b.txs[id]
	if tx == nil {
		return nil, ErrTxState
	}
	switch tx.record.State {
	case OutboxPrepared:
		tx.record.State = desired
		return tx, nil
	case OutboxCommitted:
		if desired == OutboxCommitting {
			return nil, nil
		}
		return nil, ErrTxState
	case OutboxAborted:
		if desired == OutboxRollingBack {
			return nil, nil
		}
		return nil, tx.failure
	case OutboxInDoubt:
		return nil, tx.failure
	default:
		return nil, ErrTxBusy
	}
}

func (b *Outbox) Commit(ctx context.Context, id string) error {
	tx, err := b.begin(id, OutboxCommitting)
	if tx == nil {
		return err
	}
	for i, s := range tx.steps {
		if err := ctx.Err(); err != nil {
			return b.rollback(ctx, tx, len(tx.steps), i, err)
		}
		err := invokeEffect(func() error { return s.participant.Commit(ctx, s.key) })
		if err != nil {
			attempted := i + 1
			if s.class == PureRead {
				attempted = i
			}
			return b.rollback(ctx, tx, len(tx.steps), attempted, fmt.Errorf("commit %s: %w", s.key, err))
		}
	}
	tx.steps = nil
	b.transition(tx, OutboxCommitted, nil)
	return nil
}

func (b *Outbox) Abort(ctx context.Context, id string) error {
	tx, err := b.begin(id, OutboxRollingBack)
	if tx == nil {
		return err
	}
	return b.rollback(ctx, tx, len(tx.steps), 0, nil)
}

func (b *Outbox) rollback(ctx context.Context, tx *outboxTx, prepared, attempted int, cause error) error {
	b.transition(tx, OutboxRollingBack, nil)
	cleanup, cancel := context.WithTimeout(context.WithoutCancel(ctx), 30*time.Second)
	defer cancel()
	var failures []error
	for i := prepared - 1; i >= 0; i-- {
		s := tx.steps[i]
		var err error
		if i >= attempted {
			err = invokeEffect(func() error { return s.participant.Abort(cleanup, s.key) })
		} else if s.class != PureRead {
			err = invokeEffect(func() error { return s.participant.Compensate(cleanup, s.key) })
		}
		if err != nil {
			failures = append(failures, fmt.Errorf("rollback %s: %w", s.key, err))
		}
	}
	tx.steps = nil
	state := OutboxAborted
	if len(failures) > 0 {
		state = OutboxInDoubt
	}
	failure := errors.Join(ErrTxAborted, cause, errors.Join(failures...))
	b.transition(tx, state, failure)
	if cause == nil && len(failures) == 0 {
		return nil
	}
	return failure
}
