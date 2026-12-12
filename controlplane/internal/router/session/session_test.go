package session

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/dag"
	"github.com/Eljo-M/swarmos/controlplane/internal/router"
)

func TestModels(t *testing.T) {
	for _, tc := range []struct {
		protocol, path, body string
		want                 []string
	}{
		{"ndjson", "/api/tags", `{"models":[{"name":"z:latest","model":"z:latest"},{"model":"a"},{"name":"a"},{"name":"x:cloud"},{"name":"y:8b-CLOUD"},{"name":"hidden","remote_host":"https://example.org"},{"name":"duplicate","remote_model":"upstream"},{"name":"duplicate"}]}`, []string{"a", "z:latest"}},
		{"sse", "/v1/models", `{"object":"list","data":[{"id":"org/weights"},{"id":"alias","remote_model":"remote"},{"id":"org/weights"},{"id":"invalid\nid"},{"id":"../model.gguf"}]}`, []string{"../model.gguf", "org/weights"}},
		{"sse", "/v1/models", `{"data":[]}`, []string{}},
	} {
		srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.Method != "GET" || r.URL.Path != tc.path || r.Header.Get("Authorization") != "" || r.ContentLength != 0 {
				t.Error("unexpected catalog request")
			}
			io.WriteString(w, tc.body)
		}))
		ids, err := Models(context.Background(), tc.protocol, srv.URL+"/")
		srv.Close()
		if err != nil || ids == nil || !slices.Equal(ids, tc.want) {
			t.Fatal(ids, err)
		}
	}
}

func TestCatalogBoundaries(t *testing.T) {
	ctx := context.Background()
	for _, origin := range []string{"https://example.org", "http://127.0.0.1.example.org", "http://localhost:8080", "http://127.0.0.1/forward", "http://127.0.0.1?token=value", "http://user@127.0.0.1"} {
		if _, err := Models(ctx, "sse", origin); err != router.ErrInvalid {
			t.Error(origin, err)
		}
	}
	for _, tc := range []struct {
		status int
		body   string
		want   error
	}{
		{307, "", router.ErrBackend}, {503, "", router.ErrUnavailable}, {401, "", router.ErrBackend},
		{200, `{"models":[]}`, router.ErrBackend}, {200, `{"data":[]}{}`, router.ErrBackend}, {200, strings.Repeat(" ", maxCatalog) + `{"data":[]}`, router.ErrBackend},
	} {
		srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.URL.Path != "/v1/models" {
				t.Error("redirect followed")
			}
			w.Header().Set("Location", "/forward")
			w.WriteHeader(tc.status)
			io.WriteString(w, tc.body)
		}))
		_, err := Models(ctx, "sse", srv.URL)
		srv.Close()
		if !errors.Is(err, tc.want) {
			t.Fatal(err)
		}
	}
}

