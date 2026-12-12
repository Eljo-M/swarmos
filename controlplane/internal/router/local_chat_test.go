package router

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func mockLocal(t *testing.T, protocol string, handler http.HandlerFunc) *LocalChat {
	t.Helper()
	srv := httptest.NewServer(handler)
	t.Cleanup(srv.Close)
	client, err := NewLocalChat(protocol, srv.URL, 4096)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(client.CloseIdleConnections)
	return client
}

const nativeDone = `{"message":{"role":"assistant","content":"response"},"done":true,"done_reason":"stop","prompt_eval_count":3,"eval_count":2}`
const eventUsage = "data: " + `{"choices":[],"usage":{"prompt_tokens":3,"completion_tokens":2}}` + "\n\n"
const eventDone = "data: [DONE]\n\n"
const eventFinish = "data: " + `{"choices":[{"delta":{},"finish_reason":"stop"}]}` + "\n\n"

func lookup() Tool {
	return Tool{Name: "lookup", Description: "Read a record", Parameters: json.RawMessage(`{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"]}`)}
}

func TestLocalStreaming(t *testing.T) {
	for _, protocol := range []string{"ndjson", "sse"} {
		t.Run(protocol, func(t *testing.T) {
			first := make(chan struct{})
			b := mockLocal(t, protocol, func(w http.ResponseWriter, r *http.Request) {
				if r.Method != http.MethodPost || r.Header.Get("Authorization") != "" || r.Header.Get("Content-Type") != "application/json" {
					t.Error("unexpected method or headers")
				}
				var req struct {
					Model    string
					Messages []struct{ Role, Content string }
					Stream   bool
					Tools    []struct {
						Type     string
						Function Tool
					}
					Options       map[string]int64
					Max           int64           `json:"max_tokens"`
					StreamOptions map[string]bool `json:"stream_options"`
				}
				if json.NewDecoder(r.Body).Decode(&req) != nil || !req.Stream || req.Model != question.Model ||
					len(req.Messages) != 2 || req.Messages[0].Role != "system" || req.Messages[0].Content != question.System ||
					req.Messages[1].Role != "user" || req.Messages[1].Content != question.Prompt || len(req.Tools) != 1 ||
					req.Tools[0].Type != "function" || req.Tools[0].Function.Name != "lookup" || string(req.Tools[0].Function.Parameters) != string(lookup().Parameters) {
					t.Error("invalid request")
				}
				if protocol == "ndjson" {
					if r.URL.Path != "/api/chat" || req.Options["num_ctx"] != 4096 || req.Options["num_predict"] != 7 || req.Max != 0 {
						t.Error("wrong native options")
					}
					io.WriteString(w, `{"message":{"content":"private "},"done":false}`+"\n")
				} else {
					if r.URL.Path != "/v1/chat/completions" || req.Max != 7 || !req.StreamOptions["include_usage"] || req.Options != nil {
						t.Error("wrong event options")
					}
					io.WriteString(w, ": keepalive\r\n\r\ndata: {\"choices\":\r\ndata: [{\"delta\":{\"content\":\"private \"}}]}\r\n\r\n")
				}
				w.(http.Flusher).Flush()
				select {
				case <-first:
				case <-r.Context().Done():
					return
				}
				if protocol == "ndjson" {
					io.WriteString(w, `{"message":{"tool_calls":[{"function":{"index":0,"name":"lookup","arguments":{"id":1}}},{"function":{"index":1,"name":"lookup","arguments":{"id":2}}}]},"done":false}`+"\n"+nativeDone+"\n")
				} else {
					io.WriteString(w, `data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"first","type":"function","function":{"name":"lookup","arguments":"{\"id\":"}},{"index":1,"id":"second","function":{"name":"lookup","arguments":"{\"id\":2"}}]}}]}

data: {"choices":[{"delta":{"tool_calls":[{"index":1,"function":{"arguments":"}"}},{"index":0,"function":{"arguments":"1}"}}]}}]}

data: {"choices":[{"delta":{"content":"response"},"finish_reason":"tool_calls"}]}

`+eventUsage+eventDone)
				}
			})
			ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
			defer cancel()
			var chunks []string
			got, err := b.Stream(ctx, question, []Tool{lookup()}, func(delta string) error {
				chunks = append(chunks, delta)
				if len(chunks) == 1 {
					close(first)
				}
				return nil
			})
			if err != nil || got.Response != answer || len(chunks) != 2 || chunks[0] != "private " || chunks[1] != "response" {
				t.Fatal(got, err, chunks)
			}
			if len(got.Calls) != 2 || got.Calls[0].Name != "lookup" || string(got.Calls[0].Arguments) != `{"id":1}` || string(got.Calls[1].Arguments) != `{"id":2}` {
				t.Fatal(got.Calls)
			}
			if protocol == "sse" && (got.Calls[0].ID != "first" || got.Calls[1].ID != "second") {
				t.Error("lost identifiers")
			}
		})
	}
}

