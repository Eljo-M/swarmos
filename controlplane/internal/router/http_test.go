package router

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"reflect"
	"sync/atomic"
	"testing"
)

func TestWireFormats(t *testing.T) {
	cases := []struct {
		name              string
		wire              Wire
		request, response string
	}{
		{"chat", ChatCompletions,
			`{"model":"small","stream":false,"messages":[{"role":"system","content":"system instruction"},{"role":"user","content":"sensitive prompt"}],"max_completion_tokens":7}`,
			`{"choices":[{"message":{"content":"private response"}}],"usage":{"prompt_tokens":3,"completion_tokens":2}}`},
		{"messages", Messages,
			`{"model":"small","stream":false,"messages":[{"role":"user","content":"sensitive prompt"}],"system":"system instruction","max_tokens":7}`,
			`{"content":[{"type":"text","text":"private "},{"type":"text","text":"response"}],"usage":{"input_tokens":1,"cache_read_input_tokens":2,"output_tokens":2}}`},
		{"generate", Generate,
			`{"model":"small","stream":false,"system":"system instruction","prompt":"sensitive prompt","options":{"num_predict":7}}`,
			`{"done":true,"response":"private response","prompt_eval_count":3,"eval_count":2}`},
		{"local", Local,
			`{"model":"small","system":"system instruction","prompt":"sensitive prompt","max_output_tokens":7}`,
			`{"text":"private response","input_tokens":3,"output_tokens":2}`},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Method != http.MethodPost || r.Header.Get("Content-Type") != "application/json" || r.URL.Path != "/model" {
					t.Error("request metadata")
				}
				if tc.wire == Messages {
					if r.Header.Get("x-api-key") != "test" || r.Header.Get("anthropic-version") != "2023-06-01" || r.Header.Get("Authorization") != "" {
						t.Error("headers")
					}
				} else if r.Header.Get("Authorization") != "Bearer test" {
					t.Error("bearer header")
				}
				var got, want any
				if json.NewDecoder(r.Body).Decode(&got) != nil || json.Unmarshal([]byte(tc.request), &want) != nil || !reflect.DeepEqual(got, want) {
					t.Error("wire request mismatch")
				}
				w.Header().Set("Content-Type", "application/json")
				io.WriteString(w, tc.response)
			}))
			defer srv.Close()
			b, err := NewHTTP(tc.wire, srv.URL+"/model", "test")
			if err != nil {
				t.Fatal(err)
			}
			defer b.CloseIdleConnections()
			got, err := b.Generate(context.Background(), question)
			if err != nil || got != answer {
				t.Fatalf("response %v, %v", got, err)
			}
		})
	}
}

func TestTransportBoundaries(t *testing.T) {
	for _, s := range []string{"http://example.com", "https://a:b@example.com", "https://example.com/?secret=value", "file:///var/tmp", "http://127.0.0.1.example.org"} {
		if _, err := NewHTTP(ChatCompletions, s, "test"); !errors.Is(err, ErrInvalid) {
			t.Errorf("accepted %q", s)
		}
	}
	if _, err := NewHTTP(Local, "https://example.com", ""); !errors.Is(err, ErrInvalid) {
		t.Fatal(err)
	}
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		if r.URL.Path == "/forward" {
			t.Error("redirect leaked credentials")
			return
		}
		http.Redirect(w, r, "/forward", http.StatusTemporaryRedirect)
	}))
	defer srv.Close()
	b, err := NewHTTP(Messages, srv.URL, "test")
	if err != nil {
		t.Fatal(err)
	}
	defer b.CloseIdleConnections()
	if _, err := b.Generate(context.Background(), question); !errors.Is(err, ErrBackend) || calls.Load() != 1 {
		t.Fatal(err)
	}
}

func TestIncompleteResponses(t *testing.T) {
	for _, tc := range []struct {
		wire Wire
		body string
		want error
	}{
		{Local, `{"text":"x","input_tokens":1}`, ErrUsage},
		{Messages, `{"content":[{"type":"other"}]}`, ErrBackend},
		{Generate, `{"response":"x","done":false}`, ErrBackend},
		{ChatCompletions, `{"choices":[]}`, ErrBackend},
		{ChatCompletions, `{"choices":[{"message":{"content":"x"}}]}`, ErrUsage},
		{Local, `{"text":"x","input_tokens":1,"output_tokens":1}{}`, ErrBackend},
	} {
		if _, err := decodeResponse(tc.wire, []byte(tc.body)); !errors.Is(err, tc.want) {
			t.Errorf("got %v want %v", err, tc.want)
		}
	}
}
