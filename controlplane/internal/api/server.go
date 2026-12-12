// Package api exposes local control operations and a bounded stream of public events.
package api

import (
	"bytes"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/json"
	"errors"
	"io"
	"mime"
	"net"
	"net/http"
	"net/url"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/verifier"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
)

const (
	maxEvents       = 512
	maxEventBytes   = 1 << 20
	maxReplayBytes  = 8 << 20
	maxClients      = 32
	maxRequestBytes = 512 << 10
)

var (
	ErrClosed = errors.New("telemetry closed")
	ErrEvent  = errors.New("invalid or oversized event")
	validKind = regexp.MustCompile("^[a-z][a-z0-9_.-]{0,63}$")
	validRoot = regexp.MustCompile("^[0-9a-f]{64}$")
)

type Event struct {
	Seq  uint64          `json:"seq"`
	At   time.Time       `json:"at"`
	Kind string          `json:"kind"`
	Data json.RawMessage `json:"data"`
}

type replay struct {
	Events []json.RawMessage `json:"events"`
	Latest uint64            `json:"latest"`
	Oldest uint64            `json:"oldest"`
}

type Server struct {
	kernel      kernelbridge.Handle
	secret      [32]byte
	control     sync.Mutex
	requests    chan struct{}
	mu          sync.Mutex
	ring        [maxEvents]json.RawMessage
	latest      uint64
	count, used int
	changed     chan struct{}
	closed      bool
	clients     map[net.Conn]struct{}
	slots       chan struct{}
}

func New(h kernelbridge.Handle, token string) (*Server, error) {
	if h == nil || len(token) < 32 || len(token) > 512 || strings.IndexFunc(token, func(r rune) bool { return r < 33 || r > 126 }) >= 0 {
		return nil, errors.New("api: need a kernel and a 32 to 512 byte printable bearer token")
	}
	return &Server{kernel: h, secret: sha256.Sum256([]byte("Bearer " + token)), changed: make(chan struct{}), clients: make(map[net.Conn]struct{}), slots: make(chan struct{}, maxClients), requests: make(chan struct{}, 16)}, nil
}

// Close terminates hijacked streams and drains kernel calls. The caller owns
// the handle and may close it once Close returns.
func (s *Server) Close() {
	s.control.Lock()
	defer s.control.Unlock()
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	}
	s.closed = true
	close(s.changed)
	clients := make([]net.Conn, 0, len(s.clients))
	for c := range s.clients {
		clients = append(clients, c)
	}
	s.mu.Unlock()
	for _, c := range clients {
		c.Close()
	}
}