func TestLocalPreflight(t *testing.T) {
	for _, url := range []string{
		"https://example.org", "http://localhost:8080", "http://x@127.0.0.1", "http://127.0.0.1/path",
		"http://127.0.0.1?query", "http://127.0.0.1#fragment", "http://127.0.0.1.example.org",
		"http://127.0.0.1:65536", "http://127.0.0.1:0", "http://[::1]:",
	} {
		if _, err := NewLocalChat("ndjson", url, 2048); err != ErrInvalid {
			t.Errorf("accepted %s", url)
		}
	}
	if _, err := NewLocalChat("bad", "http://[::1]", 2048); err != ErrInvalid {
		t.Fatal(err)
	}
	b := mockLocal(t, "sse", func(w http.ResponseWriter, r *http.Request) { t.Error("sent rejected request") })
	for _, tc := range []struct {
		model string
		tools []Tool
		want  error
	}{
		{"small:cloud", nil, ErrInvalid},
		{"small:7b-CLOUD", nil, ErrInvalid},
		{"small", []Tool{lookup(), lookup()}, ErrInvalid},
		{"small", []Tool{{Name: "foo", Parameters: json.RawMessage(`{"type":"array"}`)}}, ErrInvalid},
		{"small", []Tool{{Name: "foo", Description: strings.Repeat("x", 4096), Parameters: lookup().Parameters}}, ErrBudget},
	} {
		q := question
		q.Model = tc.model
		if _, err := b.Stream(context.Background(), q, tc.tools, nil); err != tc.want {
			t.Error(err)
		}
	}
	q := question
	q.MaxOutputTokens = 1<<63 - 1
	if _, err := b.Generate(context.Background(), q); err != ErrBudget {
		t.Fatal(err)
	}
}

