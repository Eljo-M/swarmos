package main

import (
	"bytes"
	"context"
	"encoding/json"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

const initMessage = `{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"test","version":"1"},"capabilities":{},"protocolVersion":"2025-11-25"}}`

func TestFlags(t *testing.T) {
	for _, args := range [][]string{{"-demo", "-workspace", "."}, {"-demo", "-scenario"}, {"-demo", "-stdio"}, {"-demo", "-unix", "x"}} {
		if _, err := parse(args, io.Discard); err == nil {
			t.Errorf("accepted %q", args)
		}
	}
	for _, args := range [][]string{{"-listen", ":0"}, {"-listen", "0.0.0.0:88"}, {"-listen", "example.org:443"}, {"-listen", "[::]:3001"}, {"-stdio", "-scenario"}, {"-stdio", "-unix", "x"}, {"unexpected"}} {
		if _, err := parse(args, io.Discard); err == nil {
			t.Errorf("accepted %q", args)
		}
	}
	for _, addr := range []string{"127.0.0.1:0", "[::1]:8787"} {
		if _, err := parse([]string{"-listen", addr}, io.Discard); err != nil {
			t.Fatal(err)
		}
	}
	if err := run(context.Background(), options{}, "short", nil, nil, io.Discard); err == nil {
		t.Fatal("weak secret accepted")
	}
}

func TestGateStdio(t *testing.T) {
	query := strings.Join([]string{initMessage, `{"jsonrpc":"2.0","method":"notifications/initialized"}`,
		`{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"conformal_gate","arguments":{"alpha":0.25,"calibration":[0.75,0.5,0.25],"score":0.75}}}`,
		`{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"conformal_gate","arguments":{"alpha":0.25,"calibration":[null],"score":0.75}}}`}, "\n")
	var out bytes.Buffer
	if err := run(context.Background(), options{stdio: true}, "", strings.NewReader(query), &out, io.Discard); err != nil {
		t.Fatal(err)
	}
	lines := strings.Split(strings.TrimSpace(out.String()), "\n")
	if len(lines) != 3 || !strings.Contains(lines[2], `"code":-32602`) {
		t.Fatal(out.String())
	}
	var response struct {
		Result struct{ Content []struct{ Text string } }
	}
	if json.Unmarshal([]byte(lines[1]), &response) != nil || len(response.Result.Content) != 1 {
		t.Fatal(out.String())
	}
	var decision struct {
		Rank      int
		Threshold float64
		Accepted  *bool
	}
	if json.Unmarshal([]byte(response.Result.Content[0].Text), &decision) != nil || decision.Rank != 3 || decision.Threshold != .75 || decision.Accepted == nil || *decision.Accepted {
		t.Fatal(out.String())
	}
}

type announcement chan string

func (a announcement) Write(p []byte) (int, error) { a <- string(p); return len(p), nil }

func TestLocalHTTP(t *testing.T) {
	page := filepath.Join(t.TempDir(), "page.html")
	if err := os.WriteFile(page, []byte("<title>Observatory</title>"), 0600); err != nil {
		t.Fatal(err)
	}
	for _, token := range []string{"", strings.Repeat("f", 32)} {
		ctx, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		defer cancel()
		ready := make(announcement, 1)
		done := make(chan error, 1)
		go func() {
			done <- run(ctx, options{listen: "127.0.0.1:0", scenario: true, web: page}, token, nil, nil, ready)
		}()
		var url string
		select {
		case <-ctx.Done():
			t.Fatal("startup timed out")
		case e := <-done:
			t.Fatal("early exit", e)
		case line := <-ready:
			if token != "" && strings.Contains(line, token) {
				t.Fatal("credential in startup output")
			}
			url = strings.Fields(line)[3]
		}
		client := &http.Client{Timeout: 3 * time.Second, Transport: &http.Transport{}}
		call := func(method, path, auth, body string, code int) string {
			t.Helper()
			req, e := http.NewRequestWithContext(ctx, method, url+path, strings.NewReader(body))
			if e != nil {
				t.Fatal(e)
			}
			req.Header.Set("Content-Type", "application/json")
			req.Header.Set("Accept", "application/json")
			if auth != "" {
				req.Header.Set("Authorization", "Bearer "+auth)
			}
			res, e := client.Do(req)
			if e != nil {
				t.Fatal(e)
			}
			defer res.Body.Close()
			b, e := io.ReadAll(res.Body)
			if e != nil || res.StatusCode != code {
				t.Fatalf("%s got %d expected %d %s %v", path, res.StatusCode, code, b, e)
			}
			return string(b)
		}
		if call("GET", "", "", "", 200) != "<title>Observatory</title>" {
			t.Fatal("wrong page")
		}
		call("GET", "page.html", "", "", 404)
		events := call("GET", "api/events", "", "", 200)
		for _, kind := range []string{"dag", "ifc", "claims", "checkpoint", "outbox"} {
			if !strings.Contains(events, `"kind":"`+kind+`"`) {
				t.Errorf("missing %s", kind)
			}
		}
		call("POST", "api/checkpoint", "wrong", "{}", 401)
		if token != "" {
			call("POST", "api/checkpoint", token, "{}", 200)
			call("POST", "mcp", "", initMessage, 401)
			call("POST", "mcp", token, initMessage, 200)
		} else {
			call("POST", "mcp", "", initMessage, 404)
		}
		client.CloseIdleConnections()
		cancel()
		select {
		case e := <-done:
			if e != nil {
				t.Fatal(e)
			}
		case <-time.After(6 * time.Second):
			t.Fatal("shutdown timed out")
		}
	}
}
