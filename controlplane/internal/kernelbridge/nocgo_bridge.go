package kernelbridge

import (
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"hash"
	"maps"
	"math"
	"sort"
	"sync"
)

type capability struct {
	principal string
	operation string
	resource  string
}

// Immutable bodies let a snapshot share its data with the working map.
type object struct {
	body  string
	label Label
}

type mirror struct {
	policy map[capability]Grant
	mu     sync.RWMutex
	live   map[string]object
	saved  map[string]map[string]object
}

// New creates a local capability store for the tool gateway in either build.
// It cannot invoke the jail. Use Open for the versioned kernel interface.
// An empty policy denies every operation that reads or writes a labeled value.
func New(grants []Grant) (Kernel, error) {
	m := &mirror{
		policy: make(map[capability]Grant, len(grants)),
		live:   make(map[string]object),
		saved:  make(map[string]map[string]object),
	}
	for _, g := range grants {
		if !validName(g.Principal) || !validName(g.Operation) || !validName(g.Resource) || rank(g.Clearance) == 0 {
			return nil, ErrInvalid
		}
		k := capability{g.Principal, g.Operation, g.Resource}
		if _, exists := m.policy[k]; exists {
			return nil, ErrInvalid
		}
		m.policy[k] = g
	}
	return m, nil
}

func (m *mirror) Check(operation, resource string, input Label) error {
	if !input.Valid() || !validName(operation) || !validName(resource) {
		return ErrInvalid
	}
	g, ok := m.policy[capability{input.Principal, operation, resource}]
	if !ok || rank(input.Confidentiality) > rank(g.Clearance) || (input.Integrity == Untrusted && !g.AllowUntrusted) {
		return ErrDenied
	}
	return nil
}

func (m *mirror) Put(key string, body []byte, input Label) error {
	if err := m.Check("write", key, input); err != nil {
		return err
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	if previous, exists := m.live[key]; exists {
		joined, err := previous.label.Join(input)
		if err != nil || joined != input {
			return ErrDenied
		}
	}
	m.live[key] = object{string(body), input}
	return nil
}

func (m *mirror) Get(key, principal string) ([]byte, Label, error) {
	if !validName(key) || !validName(principal) {
		return nil, Label{}, ErrInvalid
	}
	if _, ok := m.policy[capability{principal, "read", key}]; !ok {
		return nil, Label{}, ErrDenied
	}
	m.mu.RLock()
	v, ok := m.live[key]
	m.mu.RUnlock()
	if !ok {
		return nil, Label{}, ErrMissing
	}
	if principal != v.label.Principal || m.Check("read", key, v.label) != nil {
		return nil, Label{}, ErrDenied
	}
	return []byte(v.body), v.label, nil
}

func writeField(h hash.Hash, field string) {
	var size [8]byte
	binary.BigEndian.PutUint64(size[:], uint64(len(field)))
	h.Write(size[:])
	h.Write([]byte(field))
}

// Snapshot hashes length-prefixed fields in key order. Labels participate in
// the digest so replay cannot silently replace the provenance of a value.
func (m *mirror) Snapshot() (string, error) {
	m.mu.RLock()
	view := maps.Clone(m.live)
	m.mu.RUnlock()
	keys := make([]string, 0, len(view))
	for key := range view {
		keys = append(keys, key)
	}
	sort.Strings(keys)
	h := sha256.New()
	writeField(h, "swarmos/workspace/v1")
	for _, key := range keys {
		v := view[key]
		writeField(h, key)
		writeField(h, v.label.Principal)
		writeField(h, string(v.label.Integrity))
		writeField(h, string(v.label.Confidentiality))
		writeField(h, v.body)
	}
	id := hex.EncodeToString(h.Sum(nil))
	m.mu.Lock()
	m.saved[id] = view
	m.mu.Unlock()
	return id, nil
}

func (m *mirror) Restore(id string) error {
	m.mu.Lock()
	defer m.mu.Unlock()
	view, exists := m.saved[id]
	if !exists {
		return ErrMissing
	}
	m.live = maps.Clone(view)
	return nil
}

// Gate consumes a calibrated strict threshold. A threshold above one
// represents abstention on all inputs when calibration data is insufficient.
func (m *mirror) Gate(confidence, threshold float64, conflict bool) (Verdict, error) {
	if math.IsNaN(confidence) || confidence < 0 || confidence > 1 ||
		math.IsNaN(threshold) || math.IsInf(threshold, 0) || threshold < 0 {
		return Abstain, ErrInvalid
	}
	if conflict {
		return Contested, nil
	}
	if confidence <= threshold {
		return Abstain, nil
	}
	return Verified, nil
}
