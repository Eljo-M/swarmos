// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Eljo Mustafaj <mustafajeljo@gmail.com>

// Package focus serializes operator-approved proposals to one local GUI.
package focus

import (
	"bufio"
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"io"
	"slices"
	"strconv"
	"sync"
	"unicode"
	"unicode/utf8"
)

var (
	ErrDisarmed = errors.New("focus: companion is not armed")
	ErrDenied   = errors.New("focus: operator declined proposal")
	ErrInvalid  = errors.New("focus: invalid proposal")
	ErrFull     = errors.New("focus: queue full")
)

type proposal struct {
	ID    string `json:"id"`
	Agent string `json:"agent"`
	Color string `json:"color"`
	Text  string `json:"text"`
}

type ticket struct {
	proposal
	ctx    context.Context
	result chan error
}

type response struct {
	ID     string `json:"id"`
	Status string `json:"status"`
	Detail string `json:"detail"`
}

// Reject duplicate, missing or non-string fields before interpreting an arm
// or approval. Decoding straight into a struct would accept duplicate keys.
func decode(line []byte) (response, bool) {
	var r response
	if !utf8.Valid(line) || !json.Valid(line) {
		return r, false
	}
	d := json.NewDecoder(bytes.NewReader(line))
	if first, _ := d.Token(); first != json.Delim('{') {
		return r, false
	}
	fields := map[string]*string{"id": &r.ID, "status": &r.Status, "detail": &r.Detail}
	for d.More() {
		token, _ := d.Token()
		key, ok := token.(string)
		if !ok || fields[key] == nil {
			return r, false
		}
		value, _ := d.Token()
		text, ok := value.(string)
		if !ok {
			return r, false
		}
		*fields[key] = text
		delete(fields, key)
	}
	return r, len(fields) == 0
}

// Bridge owns a single companion session. A stopped session cannot restart.
type Bridge struct {
	ctx  context.Context
	stop context.CancelFunc
	done chan struct{}
	wake chan struct{}
	emit func(string, any) error

	mu     sync.Mutex
	armed  bool
	seq    uint64
	queue  []*ticket
	active *ticket
}

func connect(parent context.Context, in io.WriteCloser, out io.ReadCloser, kill func(), wait func() error, emit func(string, any) error) *Bridge {
	ctx, stop := context.WithCancel(parent)
	b := &Bridge{ctx: ctx, stop: stop, emit: emit, done: make(chan struct{}), wake: make(chan struct{}, 1)}
	var workers sync.WaitGroup
	workers.Add(2)
	go func() {
		defer workers.Done()
		defer stop()
		b.write(json.NewEncoder(in))
	}()
	go func() {
		defer workers.Done()
		defer stop()
		r := bufio.NewReaderSize(out, 4096)
		for ctx.Err() == nil {
			line, err := r.ReadSlice('\n')
			if err != nil {
				return
			}
			reply, ok := decode(line)
			if !ok || !b.receive(reply) {
				return
			}
		}
	}()
	go func() {
		defer close(b.done)
		<-ctx.Done()
		b.mu.Lock()
		b.disarm()
		b.mu.Unlock()
		kill()
		in.Close()
		out.Close()
		workers.Wait()
		_ = wait()
		_ = b.publish("", "stopped", "Companion stopped")
	}()
	return b
}

func (b *Bridge) Close() error {
	b.stop()
	<-b.done
	return nil
}

// Running distinguishes a disarmed companion from one that has exited.
func (b *Bridge) Running() bool {
	return b != nil && b.ctx.Err() == nil
}

func (b *Bridge) Armed() bool {
	b.mu.Lock()
	defer b.mu.Unlock()
	return b.armed && b.ctx.Err() == nil
}

func valid(agent, color, text string) bool {
	switch agent {
	case "plan", "minutes", "register", "challenge", "rows", "decision":
	default:
		return false
	}
	if len(color) != 7 || color[0] != '#' || len(text) == 0 || len(text) > 160*utf8.UTFMax || !utf8.ValidString(text) {
		return false
	}
	if _, err := hex.DecodeString(color[1:]); err != nil {
		return false
	}
	n, units := 0, 0
	for _, r := range text {
		n++
		units++
		if r > 0xffff {
			units++
		}
		if !unicode.IsPrint(r) || n > 160 || units > 256 {
			return false
		}
	}
	return true
}

