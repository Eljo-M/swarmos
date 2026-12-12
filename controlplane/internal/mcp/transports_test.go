package mcp

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

const (
	wireInit  = `{"jsonrpc":"2.0","method":"initialize","id":1,"params":{"protocolVersion":"2025-11-25","clientInfo":{"name":"client","version":"1"},"capabilities":{}}}`
	wireReady = `{"jsonrpc":"2.0","method":"notifications/initialized"}`
	wireList  = `{"jsonrpc":"2.0","id":2,"method":"tools/list"}`
	wireCall  = `{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"inspect","arguments":{}}}`
)

type inspectPolicy struct{}

func (inspectPolicy) Check(op, resource string, label kernelbridge.Label) error {
	if (op == "invoke" || op == "return") && resource == "inspect" && label.Principal == "reader" && label.Integrity == kernelbridge.Untrusted && label.Confidentiality == kernelbridge.Public {
		return nil
	}
	return kernelbridge.ErrDenied
}

func transportFactory(t *testing.T, fn func(context.Context, kernelbridge.Label) (string, kernelbridge.Label, error)) func() *Session {
	t.Helper()
	input := kernelbridge.Label{Principal: "reader", Integrity: kernelbridge.Untrusted, Confidentiality: kernelbridge.Public}
	if fn == nil {
		f, err := NewFactory(nil, input)
		if err != nil {
			t.Fatal(err)
		}
		return f
	}
	policy := inspectPolicy{}
	f, err := NewFactory(policy, input, Tool{Name: "inspect", InputSchema: json.RawMessage(`{"type":"object"}`), Validate: func(args json.RawMessage) error {
		if string(args) != "{}" {
			return errors.New("invalid arguments")
		}
		return nil
	}, Run: func(ctx context.Context, _ json.RawMessage, l kernelbridge.Label) (string, kernelbridge.Label, error) {
		return fn(ctx, l)
	}})
	if err != nil {
		t.Fatal(err)
	}
	return f
}

