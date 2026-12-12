package main

import (
	"context"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"

	"github.com/Eljo-M/swarmos/controlplane/internal/router/session"
)

func TestDesktopSessionScope(t *testing.T) {
	const code = "desktop-access-for-isolated-test"
	handler, closeSession, err := desktop(context.Background(), code, "", nil, http.NotFoundHandler())
	if err != nil {
		t.Fatal(err)
	}
	defer closeSession()
	for _, tc := range []struct {
		path, origin, key string
		want              int
	}{
		{"status", "http://127.0.0.1:8787", code, 200},
		{"status", "http://127.0.0.1:8787", "", 401},
		{"status", "http://127.0.0.1:9999", code, 403},
		{"status", "https://example.invalid", code, 403},
		{"submit", "http://127.0.0.1:8787", code, 409},
		{"status", "", code, 403},
	} {
		req := httptest.NewRequest("POST", "http://127.0.0.1:8787/desktop/"+tc.path, strings.NewReader("{}"))
		req.RemoteAddr = "127.0.0.1:8898"
		req = req.WithContext(context.WithValue(req.Context(), http.LocalAddrContextKey, &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1), Port: 8787}))
		req.Header.Set("Origin", tc.origin)
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Authorization", "Bearer "+tc.key)
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, req)
		if w.Code != tc.want || strings.Contains(w.Body.String(), code) {
			t.Fatalf("unexpected desktop result: %d", w.Code)
		}
	}
}

func TestDesktopProposals(t *testing.T) {
	if _, ok := prepare(session.Product{Agent: "unknown", Text: "move"}); ok {
		t.Fatal("unassigned agent")
	}
	if _, ok := prepare(session.Product{Agent: "plan", Text: "text\u202eabc"}); ok {
		t.Fatal("bidirectional override")
	}
	v, ok := prepare(session.Product{Agent: "register", Text: "text\n\n with\tspaces"})
	if !ok || v.Text != "text with spaces" {
		t.Fatal("proposal must stay on one line")
	}
	v, ok = prepare(session.Product{Agent: "plan", Text: strings.Repeat("🌊", 200)})
	if !ok || len([]rune(v.Text)) != 80 {
		t.Fatal("UTF-16 boundary")
	}
}
