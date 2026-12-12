package dag

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"net"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"
	"unicode/utf8"
)

type ResourceKind string

const (
	LoopbackPort   ResourceKind = "port"
	DatabaseSchema ResourceKind = "schema"
	Lockfile       ResourceKind = "lockfile"
	SymbolWrite    ResourceKind = "symbol"
)

// Resource names are stable across cooperating processes. Schemas use
// [database/]schema (unquoted identifiers); symbols use a case-sensitive,
// fully qualified identifier supplied by the language frontend. Lockfiles
// are lowercase basenames in the broker directory, never arbitrary paths.
type Resource struct {
	Kind ResourceKind `json:"kind"`
	Name string       `json:"name"`
}

// Port(0) asks the OS for an available IPv4 loopback port.
func Port(n uint16) Resource {
	return Resource{LoopbackPort, strconv.Itoa(int(n))}
}

var (
	ErrLeaseBusy    = errors.New("resource is already leased")
	ErrLeaseInvalid = errors.New("invalid lease request")
	ErrLeaseLost    = errors.New("lease lock was removed or replaced")
	schemaPattern   = regexp.MustCompile(`^([a-z_][a-z0-9_]{0,62}/)?[a-z_][a-z0-9_]{0,62}$`)
	lockPattern     = regexp.MustCompile(`^[a-z0-9][a-z0-9_.-]{0,119}$`)
)

func validLeaseName(s string) bool {
	return s != "" && len(s) <= 1024 && strings.TrimSpace(s) == s &&
		utf8.ValidString(s) && !strings.ContainsAny(s, "\x00\r\n")
}

func (r Resource) canonical() (Resource, error) {
	if validLeaseName(r.Name) {
		switch r.Kind {
		case LoopbackPort:
			n, err := strconv.ParseUint(r.Name, 10, 16)
			if err == nil && r == Port(uint16(n)) {
				return r, nil
			}
		case DatabaseSchema:
			r.Name = strings.ToLower(r.Name)
			if schemaPattern.MatchString(r.Name) {
				return r, nil
			}
		case Lockfile:
			if lockPattern.MatchString(r.Name) && !strings.HasSuffix(r.Name, ".") && filepath.IsLocal(r.Name) {
				return r, nil
			}
		case SymbolWrite:
			return r, nil
		}
	}
	return Resource{}, fmt.Errorf("%w: %q %q", ErrLeaseInvalid, r.Kind, r.Name)
}

// LeaseBroker coordinates processes sharing one trusted, local lock directory.
// Schema and symbol locks are advisory. A crashed process leaves its owner
// record for inspection instead of silently allowing a second writer.
type LeaseBroker struct {
	root string
}

func NewLeaseBroker(root string) (*LeaseBroker, error) {
	if strings.TrimSpace(root) == "" {
		return nil, ErrLeaseInvalid
	}
	root, err := filepath.Abs(root)
	if err != nil {
		return nil, err
	}
	if err := os.MkdirAll(root, 0700); err != nil {
		return nil, err
	}
	info, err := os.Lstat(root)
	if err != nil {
		return nil, err
	}
	if !info.IsDir() {
		return nil, fmt.Errorf("%w: lock root must be a directory", ErrLeaseInvalid)
	}
	return &LeaseBroker{root: root}, nil
}

type heldResource struct {
	resource Resource
	socket   net.Listener
	cleanup  func() error
}

// Lease owns a complete resource set. Release is safe to call concurrently.
// Acquisition cancellation does not revoke a lease while its owner is writing.
type Lease struct {
	held []heldResource
	once sync.Once
	err  error
}

// Listener returns the already-bound socket, avoiding a probe-then-bind race.
// Use the requested number, including zero for a dynamically assigned port.
// The socket is only usable until Release.
func (l *Lease) Listener(requested uint16) (net.Listener, bool) {
	for _, h := range l.held {
		if h.resource == Port(requested) {
			return h.socket, true
		}
	}
	return nil, false
}

func (l *Lease) Release() error {
	l.once.Do(func() {
		for i := len(l.held) - 1; i >= 0; i-- {
			if err := l.held[i].cleanup(); err != nil {
				l.err = errors.Join(l.err, err)
			}
		}
	})
	return l.err
}

