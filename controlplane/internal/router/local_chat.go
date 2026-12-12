package router

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/url"
	"runtime"
	"strconv"
	"strings"
	"syscall"
	"time"
	"unicode/utf8"
)

var ErrUnavailable = errors.New("router: local server unavailable")

type LocalChat struct {
	access string
	client *http.Client
	base   string
	window int64
	sse    bool
}

// NewLocalChat accepts "ndjson" or "sse" and a numeric loopback origin.
// Run the trusted inference server with remote model forwarding disabled.
func NewLocalChat(protocol, baseURL string, contextTokens int64) (*LocalChat, error) {
	return NewLocalSession(protocol, baseURL, contextTokens, "")
}

// NewLocalSession pins a caller-supplied credential to a validated loopback
// origin. No environment credentials, proxy or redirected hosts are used.
func NewLocalSession(protocol, baseURL string, contextTokens int64, access string) (*LocalChat, error) {
	if len(access) > 1024 || strings.IndexFunc(access, func(r rune) bool { return r < 33 || r > 126 }) >= 0 {
		return nil, ErrInvalid
	}
	u, err := url.Parse(baseURL)
	if err != nil || (u.Path != "" && u.Path != "/") || u.ForceQuery || u.RawPath != "" ||
		strings.HasSuffix(u.Host, ":") || contextTokens <= 0 || (protocol != "ndjson" && protocol != "sse") {
		return nil, ErrInvalid
	}
	if u.Port() != "" {
		if port, err := strconv.ParseUint(u.Port(), 10, 16); err != nil || port == 0 {
			return nil, ErrInvalid
		}
	}
	h, err := NewHTTP(Local, baseURL, "")
	if err != nil {
		return nil, err
	}
	return &LocalChat{client: h.client, base: u.Scheme + "://" + u.Host, window: contextTokens, sse: protocol == "sse", access: access}, nil
}

func (b *LocalChat) CloseIdleConnections() { b.client.CloseIdleConnections() }

func (b *LocalChat) send(ctx context.Context, method, path string, body []byte) (io.ReadCloser, error) {
	req, err := http.NewRequestWithContext(ctx, method, b.base+path, bytes.NewReader(body))
	if err != nil {
		return nil, ErrInvalid
	}
	if body != nil {
		req.Header.Set("Content-Type", "application/json")
		if b.sse {
			req.Header.Set("Accept", "text/event-stream")
		} else {
			req.Header.Set("Accept", "application/x-ndjson")
		}
	}
	if b.access != "" {
		req.Header.Set("Authorization", "Bearer "+b.access)
	}
	res, err := b.client.Do(req)
	if err != nil {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		// Winsock returns WSAECONNREFUSED directly. Permission errors and
		// timeouts must never authorize a fallback.
		if errors.Is(err, syscall.ECONNREFUSED) || (runtime.GOOS == "windows" && errors.Is(err, syscall.Errno(10061))) {
			return nil, ErrUnavailable
		}
		return nil, ErrBackend
	}
	if res.StatusCode == http.StatusOK {
		return res.Body, nil
	}
	res.Body.Close()
	if res.StatusCode == http.StatusServiceUnavailable {
		return nil, ErrUnavailable
	}
	return nil, ErrBackend
}

// Health probes readiness without sending a prompt or loading a model.
func (b *LocalChat) Health(ctx context.Context) error {
	if ctx == nil {
		return ErrInvalid
	}
	ctx, cancel := context.WithTimeout(ctx, 2*time.Second)
	defer cancel()
	path := "/api/tags"
	if b.sse {
		path = "/health"
	}
	body, err := b.send(ctx, http.MethodGet, path, nil)
	if err != nil {
		return err
	}
	defer body.Close()
	raw, err := io.ReadAll(io.LimitReader(body, maxTextBytes+1))
	if ctx.Err() != nil {
		return ctx.Err()
	}
	if err != nil || len(raw) > maxTextBytes {
		return ErrBackend
	}
	if b.sse && len(bytes.TrimSpace(raw)) == 0 {
		return nil
	}
	var status struct {
		Status string
		Models []json.RawMessage
	}
	if json.Unmarshal(raw, &status) != nil || (b.sse && status.Status != "ok") || (!b.sse && status.Models == nil) {
		return ErrBackend
	}
	return nil
}