func TestLocalInvalidStreams(t *testing.T) {
	nativeCall := `{"message":{"tool_calls":[{"function":{"name":"lookup","arguments":{}}}]},"done":false}` + "\n"
	eventTool := `data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"lookup","arguments":"{"}}]},"finish_reason":"tool_calls"}]}` + "\n\n"
	for _, tc := range []struct {
		name, protocol, body string
		want                 error
	}{
		{"invalid_utf8", "ndjson", "\xff\n", ErrBackend},
		{"tool_unknown", "ndjson", strings.Replace(nativeCall, "lookup", "other", 1) + nativeDone, ErrBackend},
		{"tool_array", "ndjson", strings.Replace(nativeCall, "{}", "[]", 1) + nativeDone, ErrBackend},
		{"tool_truncated", "ndjson", nativeCall + strings.Replace(nativeDone, "stop", "length", 1), ErrBackend},
		{"missing_output", "ndjson", strings.Replace(nativeDone, `,"eval_count":2`, "", 1), ErrUsage},
		{"window", "ndjson", strings.Replace(nativeDone, `"prompt_eval_count":3`, `"prompt_eval_count":4090`, 1), ErrUsage},
		{"cap", "ndjson", strings.Replace(nativeDone, `"eval_count":2`, `"eval_count":8`, 1), ErrUsage},
		{"error", "ndjson", `{"error":"sensitive"}` + "\n" + nativeDone, ErrBackend},
		{"missing_done", "sse", eventFinish + eventUsage, ErrBackend},
		{"missing_finish", "sse", eventDone, ErrBackend},
		{"missing_usage", "sse", eventFinish + eventDone, ErrUsage},
		{"duplicate_usage", "sse", eventFinish + eventUsage + eventUsage + eventDone, ErrUsage},
		{"bad_json", "sse", eventTool + eventUsage + eventDone, ErrBackend},
		{"bad_index", "sse", strings.Replace(eventTool, `"index":0`, `"index":-1`, 1) + eventUsage + eventDone, ErrBackend},
		{"error_frame", "sse", "data: {\"error\":\"sensitive\"}\n\n" + eventFinish + eventUsage + eventDone, ErrBackend},
		{"body_limit", "sse", strings.Repeat(":keepalive\n", maxTextBytes/10) + eventFinish + eventUsage + eventDone, ErrBackend},
	} {
		t.Run(tc.name, func(t *testing.T) {
			b := mockLocal(t, tc.protocol, func(w http.ResponseWriter, r *http.Request) { io.WriteString(w, tc.body) })
			got, err := b.Stream(context.Background(), question, []Tool{lookup()}, nil)
			if err != tc.want || got.Response != (Response{}) || len(got.Calls) != 0 {
				t.Fatal(err, got)
			}
		})
	}
}

func TestLocalCancellation(t *testing.T) {
	b := mockLocal(t, "ndjson", func(w http.ResponseWriter, r *http.Request) {
		io.WriteString(w, `{"message":{"content":"first"},"done":false}`+"\n")
		w.(http.Flusher).Flush()
		<-r.Context().Done()
	})
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	stop := errors.New("stop")
	if _, err := b.Stream(ctx, question, nil, func(string) error { return stop }); err != stop {
		t.Fatal(err)
	}
	if _, err := b.Stream(ctx, question, nil, func(string) error { cancel(); return nil }); err != context.Canceled {
		t.Fatal(err)
	}
	if _, err := b.GenerateOrReplay(ctx, question, nil); err != context.Canceled {
		t.Fatal(err)
	}
	if err := b.Health(ctx); err != context.Canceled {
		t.Fatal(err)
	}
}

func TestLocalReplayPolicy(t *testing.T) {
	ctx := context.Background()
	replay, err := NewReplay(map[Request]Response{question: answer})
	if err != nil {
		t.Fatal(err)
	}
	srv := httptest.NewServer(http.NotFoundHandler())
	srv.Close()
	offline, err := NewLocalChat("ndjson", srv.URL, 4096)
	if err != nil {
		t.Fatal(err)
	}
	defer offline.CloseIdleConnections()
	if got, err := offline.GenerateOrReplay(ctx, question, replay); err != nil || got.Source != "replay" || got.Response != answer {
		t.Fatal(got, err)
	}
	for _, tc := range []struct {
		code int
		body string
		want error
	}{
		{401, "", ErrBackend}, {404, "", ErrBackend}, {500, "", ErrBackend}, {307, "", ErrBackend},
		{200, `{"message":{"content":"partial"},"done":false}` + "\n", ErrBackend},
		{200, `{"message":{},"done":true}`, ErrUsage},
	} {
		b := mockLocal(t, "ndjson", func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path != "/api/chat" {
				t.Error("followed redirect")
			}
			w.Header().Set("Location", "/redirect")
			w.WriteHeader(tc.code)
			io.WriteString(w, tc.body)
		})
		if got, err := b.GenerateOrReplay(ctx, question, replay); err != tc.want || got != (RoutedResponse{}) {
			t.Fatal(got, err)
		}
	}
}

