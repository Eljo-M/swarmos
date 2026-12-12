package main

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"
	"unicode"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge/focus"
	"github.com/Eljo-M/swarmos/controlplane/internal/router/session"
)

// Desktop streams are private to the requesting client. Model prompts, deltas
// and proposed actions must never be sent to the public event history.
type desktopServer struct {
	native    *focus.Bridge
	running   chan struct{}
	mu        sync.Mutex
	proposals map[string]proposal
}

type proposal struct {
	Agent string `json:"agent"`
	Color string `json:"color"`
	Text  string `json:"text"`
}

func desktop(ctx context.Context, token, executable string, publish func(string, any) error, fallback http.Handler) (http.Handler, func(), error) {
	d := &desktopServer{running: make(chan struct{}, 1)}
	cleanup := func() {}
	if executable != "" {
		b, err := focus.Start(ctx, executable, publish)
		if err != nil {
			return nil, nil, err
		}
		d.native = b
		cleanup = func() { _ = b.Close() }
	}
	mux := http.NewServeMux()
	mux.Handle("/desktop/", authorized(token, d))
	mux.Handle("/", fallback)
	return mux, cleanup, nil
}

func (d *desktopServer) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Cross-Origin-Resource-Policy", "same-origin")
	w.Header().Set("X-Content-Type-Options", "nosniff")
	addr, ok := r.Context().Value(http.LocalAddrContextKey).(*net.TCPAddr)
	host, port, err := net.SplitHostPort(r.Host)
	peer, _, peerErr := net.SplitHostPort(r.RemoteAddr)
	if !ok || err != nil || peerErr != nil || !net.ParseIP(peer).IsLoopback() ||
		!(host == "localhost" || net.ParseIP(host).IsLoopback()) || port != fmt.Sprint(addr.Port) ||
		r.Method != "POST" || len(r.Header.Values("Origin")) != 1 || r.Header.Get("Origin") != "http://"+r.Host ||
		(r.Header.Get("Sec-Fetch-Site") != "" && r.Header.Get("Sec-Fetch-Site") != "same-origin") ||
		r.Header.Get("Content-Type") != "application/json" {
		http.Error(w, "Forbidden", 403)
		return
	}
	var q struct {
		session.Request
		Access string `json:"access"`
		ID     string `json:"id"`
	}
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 12288))
	decoder.DisallowUnknownFields()
	if decoder.Decode(&q) != nil || decoder.Decode(&struct{}{}) != io.EOF {
		http.Error(w, "Invalid request", 400)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	ctx, cancel := context.WithTimeout(r.Context(), 5*time.Minute)
	defer cancel()
	_ = http.NewResponseController(w).SetWriteDeadline(time.Now().Add(5*time.Minute + time.Second))
	enc := json.NewEncoder(w)
	armed := d.native.Running() && d.native.Armed()
	switch r.URL.Path {
	case "/desktop/models":
		probe, done := context.WithTimeout(ctx, 8*time.Second)
		defer done()
		models, err := session.Catalog(probe, q.Protocol, q.Origin, q.Access)
		if err != nil {
			http.Error(w, "No compatible local server at this origin", 502)
			return
		}
		_ = enc.Encode(map[string]any{"models": models, "native": d.native.Running(), "armed": armed})
	case "/desktop/status":
		_ = enc.Encode(map[string]bool{"native": d.native.Running(), "armed": armed})
	case "/desktop/submit":
		if !armed {
			http.Error(w, "Bridge disarmed", 409)
			return
		}
		d.mu.Lock()
		item, ok := d.proposals[q.ID]
		delete(d.proposals, q.ID)
		d.mu.Unlock()
		if !ok {
			http.Error(w, "Expired or unknown proposal", 404)
			return
		}
		if err := d.native.Submit(ctx, item.Agent, item.Color, item.Text); err != nil {
			http.Error(w, "Native proposal not applied", 409)
			return
		}
		_ = enc.Encode(map[string]string{"status": "applied"})
	case "/desktop/run":
		select {
		case d.running <- struct{}{}:
			defer func() { <-d.running }()
		default:
			http.Error(w, "Another swarm is active", 409)
			return
		}
		d.mu.Lock()
		d.proposals = nil
		d.mu.Unlock()
		w.Header().Set("Content-Type", "application/x-ndjson")
		var seq int
		var out sync.Mutex
		emit := func(kind string, data any) error {
			out.Lock()
			defer out.Unlock()
			seq++
			if err := enc.Encode(map[string]any{"kind": kind, "data": data, "seq": seq, "at": time.Now().UTC()}); err != nil {
				return err
			}
			return http.NewResponseController(w).Flush()
		}
		results, err := session.RunWithKey(ctx, q.Request, q.Access, emit)
		if err != nil {
			_ = emit("job", map[string]string{"status": "failed", "reason": "Check the selected model, local server and context window."})
			return
		}
		proposals := make(map[string]proposal)
		if d.native.Running() {
			for _, result := range results {
				item, valid := prepare(result)
				if !valid {
					continue
				}
				var id [16]byte
				if _, err := rand.Read(id[:]); err != nil {
					return
				}
				proposals[hex.EncodeToString(id[:])] = item
			}
		}
		if err := emit("job", map[string]any{"status": "completed", "proposals": proposals}); err == nil {
			d.mu.Lock()
			d.proposals = proposals
			d.mu.Unlock()
		}
	default:
		http.NotFound(w, r)
	}
}

func prepare(p session.Product) (proposal, bool) {
	colors := map[string]string{"plan": "#5b4ade", "minutes": "#00786d", "register": "#0067cb", "challenge": "#c53752", "decision": "#a03abe", "rows": "#b54c0a"}
	color, ok := colors[p.Agent]
	if !ok {
		return proposal{}, false
	}
	line := strings.Join(strings.Fields(p.Text), " ")
	var text strings.Builder
	units := 0
	for _, r := range line {
		if !unicode.IsPrint(r) {
			return proposal{}, false
		}
		units++
		if r > 0xffff {
			units++
		}
		if units > 160 {
			break
		}
		text.WriteRune(r)
	}
	return proposal{p.Agent, color, text.String()}, text.Len() > 0
}
