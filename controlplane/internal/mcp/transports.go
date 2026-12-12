package mcp

import (
	"bufio"
	"bytes"
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"mime"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	maxFrameBytes  = 1 << 20
	maxConnections = 32
	maxSessions    = 128
	sessionTTL     = 5 * time.Minute
	callTimeout    = time.Minute
	sessionHeader  = "Mcp-Session-Id"
	versionHeader  = "Mcp-Protocol-Version"
)

var errTransport = errors.New("mcp: invalid transport configuration")

func dispatch(ctx context.Context, session *Session, data []byte) ([]byte, error) {
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	child, cancel := context.WithTimeout(ctx, callTimeout)
	defer cancel()
	response := session.Handle(child, data)
	if len(response) == 0 {
		return nil, nil
	}
	if len(response) > maxFrameBytes {
		return nil, errors.New("mcp: response exceeds frame limit")
	}
	// Compact all responses, including any raw JSON supplied by tool handlers.
	// Otherwise a multiline JSON value could be interpreted as a new frame.
	var compact bytes.Buffer
	if err := json.Compact(&compact, response); err != nil {
		return nil, err
	}
	return compact.Bytes(), nil
}

// ServeStdio uses newline-delimited JSON. One stream carries exactly one
// session. Cancellation closes a closable input so a pending read can return.
// A caller providing a non-closable stream must unblock it on shutdown.
func ServeStdio(ctx context.Context, in io.Reader, out io.Writer, factory func() *Session) error {
	if factory == nil || in == nil || out == nil {
		return errTransport
	}
	session := factory()
	if session == nil {
		return errTransport
	}
	if c, ok := in.(io.Closer); ok {
		stop := context.AfterFunc(ctx, func() { _ = c.Close() })
		defer stop()
	}
	scan := bufio.NewScanner(in)
	scan.Buffer(make([]byte, 4096), maxFrameBytes+2)
	for scan.Scan() {
		data := scan.Bytes()
		if len(data) > maxFrameBytes {
			return errors.New("mcp: request exceeds frame limit")
		}
		reply, err := dispatch(ctx, session, data)
		if err != nil {
			return err
		}
		if reply == nil {
			continue
		}
		n, err := out.Write(append(reply, '\n'))
		if err != nil {
			return err
		}
		if n != len(reply)+1 {
			return io.ErrShortWrite
		}
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	return scan.Err()
}

// ServeUnix owns a filesystem socket in an existing private directory. It
// never removes a pre-existing socket. Windows relies on the directory ACL.
func ServeUnix(ctx context.Context, path string, factory func() *Session) error {
	if factory == nil || path == "" || strings.HasPrefix(path, "@") || strings.ContainsRune(path, 0) {
		return errTransport
	}
	if err := ctx.Err(); err != nil {
		return err
	}
	dir, err := os.Stat(filepath.Dir(path))
	if err != nil {
		return err
	}
	if !dir.IsDir() || (runtime.GOOS != "windows" && dir.Mode().Perm()&0077 != 0) {
		return errors.New("mcp: socket directory must be private")
	}
	listener, err := net.ListenUnix("unix", &net.UnixAddr{Name: path, Net: "unix"})
	if err != nil {
		return err
	}
	listener.SetUnlinkOnClose(true)
	defer listener.Close()
	if runtime.GOOS != "windows" {
		if err := os.Chmod(path, 0600); err != nil {
			return err
		}
	}
	ctx, cancel := context.WithCancel(ctx)
	stop := context.AfterFunc(ctx, func() { _ = listener.Close() })
	defer stop()
	var wg sync.WaitGroup
	defer wg.Wait()
	defer cancel()
	slots := make(chan struct{}, maxConnections)
	for {
		conn, err := listener.AcceptUnix()
		if err != nil {
			if ctx.Err() != nil {
				return ctx.Err()
			}
			return err
		}
		select {
		case slots <- struct{}{}:
			wg.Add(1)
			go func() {
				defer wg.Done()
				defer func() { <-slots }()
				defer conn.Close()
				// A framing or write error terminates only this client.
				_ = ServeStdio(ctx, deadlineReader{conn}, deadlineWriter{conn}, factory)
			}()
		default:
			_ = conn.Close()
		}
	}
}

type deadlineReader struct{ net.Conn }

func (r deadlineReader) Read(p []byte) (int, error) {
	if err := r.SetReadDeadline(time.Now().Add(sessionTTL)); err != nil {
		return 0, err
	}
	return r.Conn.Read(p)
}

type deadlineWriter struct{ net.Conn }

func (w deadlineWriter) Write(p []byte) (int, error) {
	if err := w.SetWriteDeadline(time.Now().Add(callTimeout)); err != nil {
		return 0, err
	}
	return w.Conn.Write(p)
}

type httpSession struct {
	session *Session
	last    time.Time
	active  int
}
type httpGateway struct {
	factory  func() *Session
	slots    chan struct{}
	mu       sync.Mutex
	sessions map[string]*httpSession
}

// NewHTTPHandler serves Streamable HTTP on one loopback endpoint. The host
// must supply a loopback listener, request timeouts and any client authentication.
// The factory fixes the policy and principal for the lifetime of the endpoint.
// Never derive privileges from request headers or JSON arguments.
func NewHTTPHandler(factory func() *Session) http.Handler {
	return &httpGateway{factory: factory, slots: make(chan struct{}, maxConnections), sessions: make(map[string]*httpSession)}
}

func localRequest(r *http.Request) bool {
	client, _, err := net.SplitHostPort(r.RemoteAddr)
	if err != nil || !net.ParseIP(client).IsLoopback() {
		return false
	}
	host, port, err := net.SplitHostPort(r.Host)
	if err != nil {
		host = r.Host
		if host == "[::1]" {
			host = "::1"
		}
	} else if n, err := strconv.ParseUint(port, 10, 16); err != nil || n == 0 {
		return false
	}
	if !strings.EqualFold(host, "localhost") && !net.ParseIP(host).IsLoopback() {
		return false
	}
	origins := r.Header.Values("Origin")
	if len(origins) == 0 {
		return true
	}
	scheme := "http://"
	if r.TLS != nil {
		scheme = "https://"
	}
	return len(origins) == 1 && strings.EqualFold(origins[0], scheme+r.Host)
}

// Use header order as the tiebreaker between equally preferred encodings.
func responseType(accept []string) string {
	best := 0.0
	choice := ""
	for _, line := range accept {
		for _, part := range strings.Split(line, ",") {
			kind, params, err := mime.ParseMediaType(strings.TrimSpace(part))
			if err != nil {
				continue
			}
			if kind == "*/*" {
				kind = "application/json"
			}
			if kind != "application/json" && kind != "text/event-stream" {
				continue
			}
			weight := 1.0
			if q, ok := params["q"]; ok {
				weight, err = strconv.ParseFloat(q, 64)
				if err != nil || weight > 1 {
					continue
				}
			}
			if weight > best {
				choice, best = kind, weight
			}
		}
	}
	return choice
}

// The global lock covers registry changes only. In particular, a cancellation
// notification must be able to reach a session while a tool is running.
func (g *httpGateway) acquire(id string, closeOnly bool) (*httpSession, int) {
	g.mu.Lock()
	defer g.mu.Unlock()
	s := g.sessions[id]
	if s == nil {
		return nil, http.StatusNotFound
	}
	if closeOnly && s.active != 0 {
		return nil, http.StatusConflict
	}
	if s.active == 0 && time.Since(s.last) >= sessionTTL {
		delete(g.sessions, id)
		return nil, http.StatusNotFound
	}
	if closeOnly {
		delete(g.sessions, id)
		return nil, http.StatusNoContent
	}
	s.active++
	return s, 0
}
func (g *httpGateway) release(s *httpSession) {
	g.mu.Lock()
	defer g.mu.Unlock()
	s.active--
	s.last = time.Now()
}
func (g *httpGateway) register(session *Session) (string, error) {
	var b [32]byte
	if _, err := rand.Read(b[:]); err != nil {
		return "", err
	}
	id := hex.EncodeToString(b[:])
	g.mu.Lock()
	defer g.mu.Unlock()
	now := time.Now()
	for k, v := range g.sessions {
		if v.active == 0 && now.Sub(v.last) >= sessionTTL {
			delete(g.sessions, k)
		}
	}
	if len(g.sessions) >= maxSessions || g.sessions[id] != nil {
		return "", errors.New("mcp: session capacity reached")
	}
	g.sessions[id] = &httpSession{session: session, last: now}
	return id, nil
}

func (g *httpGateway) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	if !localRequest(r) {
		w.WriteHeader(http.StatusForbidden)
		return
	}
	if g.factory == nil {
		w.WriteHeader(http.StatusServiceUnavailable)
		return
	}
	if r.Method != http.MethodPost && r.Method != http.MethodDelete {
		// No unsolicited events or resumption. GET is optional for POST streams.
		w.Header().Set("Allow", "POST, DELETE")
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	select {
	case g.slots <- struct{}{}:
		defer func() { <-g.slots }()
	default:
		w.WriteHeader(http.StatusTooManyRequests)
		return
	}
	id := r.Header.Get(sessionHeader)
	version := r.Header.Get(versionHeader)
	if len(r.Header.Values(sessionHeader)) > 1 || len(r.Header.Values(versionHeader)) > 1 ||
		(version != "" && version != ProtocolVersion) || (id != "" && version == "") {
		w.WriteHeader(http.StatusBadRequest)
		return
	}
	if r.Method == http.MethodDelete {
		if id == "" {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		_, code := g.acquire(id, true)
		w.WriteHeader(code)
		return
	}
	kind, params, err := mime.ParseMediaType(r.Header.Get("Content-Type"))
	if err != nil || kind != "application/json" || len(r.Header.Values("Content-Type")) != 1 ||
		(params["charset"] != "" && !strings.EqualFold(params["charset"], "utf-8")) ||
		r.Header.Get("Content-Encoding") != "" {
		w.WriteHeader(http.StatusUnsupportedMediaType)
		return
	}
	encoding := responseType(r.Header.Values("Accept"))
	if encoding == "" {
		w.WriteHeader(http.StatusNotAcceptable)
		return
	}
	data, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxFrameBytes))
	if err != nil {
		var limit *http.MaxBytesError
		if errors.As(err, &limit) {
			w.WriteHeader(http.StatusRequestEntityTooLarge)
		} else {
			w.WriteHeader(http.StatusBadRequest)
		}
		return
	}
	var session *Session
	if id == "" {
		var req map[string]json.RawMessage
		var method string
		if json.Unmarshal(data, &req) != nil || json.Unmarshal(req["method"], &method) != nil || method != "initialize" || req["id"] == nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		session = g.factory()
		if session == nil {
			w.WriteHeader(http.StatusServiceUnavailable)
			return
		}
	} else {
		s, code := g.acquire(id, false)
		if code != 0 {
			w.WriteHeader(code)
			return
		}
		defer g.release(s)
		session = s.session
	}
	reply, err := dispatch(r.Context(), session, data)
	if err != nil {
		w.WriteHeader(http.StatusInternalServerError)
		return
	}
	if reply == nil {
		w.WriteHeader(http.StatusAccepted)
		return
	}
	if id == "" {
		var response map[string]json.RawMessage
		if json.Unmarshal(reply, &response) == nil && response["result"] != nil {
			token, err := g.register(session)
			if err != nil {
				w.WriteHeader(http.StatusServiceUnavailable)
				return
			}
			w.Header().Set(sessionHeader, token)
		}
	}
	w.Header().Set("Content-Type", encoding)
	if encoding == "text/event-stream" {
		// A complete, non-resumable response stream belongs to this POST.
		_, _ = fmt.Fprintf(w, "event: message\ndata: %s\n\n", reply)
		if f, ok := w.(http.Flusher); ok {
			f.Flush()
		}
		return
	}
	_, _ = w.Write(reply)
}