func TestTransportStdioBoundary(t *testing.T) {
	factory := transportFactory(t, func(_ context.Context, l kernelbridge.Label) (string, kernelbridge.Label, error) {
		if l.Integrity != kernelbridge.Untrusted {
			t.Error("input label changed")
		}
		l.Confidentiality = kernelbridge.Secret
		return "private\nvalue", l, nil
	})
	var output bytes.Buffer
	input := strings.Join([]string{wireInit, wireReady, wireCall, wireList}, "\r\n") + "\n"
	if err := ServeStdio(context.Background(), strings.NewReader(input), &output, factory); err != nil {
		t.Fatal(err)
	}
	messages := strings.Split(strings.TrimSuffix(output.String(), "\n"), "\n")
	if len(messages) != 3 || strings.Contains(output.String(), "private") {
		t.Fatalf("unexpected transcript %q", messages)
	}
	for _, m := range messages {
		if !json.Valid([]byte(m)) {
			t.Fatal(m)
		}
	}
	if !strings.Contains(messages[1], "-32003") || !strings.Contains(messages[2], "inspect") {
		t.Fatal(messages)
	}
	if err := ServeStdio(context.Background(), strings.NewReader(strings.Repeat("a", maxFrameBytes+1)), io.Discard, factory); err == nil {
		t.Fatal("accepted oversize request")
	}
	ctx, cancel := context.WithCancel(context.Background())
	r, w := io.Pipe()
	defer w.Close()
	done := make(chan error, 1)
	go func() { done <- ServeStdio(ctx, r, io.Discard, factory) }()
	cancel()
	select {
	case err := <-done:
		if !errors.Is(err, context.Canceled) {
			t.Fatal(err)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("cancellation did not close reader")
	}
}

func TestTransportUnixLifecycle(t *testing.T) {
	dir, err := os.MkdirTemp("", "mcp-")
	if err != nil {
		t.Fatal(err)
	}
	defer os.Remove(dir)
	path := filepath.Join(dir, "rpc")
	factory := transportFactory(t, nil)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	done := make(chan error, 1)
	go func() { done <- ServeUnix(ctx, path, factory) }()
	var conn net.Conn
	for {
		conn, err = net.DialTimeout("unix", path, 100*time.Millisecond)
		if err == nil {
			break
		}
		select {
		case e := <-done:
			t.Fatalf("listener failed: %v (dial: %v)", e, err)
		case <-ctx.Done():
			t.Fatal(err)
		case <-time.After(10 * time.Millisecond):
		}
	}
	defer conn.Close()
	if err := conn.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
		t.Fatal(err)
	}
	if _, err := io.WriteString(conn, wireInit+"\n"+wireReady+"\n"+wireList+"\n"); err != nil {
		t.Fatal(err)
	}
	scanner := bufio.NewScanner(conn)
	for _, keyword := range []string{"protocolVersion", `"tools":[]`} {
		if !scanner.Scan() || !strings.Contains(scanner.Text(), keyword) {
			t.Fatalf("missing %s: %s, %v", keyword, scanner.Text(), scanner.Err())
		}
	}
	cancel()
	select {
	case e := <-done:
		if !errors.Is(e, context.Canceled) {
			t.Fatal(e)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("listener did not drain client")
	}
	if _, err := os.Lstat(path); !os.IsNotExist(err) {
		t.Fatalf("socket cleanup %v", err)
	}
}

func wireRequest(method, id, body string) *http.Request {
	req := httptest.NewRequest(method, "http://127.0.0.1:8123/mcp", strings.NewReader(body))
	req.RemoteAddr = "127.0.0.1:43210"
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/json, text/event-stream")
	req.Header.Set("Origin", "http://127.0.0.1:8123")
	if id != "" {
		req.Header.Set(sessionHeader, id)
		req.Header.Set(versionHeader, ProtocolVersion)
	}
	return req
}
func exchange(h http.Handler, r *http.Request) *httptest.ResponseRecorder {
	w := httptest.NewRecorder()
	h.ServeHTTP(w, r)
	return w
}

func TestTransportHTTPStream(t *testing.T) {
	h := NewHTTPHandler(transportFactory(t, func(_ context.Context, l kernelbridge.Label) (string, kernelbridge.Label, error) {
		return "ok\n\nevent: ignored", l, nil
	}))
	// Make real loopback requests through net/http, including chunked SSE.
	server := httptest.NewServer(h)
	defer server.Close()
	client := server.Client()
	client.Timeout = 3 * time.Second
	request := func(method, id, body string, status int) (http.Header, string) {
		t.Helper()
		req, err := http.NewRequest(method, server.URL+"/mcp", strings.NewReader(body))
		if err != nil {
			t.Fatal(err)
		}
		req.Header.Set("Accept", "text/event-stream, application/json;q=0.7")
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Origin", server.URL)
		if id != "" {
			req.Header.Set(sessionHeader, id)
			req.Header.Set(versionHeader, ProtocolVersion)
		}
		res, err := client.Do(req)
		if err != nil {
			t.Fatal(err)
		}
		defer res.Body.Close()
		b, err := io.ReadAll(res.Body)
		if err != nil || res.StatusCode != status {
			t.Fatalf("status %d, %s: %v", res.StatusCode, b, err)
		}
		if status == 200 {
			const prefix = "event: message\ndata: "
			if res.Header.Get("Content-Type") != "text/event-stream" || !strings.HasPrefix(string(b), prefix) || !strings.HasSuffix(string(b), "\n\n") || strings.Count(string(b), "\n") != 3 || !json.Valid(b[len(prefix):]) {
				t.Fatalf("invalid stream %q", b)
			}
		} else if len(b) > 0 {
			t.Fatalf("unexpected body %q", b)
		}
		return res.Header, string(b)
	}
	header, _ := request("POST", "", wireInit, 200)
	id := header.Get(sessionHeader)
	if len(id) != 64 {
		t.Fatalf("invalid session ID: %q", id)
	}
	request("POST", id, wireReady, 202)
	_, response := request("POST", id, wireCall, 200)
	if !strings.Contains(response, `"integrity":"untrusted"`) {
		t.Fatal(response)
	}
	_, replayed := request("POST", id, wireCall, 200)
	if !strings.Contains(replayed, "-32600") {
		t.Fatal(replayed)
	}
	request("DELETE", id, "", 204)
	request("POST", id, wireList, 404)
}
func TestTransportHTTPValidation(t *testing.T) {
	h := NewHTTPHandler(transportFactory(t, nil))
	for _, tc := range []struct {
		name   string
		code   int
		change func(*http.Request)
	}{
		{"remote", 403, func(r *http.Request) { r.RemoteAddr = "203.0.113.10:123" }},
		{"foreign host", 403, func(r *http.Request) { r.Host = "example.invalid"; r.Header.Del("Origin") }},
		{"foreign origin", 403, func(r *http.Request) { r.Header.Set("Origin", "https://example.invalid") }},
		{"ambiguous origin", 403, func(r *http.Request) { r.Header.Add("Origin", "null") }},
		{"unsupported version", 400, func(r *http.Request) { r.Header.Set(versionHeader, "unknown") }},
		{"unsupported media", 415, func(r *http.Request) { r.Header.Set("Content-Type", "text/plain") }},
		{"unsupported accept", 406, func(r *http.Request) { r.Header.Set("Accept", "application/xml") }},
		{"get", 405, func(r *http.Request) { r.Method = "GET" }},
		{"missing session", 400, func(r *http.Request) { r.Body = io.NopCloser(strings.NewReader(wireList)) }},
		{"request limit", 413, func(r *http.Request) { r.Body = io.NopCloser(strings.NewReader(strings.Repeat("x", maxFrameBytes+1))) }},
	} {
		t.Run(tc.name, func(t *testing.T) {
			req := wireRequest("POST", "", wireInit)
			tc.change(req)
			if w := exchange(h, req); w.Code != tc.code || w.Header().Get(sessionHeader) != "" {
				t.Fatalf("status %d", w.Code)
			}
		})
	}
	w := exchange(h, wireRequest("POST", "", wireInit))
	if w.Code != 200 || w.Header().Get("Content-Type") != "application/json" || !json.Valid(w.Body.Bytes()) {
		t.Fatalf("init %v %s", w.Code, w.Body.String())
	}
	g := h.(*httpGateway)
	id := w.Header().Get(sessionHeader)
	g.sessions[id].last = time.Now().Add(-2 * sessionTTL)
	if w := exchange(h, wireRequest("POST", id, wireList)); w.Code != 404 {
		t.Fatal("expired session accepted")
	}
}

func TestTransportHTTPCancellation(t *testing.T) {
	started := make(chan struct{})
	h := NewHTTPHandler(transportFactory(t, func(ctx context.Context, l kernelbridge.Label) (string, kernelbridge.Label, error) {
		close(started)
		<-ctx.Done()
		return "", l, ctx.Err()
	}))
	id := exchange(h, wireRequest("POST", "", wireInit)).Header().Get(sessionHeader)
	if w := exchange(h, wireRequest("POST", id, wireReady)); w.Code != 202 {
		t.Fatal(w.Code)
	}
	done := make(chan *httptest.ResponseRecorder, 1)
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	go func() { done <- exchange(h, wireRequest("POST", id, wireCall).WithContext(ctx)) }()
	select {
	case <-started:
	case <-ctx.Done():
		t.Fatal("no call")
	}
	if w := exchange(h, wireRequest("DELETE", id, "")); w.Code != 409 {
		t.Fatal(w.Code)
	}
	if w := exchange(h, wireRequest("POST", id, `{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}`)); w.Code != 202 {
		t.Fatal(w.Code)
	}
	select {
	case w := <-done:
		if !strings.Contains(w.Body.String(), "-32800") {
			t.Fatal(w.Body.String())
		}
	case <-ctx.Done():
		t.Fatal("tool failed to cancel")
	}
}