// Submit waits for the companion's decision on this exact proposal. If
// cancellation races an outstanding prompt, terminate the session to revoke it.
func (b *Bridge) Submit(ctx context.Context, agent, color, text string) error {
	if !valid(agent, color, text) {
		return ErrInvalid
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	b.mu.Lock()
	if !b.armed || b.ctx.Err() != nil {
		b.mu.Unlock()
		return ErrDisarmed
	}
	if len(b.queue) >= 64 {
		b.mu.Unlock()
		return ErrFull
	}
	b.seq++
	t := &ticket{proposal{strconv.FormatUint(b.seq, 10), agent, color, text}, ctx, make(chan error, 1)}
	b.queue = append(b.queue, t)
	b.signal()
	b.mu.Unlock()

	select {
	case err := <-t.result:
		return err
	case <-ctx.Done():
		b.mu.Lock()
		defer b.mu.Unlock()
		if b.active == t {
			b.stop()
		} else if i := slices.Index(b.queue, t); i >= 0 {
			b.queue = slices.Delete(b.queue, i, i+1)
		} else {
			return <-t.result
		}
		return ctx.Err()
	}
}

func (b *Bridge) signal() {
	select {
	case b.wake <- struct{}{}:
	default:
	}
}

// Only this writer may claim the focus token. No second request crosses
// stdin until a matching applied or denied response releases the token.
func (b *Bridge) write(enc *json.Encoder) {
	for {
		select {
		case <-b.ctx.Done():
			return
		case <-b.wake:
		}
		b.mu.Lock()
		if !b.armed || b.active != nil || len(b.queue) == 0 || b.ctx.Err() != nil {
			b.mu.Unlock()
			continue
		}
		t := b.queue[0]
		b.queue = slices.Delete(b.queue, 0, 1)
		if err := t.ctx.Err(); err != nil {
			t.result <- err
			b.signal()
			b.mu.Unlock()
			continue
		}
		b.active = t
		b.mu.Unlock()
		if enc.Encode(t.proposal) != nil {
			return
		}
	}
}

func (b *Bridge) disarm() {
	b.armed = false
	if b.active != nil {
		b.active.result <- ErrDisarmed
		b.active = nil
	}
	for _, t := range b.queue {
		t.result <- ErrDisarmed
	}
	b.queue = nil
}

func (b *Bridge) publish(agent, status, detail string) error {
	return b.emit("native", map[string]string{"agent": agent, "status": status, "detail": detail})
}

func (b *Bridge) receive(r response) bool {
	b.mu.Lock()
	agent, detail, ok := b.transition(r)
	if !ok {
		b.stop()
	}
	b.mu.Unlock()
	return ok && b.publish(agent, r.Status, detail) == nil
}

// Only a fixed vocabulary reaches public telemetry. The companion may
// include private text or window titles in its free-form detail field.
func (b *Bridge) transition(r response) (agent, detail string, ok bool) {
	if b.ctx.Err() != nil {
		return "", "", false
	}
	switch r.Status {
	case "ready", "armed", "disarmed":
		if r.ID != "" {
			return "", "", false
		}
		if r.Status == "armed" {
			b.armed = true
		} else {
			b.disarm()
		}
		if r.Detail == "overlay on" || r.Detail == "overlay off" {
			detail = r.Detail
		}
		return "", detail, true
	case "applied", "denied":
		t := b.active
		if t == nil || t.ID != r.ID || t.ctx.Err() != nil {
			return "", "", false
		}
		var err error
		if r.Status == "denied" {
			err = ErrDenied
		}
		t.result <- err
		b.active = nil
		b.signal()
		return t.Agent, "", true
	default:
		// Escape, a stopped event, or an unknown response ends the session.
		return "", "", false
	}
}