// Publish snapshots a public event before returning. Callers must select
// disclosure-safe fields and never submit credentials or raw tool inputs.
func (s *Server) Publish(kind string, data any) error {
	if !validKind.MatchString(kind) {
		return ErrEvent
	}
	encoded, err := json.Marshal(data)
	if err != nil || len(encoded) > maxEventBytes || bytes.Equal(encoded, []byte("null")) {
		return ErrEvent
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if s.closed {
		return ErrClosed
	}
	event, err := json.Marshal(Event{Seq: s.latest + 1, At: time.Now().UTC(), Kind: kind, Data: encoded})
	if err != nil || len(event) > maxEventBytes {
		return ErrEvent
	}
	for s.count == maxEvents || s.used+len(event) > maxReplayBytes {
		idx := (s.latest - uint64(s.count)) % maxEvents
		s.used -= len(s.ring[idx])
		s.ring[idx] = nil
		s.count--
	}
	s.ring[s.latest%maxEvents] = event
	s.latest++
	s.count++
	s.used += len(event)
	// Wake every reader without retaining a per-client queue. A slow client
	// can recover from the retained sequence range after disconnecting.
	close(s.changed)
	s.changed = make(chan struct{})
	return nil
}

func (s *Server) since(after uint64, limit int) (replay, <-chan struct{}, bool) {
	s.mu.Lock()
	defer s.mu.Unlock()
	oldest := s.latest - uint64(s.count) + 1
	batch := replay{Events: make([]json.RawMessage, 0, min(limit, s.count)), Latest: s.latest, Oldest: oldest}
	if s.count == 0 {
		batch.Oldest = 0
	}
	for i := max(after, oldest-1); i < s.latest && len(batch.Events) < limit; i++ {
		batch.Events = append(batch.Events, s.ring[i%maxEvents])
	}
	return batch, s.changed, s.closed
}

func local(r *http.Request) bool {
	peer, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil || !net.ParseIP(peer).IsLoopback() {
		return false
	}
	host := r.Host
	if name, port, err := net.SplitHostPort(host); err == nil {
		if _, err := strconv.ParseUint(port, 10, 16); err != nil {
			return false
		}
		host = name
	} else if host == "[::1]" {
		host = "::1"
	}
	if !strings.EqualFold(host, "localhost") && !net.ParseIP(host).IsLoopback() {
		return false
	}
	if site := r.Header.Get("Sec-Fetch-Site"); site != "" && site != "same-origin" && site != "none" {
		return false
	}
	if origins := r.Header.Values("Origin"); len(origins) != 0 {
		scheme := "http://"
		if r.TLS != nil {
			scheme = "https://"
		}
		if len(origins) != 1 || !strings.EqualFold(origins[0], scheme+r.Host) {
			return false
		}
	}
	return true
}

func respond(w http.ResponseWriter, code int, data any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(code)
	_ = json.NewEncoder(w).Encode(data)
}

func deny(w http.ResponseWriter, code int) {
	respond(w, code, map[string]string{"error": http.StatusText(code)})
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	w.Header().Set("Cross-Origin-Resource-Policy", "same-origin")
	if !local(r) {
		deny(w, 403)
		return
	}
	_, _, closed := s.since(0, 0)
	if closed {
		deny(w, 503)
		return
	}
	if r.URL.Path == "/api/events" || r.URL.Path == "/api/ws" {
		if r.Method != "GET" {
			w.Header().Set("Allow", "GET")
			deny(w, 405)
			return
		}
		var after uint64
		if r.URL.RawQuery != "" {
			q, err := url.ParseQuery(r.URL.RawQuery)
			if err != nil || len(q) != 1 || len(q["after"]) != 1 {
				deny(w, 400)
				return
			}
			after, err = strconv.ParseUint(q.Get("after"), 10, 64)
			if err != nil {
				deny(w, 400)
				return
			}
		}
		if r.URL.Path == "/api/ws" {
			s.socket(w, r, after)
			return
		}
		select {
		case s.requests <- struct{}{}:
			defer func() { <-s.requests }()
		default:
			deny(w, 429)
			return
		}
		batch, _, _ := s.since(after, maxEvents)
		respond(w, 200, batch)
		return
	}
	switch r.URL.Path {
	case "/api/research", "/api/verify", "/api/checkpoint", "/api/restore":
	default:
		deny(w, 404)
		return
	}
	if r.Method != "POST" {
		w.Header().Set("Allow", "POST")
		deny(w, 405)
		return
	}
	digest := sha256.Sum256([]byte(r.Header.Get("Authorization")))
	if len(r.Header.Values("Authorization")) != 1 || subtle.ConstantTimeCompare(s.secret[:], digest[:]) != 1 {
		w.Header().Set("WWW-Authenticate", "Bearer")
		deny(w, 401)
		return
	}
	media, _, err := mime.ParseMediaType(r.Header.Get("Content-Type"))
	if err != nil || media != "application/json" || r.Header.Get("Content-Encoding") != "" {
		deny(w, 415)
		return
	}
	if r.URL.RawQuery != "" {
		deny(w, 400)
		return
	}
	select {
	case s.requests <- struct{}{}:
		defer func() { <-s.requests }()
	default:
		deny(w, 429)
		return
	}
	body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxRequestBytes))
	if err != nil {
		var tooLarge *http.MaxBytesError
		if errors.As(err, &tooLarge) {
			deny(w, 413)
		} else {
			deny(w, 400)
		}
		return
	}
	if kernelbridge.ValidateObject(body) != nil {
		deny(w, 400)
		return
	}
	code, out := s.action(r, body)
	if code != 200 {
		deny(w, code)
		return
	}
	respond(w, code, out)
}