func TestRunLiveDAG(t *testing.T) {
	for _, protocol := range []string{"ndjson", "sse"} {
		t.Run(protocol, func(t *testing.T) {
			ctx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
			defer cancel()
			// Both scouts must reach the server before either receives results.
			var scouts, posts atomic.Int32
			together := make(chan struct{})
			partial := make(chan struct{})
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Method == "GET" {
					if protocol == "sse" {
						io.WriteString(w, `{"data":[{"id":"small"}]}`)
					} else {
						io.WriteString(w, `{"models":[{"name":"small"}]}`)
					}
					return
				}
				posts.Add(1)
				var req struct {
					Model    string
					Stream   bool
					Messages []struct{ Content string }
					Tools    json.RawMessage
				}
				if json.NewDecoder(r.Body).Decode(&req) != nil || req.Model != "small" || !req.Stream || len(req.Messages) != 2 || req.Tools != nil {
					t.Error("unexpected request")
					return
				}
				var current assignment
				for _, a := range team {
					if strings.HasPrefix(req.Messages[0].Content, a.instruction) {
						current = a
					}
				}
				prompt := req.Messages[1].Content
				if current.id == "" || !strings.Contains(prompt, "write a test") {
					t.Error("missing task")
					return
				}
				for _, a := range team {
					if strings.Contains(prompt, "draft-"+a.id) != slices.Contains(current.parents, a.id) {
						t.Errorf("%s saw wrong inputs: %s", current.id, prompt)
					}
				}
				if current.role == dag.Scout {
					if scouts.Add(1) == 2 {
						close(together)
					}
					select {
					case <-together:
					case <-ctx.Done():
						return
					}
				}
				if protocol == "ndjson" {
					io.WriteString(w, `{"message":{"content":"draft-"},"done":false}`+"\n")
				} else {
					io.WriteString(w, `data: {"choices":[{"delta":{"content":"draft-"}}]}`+"\n\n")
				}
				w.(http.Flusher).Flush()
				if current.id == "plan" {
					select {
					case <-partial:
					case <-ctx.Done():
						return
					}
				}
				if protocol == "ndjson" {
					fmt.Fprintf(w, `{"message":{"content":%q},"done":true,"prompt_eval_count":7,"eval_count":3}`+"\n", current.id)
				} else {
					fmt.Fprintf(w, `data: {"choices":[{"delta":{"content":%q},"finish_reason":"stop"}],"usage":{"prompt_tokens":7,"completion_tokens":3}}`+"\n\ndata: [DONE]\n\n", current.id)
				}
			}))
			defer srv.Close()
			states := make(map[string]dag.State)
			final := make(map[string]string)
			var seq uint64
			products, err := Run(ctx, Request{protocol, srv.URL, "small", "write a test"}, func(kind string, data any) error {
				raw, err := json.Marshal(data)
				if err != nil {
					return err
				}
				switch kind {
				case "dag":
					var e struct {
						dag.Transition
						Parents []string `json:"depends_on"`
					}
					if err := json.Unmarshal(raw, &e); err != nil {
						return err
					}
					seq++
					if e.Sequence != seq || e.Parents == nil {
						t.Error("bad transition", string(raw))
					}
					for _, id := range e.Parents {
						if states[id] != dag.Succeeded {
							t.Error("premature dispatch")
						}
					}
					states[e.TaskID] = e.To
				case "agent":
					var e struct {
						Agent, Text, Model string
						Done               bool
					}
					if err := json.Unmarshal(raw, &e); err != nil {
						return err
					}
					if states[e.Agent] != dag.Running || e.Model != "small" || e.Text == "" {
						t.Error("invalid agent event", string(raw))
					}
					if e.Done {
						final[e.Agent] = e.Text
					} else if e.Agent == "plan" && e.Text == "draft-" {
						close(partial)
					}
				default:
					t.Error("unexpected event", kind)
				}
				return nil
			})
			if err != nil || seq != 18 || len(products) != 6 || posts.Load() != 6 || len(final) != 6 {
				t.Fatal(seq, products, err)
			}
			for i, p := range products {
				if p.Agent != team[i].id || final[p.Agent] != p.Text || p.Text != "draft-"+p.Agent || states[p.Agent] != dag.Succeeded {
					t.Fatal(p)
				}
			}
		})
	}
}

func TestSessionFailsClosed(t *testing.T) {
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method == "GET" {
			io.WriteString(w, `{"models":[{"name":"small"},{"name":"remote","remote_host":"https://example.org"}]}`)
			return
		}
		calls.Add(1)
		io.WriteString(w, `{"message":{"content":"partial"},"done":false}`+"\n")
	}))
	defer srv.Close()
	ctx := context.Background()
	req := Request{"ndjson", srv.URL, "small", "task"}
	ignore := func(string, any) error { return nil }
	for _, id := range []string{"other", "remote", "x:cloud"} {
		bad := req
		bad.Model = id
		if _, err := Run(ctx, bad, ignore); err != router.ErrInvalid {
			t.Fatal(err)
		}
	}
	for _, task := range []string{"  ", strings.Repeat("x", maxBytes+1), "\xff"} {
		bad := req
		bad.Task = task
		if _, err := Run(ctx, bad, ignore); err != router.ErrInvalid {
			t.Fatal(err)
		}
	}
	if calls.Load() != 0 {
		t.Fatal("sent unapproved prompt")
	}
	products, err := Run(ctx, req, ignore)
	if !errors.Is(err, router.ErrBackend) || products != nil || calls.Load() != 1 {
		t.Fatal(products, err)
	}
	stop := errors.New("stream closed")
	count := 0
	_, err = Run(ctx, req, func(kind string, _ any) error {
		if kind == "agent" {
			count++
			return stop
		}
		return nil
	})
	if !errors.Is(err, stop) || count != 1 || calls.Load() != 2 {
		t.Fatal(err)
	}
}

func TestSessionBounds(t *testing.T) {
	if got := excerpt("a世界", 5); got != "a世" {
		t.Fatal(got)
	}
	for _, tc := range []struct {
		body string
		want error
	}{{"  ", router.ErrBackend}, {strings.Repeat("a", maxBytes+1), router.ErrBudget}} {
		srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			if r.Method == "GET" {
				io.WriteString(w, `{"models":[{"name":"small"}]}`)
				return
			}
			fmt.Fprintf(w, `{"message":{"content":%q},"done":true,"prompt_eval_count":7,"eval_count":3}`, tc.body)
		}))
		_, err := Run(context.Background(), Request{"ndjson", srv.URL, "small", "task"}, func(kind string, data any) error {
			if kind == "agent" {
				raw, _ := json.Marshal(data)
				var event struct {
					Done bool
					Text string
				}
				if json.Unmarshal(raw, &event) != nil || event.Done || len(event.Text) > maxBytes {
					t.Error("invalid partial output")
				}
			}
			return nil
		})
		srv.Close()
		if !errors.Is(err, tc.want) {
			t.Fatal(err)
		}
	}
}