type Tool struct {
	Name        string          `json:"name"`
	Description string          `json:"description,omitempty"`
	Parameters  json.RawMessage `json:"parameters"`
}

// ToolCall is an untrusted proposal. Callers must validate arguments against
// the tool schema and authorize any effects separately.
type ToolCall struct {
	ID        string          `json:"id,omitempty"`
	Name      string          `json:"name"`
	Arguments json.RawMessage `json:"arguments"`
}

type ChatResponse struct {
	Response
	Calls []ToolCall `json:"calls,omitempty"`
}

type RoutedResponse struct {
	Response
	Source string `json:"source"`
}

const maxTools = 128

func (b *LocalChat) payload(q Request, tools []Tool) ([]byte, error) {
	model := strings.ToLower(strings.TrimSpace(q.Model))
	if !q.valid() || model == "" || strings.HasSuffix(model, ":cloud") || strings.HasSuffix(model, "-cloud") || len(tools) > maxTools {
		return nil, ErrInvalid
	}
	messages := []map[string]string{}
	if q.System != "" {
		messages = append(messages, map[string]string{"role": "system", "content": q.System})
	}
	messages = append(messages, map[string]string{"role": "user", "content": q.Prompt})
	body := map[string]any{"model": q.Model, "stream": true, "messages": messages}
	if b.sse {
		body["max_tokens"] = q.MaxOutputTokens
		body["stream_options"] = map[string]bool{"include_usage": true}
	} else {
		body["options"] = map[string]int64{"num_predict": q.MaxOutputTokens, "num_ctx": b.window}
	}
	if len(tools) > 0 {
		seen := make(map[string]bool)
		specs := make([]map[string]any, 0, len(tools))
		size := 0
		for _, t := range tools {
			var schema struct{ Type string }
			size += len(t.Parameters) + len(t.Description)
			if size > maxTextBytes || !validRoute.MatchString(t.Name) || seen[t.Name] || !utf8.ValidString(t.Description) ||
				!utf8.Valid(t.Parameters) || json.Unmarshal(t.Parameters, &schema) != nil || schema.Type != "object" {
				return nil, ErrInvalid
			}
			seen[t.Name] = true
			specs = append(specs, map[string]any{"type": "function", "function": t})
		}
		body["tools"] = specs
	}
	raw, err := json.Marshal(body)
	if err != nil {
		return nil, ErrInvalid
	}
	// Reserve one token per serialized byte as a conservative estimate,
	// including tool definitions. Verify actual template usage on completion.
	if int64(len(raw)) > b.window-q.MaxOutputTokens {
		return nil, ErrBudget
	}
	return raw, nil
}

type chatStream struct {
	result ChatResponse
	text   strings.Builder
	emit   func(string) error
}

func (s *chatStream) appendText(delta string) error {
	if delta == "" {
		return nil
	}
	s.text.WriteString(delta)
	if s.emit != nil {
		return s.emit(delta)
	}
	return nil
}