func (b *LeaseBroker) reserve(ctx context.Context, owner string, r Resource) (heldResource, error) {
	h := heldResource{resource: r}
	if r.Kind == LoopbackPort {
		var config net.ListenConfig
		listener, err := config.Listen(ctx, "tcp4", net.JoinHostPort("127.0.0.1", r.Name))
		if err != nil {
			if errors.Is(err, syscall.EADDRINUSE) || (runtime.GOOS == "windows" && errors.Is(err, syscall.Errno(10048))) {
				return h, fmt.Errorf("%w: %w", ErrLeaseBusy, err)
			}
			return h, err
		}
		h.socket = listener
		h.cleanup = func() error {
			err := listener.Close()
			if errors.Is(err, net.ErrClosed) {
				return nil
			}
			return err
		}
		return h, nil
	}

	name := r.Name
	if r.Kind != Lockfile {
		name = fmt.Sprintf(".%s-%x.lock", r.Kind, sha256.Sum256([]byte(r.Name)))
	}
	path := filepath.Join(b.root, name)
	file, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_EXCL, 0600)
	if err != nil {
		if errors.Is(err, fs.ErrExist) {
			return h, fmt.Errorf("%w: %s %q", ErrLeaseBusy, r.Kind, r.Name)
		}
		return h, err
	}
	// Keep the handle open so the OS cannot recycle its file identity.
	h.cleanup = func() error {
		owned, statErr := file.Stat()
		current, pathErr := os.Lstat(path)
		closeErr := file.Close()
		if statErr != nil || pathErr != nil || !os.SameFile(owned, current) {
			return errors.Join(fmt.Errorf("%w: %s", ErrLeaseLost, path), statErr, pathErr, closeErr)
		}
		return errors.Join(closeErr, os.Remove(path))
	}
	record := struct {
		Owner    string   `json:"owner"`
		PID      int      `json:"pid"`
		Resource Resource `json:"resource"`
	}{owner, os.Getpid(), r}
	if err := json.NewEncoder(file).Encode(record); err != nil {
		return heldResource{}, errors.Join(err, h.cleanup())
	}
	return h, nil
}

func leaseOrder(owner string, requested []Resource) ([]Resource, error) {
	if !validLeaseName(owner) || len(requested) == 0 {
		return nil, ErrLeaseInvalid
	}
	ordered := make([]Resource, len(requested))
	seen := make(map[Resource]bool, len(requested))
	for i, raw := range requested {
		r, err := raw.canonical()
		if err != nil {
			return nil, err
		}
		if seen[r] {
			return nil, fmt.Errorf("%w: duplicate %v", ErrLeaseInvalid, r)
		}
		ordered[i], seen[r] = r, true
	}
	sort.Slice(ordered, func(i, j int) bool {
		a, c := ordered[i], ordered[j]
		if a == Port(0) || c == Port(0) {
			return c == Port(0) && a != c
		}
		if a.Kind == c.Kind {
			return a.Name < c.Name
		}
		return a.Kind < c.Kind
	})
	return ordered, nil
}

// acquire makes one attempt at a time and never sleeps holding a partial set.
// Polling also observes other processes and port owners outside this broker.
func (b *LeaseBroker) acquire(ctx context.Context, wait bool, owner string, requested []Resource) (*Lease, error) {
	ordered, err := leaseOrder(owner, requested)
	if err != nil {
		return nil, err
	}
	delay := time.Millisecond
	transient := 0
	for {
		lease := &Lease{}
		for _, r := range ordered {
			if err = ctx.Err(); err != nil {
				break
			}
			var held heldResource
			held, err = b.reserve(ctx, owner, r)
			if err != nil {
				break
			}
			lease.held = append(lease.held, held)
		}
		if err == nil {
			err = ctx.Err()
		}
		if err == nil {
			return lease, nil
		}
		if releaseErr := lease.Release(); releaseErr != nil {
			return nil, errors.Join(err, releaseErr)
		}
		// Windows can report access denied while the previous writer's
		// lock is delete-pending. Limit retries so a real ACL denial
		// remains visible even when the caller has no deadline.
		if wait && runtime.GOOS == "windows" && errors.Is(err, fs.ErrPermission) && transient < 2 {
			transient++
		} else if !wait || !errors.Is(err, ErrLeaseBusy) {
			return nil, err
		} else {
			transient = 0
		}
		timer := time.NewTimer(delay)
		select {
		case <-ctx.Done():
			timer.Stop()
			return nil, ctx.Err()
		case <-timer.C:
			delay = min(delay*2, 50*time.Millisecond)
		}
	}
}

// Acquire waits until all requested resources are available or ctx ends.
func (b *LeaseBroker) Acquire(ctx context.Context, owner string, requested ...Resource) (*Lease, error) {
	return b.acquire(ctx, true, owner, requested)
}

// TryAcquire returns ErrLeaseBusy on contention without waiting.
func (b *LeaseBroker) TryAcquire(ctx context.Context, owner string, requested ...Resource) (*Lease, error) {
	return b.acquire(ctx, false, owner, requested)
}

// WithLease releases even if run panics. On normal return both operation
// failures and cleanup failures are preserved.
func (b *LeaseBroker) WithLease(ctx context.Context, owner string, requested []Resource, run func(*Lease) error) (err error) {
	if run == nil {
		return ErrLeaseInvalid
	}
	lease, err := b.Acquire(ctx, owner, requested...)
	if err != nil {
		return err
	}
	defer func() { err = errors.Join(err, lease.Release()) }()
	return run(lease)
}
