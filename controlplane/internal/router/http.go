package router

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"
	"unicode/utf8"
)

// Wire selects the POST format. The configured URL is the complete endpoint.
type Wire uint8

const (
	ChatCompletions Wire = iota + 1 // /v1/chat/completions
	Messages                        // /v1/messages
	Generate                        // /api/generate
	Local                           // Request -> Response on a loopback endpoint
)

type HTTPBackend struct {
	endpoint string
	wire     Wire
	key      string
	client   *http.Client
}

// NewHTTP requires TLS off loopback. Redirects are disabled so credentials
// and request bodies cannot be forwarded to another authority.
func NewHTTP(wire Wire, endpoint, key string) (*HTTPBackend, error) {
	u, err := url.Parse(endpoint)
	if err != nil || u.Hostname() == "" || u.User != nil || u.RawQuery != "" || u.Fragment != "" || strings.ContainsAny(key, "\r\n") || wire < ChatCompletions || wire > Local {
		return nil, ErrInvalid
	}
	loopback := net.ParseIP(u.Hostname()).IsLoopback()
	if u.Scheme != "https" && !(u.Scheme == "http" && loopback) {
		return nil, ErrInvalid
	}
	if wire == Local && !loopback {
		return nil, ErrInvalid
	}
	if wire == Messages && key == "" {
		return nil, ErrInvalid
	}
	client := &http.Client{
		Timeout:       5 * time.Minute,
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
		Transport: &http.Transport{
			DialContext:         (&net.Dialer{Timeout: 10 * time.Second, KeepAlive: 30 * time.Second}).DialContext,
			TLSHandshakeTimeout: 10 * time.Second, MaxResponseHeaderBytes: 64 << 10, MaxIdleConnsPerHost: 8, IdleConnTimeout: 30 * time.Second,
		},
	}
	return &HTTPBackend{wire: wire, endpoint: endpoint, key: key, client: client}, nil
}

func (h *HTTPBackend) CloseIdleConnections() { h.client.CloseIdleConnections() }

func (h *HTTPBackend) payload(q Request) any {
	if h.wire == Local {
		return q
	}
	body := map[string]any{"model": q.Model, "stream": false}
	if h.wire == Generate {
		body["prompt"] = q.Prompt
		body["options"] = map[string]any{"num_predict": q.MaxOutputTokens}
		if q.System != "" {
			body["system"] = q.System
		}
		return body
	}
	msgs := []map[string]string{}
	if h.wire == ChatCompletions {
		body["max_completion_tokens"] = q.MaxOutputTokens
		if q.System != "" {
			msgs = append(msgs, map[string]string{"role": "system", "content": q.System})
		}
	} else {
		body["max_tokens"] = q.MaxOutputTokens
		if q.System != "" {
			body["system"] = q.System
		}
	}
	body["messages"] = append(msgs, map[string]string{"role": "user", "content": q.Prompt})
	return body
}

func (h *HTTPBackend) Generate(ctx context.Context, q Request) (Response, error) {
	if !q.valid() {
		return Response{}, ErrInvalid
	}
	if err := ctx.Err(); err != nil {
		return Response{}, err
	}
	body, err := json.Marshal(h.payload(q))
	if err != nil {
		return Response{}, ErrInvalid
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, h.endpoint, bytes.NewReader(body))
	if err != nil {
		return Response{}, ErrInvalid
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Accept", "application/json")
	if h.wire == Messages {
		req.Header.Set("x-api-key", h.key)
		req.Header.Set("anthropic-version", "2023-06-01")
	} else if h.key != "" {
		req.Header.Set("Authorization", "Bearer "+h.key)
	}
	res, err := h.client.Do(req)
	if err != nil {
		if ctx.Err() != nil {
			return Response{}, ctx.Err()
		}
		if errors.Is(err, context.DeadlineExceeded) {
			return Response{}, context.DeadlineExceeded
		}
		return Response{}, ErrBackend
	}
	defer res.Body.Close()
	if res.StatusCode != http.StatusOK {
		return Response{}, ErrBackend
	}
	raw, err := io.ReadAll(io.LimitReader(res.Body, maxTextBytes+1))
	if err != nil || len(raw) > maxTextBytes || !utf8.Valid(raw) {
		return Response{}, ErrBackend
	}
	return decodeResponse(h.wire, raw)
}

func decodeResponse(w Wire, b []byte) (Response, error) {
	var in, out *int64
	var text *string
	switch w {
	case ChatCompletions:
		var reply struct {
			Choices []struct{ Message struct{ Content *string } }
			Usage   struct {
				In  *int64 `json:"prompt_tokens"`
				Out *int64 `json:"completion_tokens"`
			}
		}
		if json.Unmarshal(b, &reply) != nil || len(reply.Choices) != 1 {
			return Response{}, ErrBackend
		}
		text = reply.Choices[0].Message.Content
		in, out = reply.Usage.In, reply.Usage.Out
	case Messages:
		var reply struct {
			Content []struct {
				Type string
				Text *string
			}
			Usage struct {
				In      *int64 `json:"input_tokens"`
				Out     *int64 `json:"output_tokens"`
				Read    int64  `json:"cache_read_input_tokens"`
				Created int64  `json:"cache_creation_input_tokens"`
			}
		}
		if json.Unmarshal(b, &reply) != nil || len(reply.Content) == 0 {
			return Response{}, ErrBackend
		}
		var result strings.Builder
		for _, block := range reply.Content {
			if block.Type != "text" || block.Text == nil {
				return Response{}, ErrBackend
			}
			result.WriteString(*block.Text)
		}
		s := result.String()
		text = &s
		in, out = reply.Usage.In, reply.Usage.Out
		if in != nil {
			for _, extra := range []int64{reply.Usage.Read, reply.Usage.Created} {
				if *in < 0 || extra < 0 || *in+extra < 0 {
					return Response{}, ErrUsage
				}
				*in += extra
			}
		}
	case Generate:
		var reply struct {
			Done     bool
			Response *string
			In       *int64 `json:"prompt_eval_count"`
			Out      *int64 `json:"eval_count"`
		}
		if json.Unmarshal(b, &reply) != nil || !reply.Done {
			return Response{}, ErrBackend
		}
		text = reply.Response
		in, out = reply.In, reply.Out
	case Local:
		var reply struct {
			Text *string `json:"text"`
			In   *int64  `json:"input_tokens"`
			Out  *int64  `json:"output_tokens"`
		}
		if json.Unmarshal(b, &reply) != nil {
			return Response{}, ErrBackend
		}
		text = reply.Text
		in, out = reply.In, reply.Out
	default:
		return Response{}, ErrInvalid
	}
	if text == nil {
		return Response{}, ErrBackend
	}
	if in == nil || out == nil || *in < 1 || *out < 0 || (*out == 0 && *text != "") {
		return Response{}, ErrUsage
	}
	return Response{Text: *text, InputTokens: *in, OutputTokens: *out}, nil
}