func TestLocalConcurrentReplay(t *testing.T) {
	replay, err := NewReplay(map[Request]Response{question: answer})
	if err != nil {
		t.Fatal(err)
	}
	b := mockLocal(t, "ndjson", func(w http.ResponseWriter, r *http.Request) {
		var req struct{ Model string }
		if json.NewDecoder(r.Body).Decode(&req) != nil {
			t.Error("invalid request")
		}
		if req.Model == "running" {
			io.WriteString(w, nativeDone)
			return
		}
		w.WriteHeader(503)
	})
	var wg sync.WaitGroup
	for i := range 32 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			q, source, want := question, "replay", answer
			if i%2 == 0 {
				q.Model = "running"
				source = "local"
				want.Text = "response"
			}
			got, err := b.GenerateOrReplay(context.Background(), q, replay)
			if err != nil || got.Source != source || got.Response != want {
				t.Error(got, err)
			}
		}()
	}
	wg.Wait()
	q := question
	q.System += "!"
	if _, err := b.GenerateOrReplay(context.Background(), q, replay); err != ErrReplayMiss {
		t.Fatal(err)
	}
}

func TestLocalHealthAndHybrid(t *testing.T) {
	ctx := context.Background()
	for _, tc := range []struct {
		protocol, path, body string
		want                 error
	}{
		{"sse", "/health", "", nil}, {"sse", "/health", `{"status":"ok"}`, nil},
		{"sse", "/health", `{"status":"failed"}`, ErrBackend},
		{"ndjson", "/api/tags", `{"models":[]}`, nil}, {"ndjson", "/api/tags", `{}`, ErrBackend},
	} {
		b := mockLocal(t, tc.protocol, func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path != tc.path || r.Method != "GET" || r.ContentLength != 0 {
				t.Error("bad probe")
			}
			io.WriteString(w, tc.body)
		})
		if err := b.Health(ctx); err != tc.want {
			t.Fatal(tc, err)
		}
	}
	var status, cloudCalls atomic.Int32
	status.Store(503)
	b := mockLocal(t, "ndjson", func(w http.ResponseWriter, r *http.Request) {
		w.WriteHeader(int(status.Load()))
		if r.Method == "GET" {
			io.WriteString(w, `{"models":[]}`)
		} else {
			io.WriteString(w, nativeDone)
		}
	})
	remote := backendFunc(func(_ context.Context, q Request) (Response, error) {
		cloudCalls.Add(1)
		if q.Model != "large" || q.Prompt != question.Prompt {
			t.Error("wrong pinned model or prompt")
		}
		return answer, nil
	})
	r, err := New(Budget{Tokens: 10000, CostMicros: 10, Timeout: 5 * time.Second}, map[string]Route{
		"scout":  {Backend: b, Model: "small", MaxInputTokens: 4096},
		"remote": {Backend: remote, Model: "large", MaxInputTokens: 10, OutputNanoUSD: 1000},
	})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := r.CallHybrid(ctx, question, "missing", "remote"); err != ErrRoute {
		t.Fatal(err)
	}
	if _, err := r.CallHybrid(ctx, question, "scout", "missing"); err != ErrRoute {
		t.Fatal(err)
	}
	if _, err := r.CallHybrid(ctx, question, "remote", "scout"); err != ErrInvalid {
		t.Fatal(err)
	}
	oversize := question
	oversize.MaxOutputTokens = 4096
	if _, err := r.CallHybrid(ctx, oversize, "scout", "remote"); err != ErrBudget {
		t.Fatal(err)
	}
	if _, err := r.CallHybrid(ctx, question, "scout", ""); err != ErrUnavailable {
		t.Fatal(err)
	}
	status.Store(403)
	if _, err := r.CallHybrid(ctx, question, "scout", "remote"); err != ErrBackend {
		t.Fatal(err)
	}
	status.Store(200)
	if got, err := r.CallHybrid(ctx, question, "scout", "remote"); err != nil || got.Source != "local" || cloudCalls.Load() != 0 {
		t.Fatal(got, err)
	}
	status.Store(503)
	got, err := r.CallHybrid(ctx, question, "scout", "remote")
	if err != nil || got.Source != "cloud" || got.Response != answer || r.Usage().CostMicros != 2 || cloudCalls.Load() != 1 {
		t.Fatal(got, err, r.Usage())
	}
}