// Stream emits provisional text synchronously. Only a successful return
// exposes complete tool calls and verified usage. A nil callback collects text.
func (b *LocalChat) Stream(ctx context.Context, q Request, tools []Tool, emit func(string) error) (ChatResponse, error) {
	if ctx == nil {
		return ChatResponse{}, ErrInvalid
	}
	if err := ctx.Err(); err != nil {
		return ChatResponse{}, err
	}
	raw, err := b.payload(q, tools)
	if err != nil {
		return ChatResponse{}, err
	}
	path := "/api/chat"
	if b.sse {
		path = "/v1/chat/completions"
	}
	body, err := b.send(ctx, http.MethodPost, path, raw)
	if err != nil {
		return ChatResponse{}, err
	}
	defer body.Close()
	limited := &io.LimitedReader{R: body, N: maxTextBytes + 1}
	scan := bufio.NewScanner(limited)
	scan.Buffer(nil, maxTextBytes)
	s := chatStream{emit: emit}
	if b.sse {
		err = s.readEvents(scan)
	} else {
		err = s.readLines(scan)
	}
	if ctx.Err() != nil {
		return ChatResponse{}, ctx.Err()
	}
	if err != nil {
		return ChatResponse{}, err
	}
	if limited.N == 0 || scan.Err() != nil {
		return ChatResponse{}, ErrBackend
	}
	r := s.result
	r.Text = s.text.String()
	if r.InputTokens < 1 || r.InputTokens > b.window-q.MaxOutputTokens || r.OutputTokens < 0 || r.OutputTokens > q.MaxOutputTokens ||
		(r.OutputTokens == 0 && (r.Text != "" || len(r.Calls) > 0)) {
		return ChatResponse{}, ErrUsage
	}
	for _, call := range r.Calls {
		known := false
		for _, t := range tools {
			if t.Name == call.Name {
				known = true
				break
			}
		}
		args := bytes.TrimSpace(call.Arguments)
		if !known || len(args) == 0 || args[0] != '{' || !json.Valid(args) {
			return ChatResponse{}, ErrBackend
		}
	}
	return r, nil
}

func (b *LocalChat) Generate(ctx context.Context, q Request) (Response, error) {
	r, err := b.Stream(ctx, q, nil, nil)
	return r.Response, err
}

// GenerateOrReplay never substitutes a recording for a partial or invalid response.
func (b *LocalChat) GenerateOrReplay(ctx context.Context, q Request, replay *Replay) (RoutedResponse, error) {
	r, err := b.Generate(ctx, q)
	source := "local"
	if err == ErrUnavailable && replay != nil {
		r, err = replay.Generate(ctx, q)
		source = "replay"
		if err == nil && r.InputTokens > b.window-q.MaxOutputTokens {
			return RoutedResponse{}, ErrUsage
		}
	}
	if err != nil {
		return RoutedResponse{}, err
	}
	return RoutedResponse{Response: r, Source: source}, nil
}

// CallHybrid prefers a local route. Passing a nonempty cloud route explicitly
// permits this request to leave the host if the local readiness probe fails
// with ErrUnavailable. Only one generation is dispatched and billed.
func (r *Router) CallHybrid(ctx context.Context, q Request, local, cloud string) (RoutedResponse, error) {
	route, ok := r.routes[local]
	if !ok {
		return RoutedResponse{}, ErrRoute
	}
	b, ok := route.Backend.(*LocalChat)
	if !ok || b == nil || ctx == nil || (route.Model != "" && route.Model != q.Model) {
		return RoutedResponse{}, ErrInvalid
	}
	ctx, cancel := context.WithTimeout(ctx, r.limit.Timeout)
	defer cancel()
	target, source := local, "local"
	if cloud != "" {
		remote, ok := r.routes[cloud]
		if !ok || remote.Model == "" || cloud == local {
			return RoutedResponse{}, ErrRoute
		}
		if _, err := b.payload(q, nil); err != nil {
			return RoutedResponse{}, err
		}
		err := b.Health(ctx)
		if err == ErrUnavailable {
			target, source, q.Model = cloud, "cloud", remote.Model
		} else if err != nil {
			return RoutedResponse{}, err
		}
	}
	answer, err := r.Call(ctx, target, q)
	if err != nil {
		return RoutedResponse{}, err
	}
	return RoutedResponse{Response: answer, Source: source}, nil
}