type checkpoint struct {
	Root string `json:"root"`
}
type verifyRequest struct {
	Graph  verifier.Graph       `json:"graph"`
	Target string               `json:"target"`
	Gate   verifier.Calibration `json:"gate"`
}

// Reject case aliases, nulls and missing fields before Go's permissive
// decoder can silently interpret them as valid zero-valued inputs.
func exact(raw []byte, out any) bool {
	dec := json.NewDecoder(bytes.NewReader(raw))
	dec.DisallowUnknownFields()
	if dec.Decode(out) != nil {
		return false
	}
	canonical, err := json.Marshal(out)
	if err != nil {
		return false
	}
	var a, b any
	if json.Unmarshal(raw, &a) != nil || json.Unmarshal(canonical, &b) != nil {
		return false
	}
	return sameShape(a, b)
}
func sameShape(a, b any) bool {
	switch v := a.(type) {
	case nil:
		return false
	case map[string]any:
		m, ok := b.(map[string]any)
		if !ok || len(v) != len(m) {
			return false
		}
		for k, item := range v {
			if _, ok := m[k]; !ok || !sameShape(item, m[k]) {
				return false
			}
		}
	case []any:
		xs, ok := b.([]any)
		if !ok || len(xs) != len(v) {
			return false
		}
		for i, item := range v {
			if !sameShape(item, xs[i]) {
				return false
			}
		}
	}
	return true
}

func (s *Server) action(r *http.Request, body []byte) (int, any) {
	s.control.Lock()
	defer s.control.Unlock()
	if _, _, closed := s.since(0, 0); closed || r.Context().Err() != nil {
		return 503, nil
	}
	var point checkpoint
	switch r.URL.Path {
	case "/api/research":
		var job workflow.Review
		if !exact(body, &job) {
			return 400, nil
		}
		outcome, err := workflow.Submit(r.Context(), s.kernel, s.Publish, job)
		if err != nil {
			if errors.Is(err, kernelbridge.ErrInvalid) || errors.Is(err, verifier.ErrProvenance) || errors.Is(err, verifier.ErrInvalidDeposit) {
				return 422, nil
			}
			return 502, nil
		}
		return 200, outcome
	case "/api/checkpoint":
		if !exact(body, &struct{}{}) {
			return 400, nil
		}
		if err := kernelbridge.Invoke(s.kernel, kernelbridge.Snapshot, struct{}{}, &point); err != nil || !validRoot.MatchString(point.Root) {
			return 502, nil
		}
		if s.Publish("checkpoint", point) != nil {
			return 503, nil
		}
	case "/api/restore":
		if !exact(body, &point) || !validRoot.MatchString(point.Root) {
			return 400, nil
		}
		if err := kernelbridge.Invoke(s.kernel, kernelbridge.Restore, point, &struct{}{}); err != nil {
			if errors.Is(err, kernelbridge.ErrMissing) {
				return 404, nil
			}
			return 502, nil
		}
		if s.Publish("restore", point) != nil {
			return 503, nil
		}
	case "/api/verify":
		var request verifyRequest
		if !exact(body, &request) {
			return 400, nil
		}
		decision, err := verifier.Verify(s.kernel, request.Graph, request.Target, request.Gate)
		if err != nil {
			if errors.Is(err, verifier.ErrGraph) || errors.Is(err, verifier.ErrCalibration) || errors.Is(err, verifier.ErrProvenance) {
				return 422, nil
			}
			return 502, nil
		}
		// Keep the quote and its original byte interval for the inspector. Never
		// broadcast unrelated source bytes, URL user information or signed queries.
		for i := range request.Graph.Evidence {
			e := &request.Graph.Evidence[i]
			e.Source = ""
			u, err := url.Parse(e.SourceURL)
			if err != nil {
				return 422, nil
			}
			u.User = nil
			u.RawQuery = ""
			u.ForceQuery = false
			u.Fragment = ""
			u.RawFragment = ""
			e.SourceURL = u.String()
		}
		if err := s.Publish("claims", map[string]any{"graph": request.Graph, "target": request.Target, "decision": decision}); err != nil {
			return 413, nil
		}
		return 200, decision
	}
	return 200, point
}
