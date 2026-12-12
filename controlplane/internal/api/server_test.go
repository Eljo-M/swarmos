package api

import (
	"bufio"
	"bytes"
	"crypto/sha256"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/verifier"
	"io"
	"net"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"
)

const testSecret = "0123456789abcdef0123456789abcdef"

func server(t *testing.T) *Server {
	t.Helper()
	h, err := kernelbridge.Open(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(h.Close)
	s, err := New(h, testSecret)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(s.Close)
	return s
}
func request(s *Server, path, body string, mutate func(*http.Request)) *httptest.ResponseRecorder {
	verb := "GET"
	if body != "" {
		verb = "POST"
	}
	r := httptest.NewRequest(verb, "http://127.0.0.1:8181"+path, strings.NewReader(body))
	r.RemoteAddr = "127.0.0.1:5678"
	r.Header.Set("Authorization", "Bearer "+testSecret)
	r.Header.Set("Content-Type", "application/json")
	r.Header.Set("Origin", "http://127.0.0.1:8181")
	if mutate != nil {
		mutate(r)
	}
	w := httptest.NewRecorder()
	s.ServeHTTP(w, r)
	return w
}

func TestGuard(t *testing.T) {
	s := server(t)
	for _, tc := range []struct {
		status int
		edit   func(*http.Request)
	}{
		{403, func(r *http.Request) { r.Host = "external.invalid"; r.Header.Del("Origin") }},
		{403, func(r *http.Request) { r.RemoteAddr = "203.0.113.14:80" }},
		{403, func(r *http.Request) { r.Header.Set("Origin", "https://127.0.0.1:8181") }},
		{403, func(r *http.Request) { r.Header.Add("Origin", "null") }},
		{403, func(r *http.Request) { r.Header.Set("Sec-Fetch-Site", "cross-site") }},
		{401, func(r *http.Request) { r.Header.Del("Authorization") }},
		{401, func(r *http.Request) { r.Header.Add("Authorization", "Bearer secret") }},
		{401, func(r *http.Request) { r.Header.Set("Authorization", "Bearer invalid") }},
		{415, func(r *http.Request) { r.Header.Set("Content-Type", "text/plain") }},
	} {
		w := request(s, "/api/checkpoint", "{}", tc.edit)
		if w.Code != tc.status || strings.Contains(w.Body.String(), testSecret) {
			t.Fatalf("status %d wanted %d: %s", w.Code, tc.status, w.Body)
		}
	}
	for _, bad := range []string{"[]", "null", "{} {}", "{\"root\":null}", "{\"id\":1,\"id\":1}"} {
		if w := request(s, "/api/checkpoint", bad, nil); w.Code != 400 {
			t.Fatalf("%s: %d", bad, w.Code)
		}
	}
	if request(s, "/api/checkpoint", strings.Repeat("x", maxRequestBytes+1), nil).Code != 413 {
		t.Fatal("missing size cap")
	}
	if request(s, "/api/events?after=-1", "", nil).Code != 400 {
		t.Fatal("bad cursor")
	}
	if w := request(s, "/api/events", "", func(r *http.Request) { r.Header.Del("Authorization") }); w.Code != 200 || !strings.Contains(w.Body.String(), "\"latest\":0") {
		t.Fatal(w.Body)
	}
}

func TestCheckpointAndRestore(t *testing.T) {
	s := server(t)
	w := request(s, "/api/checkpoint", "{}", nil)
	var point checkpoint
	if w.Code != 200 || json.Unmarshal(w.Body.Bytes(), &point) != nil || len(point.Root) != 64 {
		t.Fatal(w.Code, w.Body)
	}
	if request(s, "/api/restore", "{\"root\":\"../\"}", nil).Code != 400 {
		t.Fatal("malformed root")
	}
	r := request(s, "/api/restore", w.Body.String(), nil)
	if r.Code != 200 || !bytes.Equal(w.Body.Bytes(), r.Body.Bytes()) {
		t.Fatal(r.Code, r.Body)
	}
	batch, _, _ := s.since(0, 2)
	if batch.Latest != 2 || !bytes.Contains(batch.Events[1], []byte("\"restore\"")) {
		t.Fatal(batch)
	}
}

func TestVerifyPublicFields(t *testing.T) {
	s := server(t)
	source := "éPRIVATE_SOURCE"
	e := verifier.Evidence{ID: "doc", SourceURL: "https://me:password@example.org/doc?key=hidden#fragment", FetchTimestamp: "2026-01-02T01:02:03Z", Source: source, SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(source))), ByteEnd: 2, Quote: "é"}
	q := verifyRequest{Graph: verifier.Graph{Evidence: []verifier.Evidence{e}, Claims: []verifier.Claim{{ID: "c", Text: "é", Evidence: []string{"doc"}, Requires: []string{}, Contradicts: []string{}}}, Invalidated: []string{}}, Target: "c", Gate: verifier.Calibration{Alpha: .25, Score: .8, Calibration: []float64{.1, .5, .7}}}
	body, _ := json.Marshal(q)
	if w := request(s, "/api/verify", string(body), nil); w.Code != 200 || !strings.Contains(w.Body.String(), "VERIFIED") {
		t.Fatal(w.Code, w.Body)
	}
	for _, bad := range []string{strings.Replace(string(body), "\"score\":0.8", "\"score\":null", 1), strings.Replace(string(body), "\"target\"", "\"Target\"", 1), strings.Replace(string(body), "\"byte_end\":2", "\"byte_end\":1", 1)} {
		if w := request(s, "/api/verify", bad, nil); w.Code < 400 {
			t.Fatal(w.Code, w.Body)
		}
	}
	data := request(s, "/api/events", "", nil).Body.String()
	if !strings.Contains(data, "é") || !strings.Contains(data, "https://example.org/doc") {
		t.Fatal(data)
	}
	for _, private := range []string{testSecret, "password", "hidden", "fragment", "PRIVATE_SOURCE"} {
		if strings.Contains(data, private) {
			t.Fatal("private material in event")
		}
	}
}

func TestBoundedLog(t *testing.T) {
	s := server(t)
	if s.Publish("bad kind", 1) == nil || s.Publish("value", strings.Repeat("v", maxEventBytes)) == nil {
		t.Fatal("invalid event accepted")
	}
	data := map[string]int{"value": 1}
	if err := s.Publish("dag", data); err != nil {
		t.Fatal(err)
	}
	data["value"] = 2
	r, _, _ := s.since(0, 1)
	if !bytes.Contains(r.Events[0], []byte("\"value\":1")) {
		t.Fatal("payload alias")
	}
	var wg sync.WaitGroup
	for n := 0; n < 8; n++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := 0; i < 100; i++ {
				if err := s.Publish("ifc", i); err != nil {
					t.Error(err)
					return
				}
				s.since(0, 1)
			}
		}()
	}
	wg.Wait()
	r, _, _ = s.since(0, maxEvents)
	if len(r.Events) != maxEvents || r.Latest != 801 || r.Oldest != 290 {
		t.Fatal(r.Latest, r.Oldest)
	}
	for i, raw := range r.Events {
		var e Event
		if json.Unmarshal(raw, &e) != nil || e.Seq != r.Oldest+uint64(i) {
			t.Fatal(i)
		}
	}
	s.Close()
	if s.Publish("dag", 1) != ErrClosed || request(s, "/api/events", "", nil).Code != 503 {
		t.Fatal("closed")
	}
}

func connect(t *testing.T, h *httptest.Server) (net.Conn, *bufio.Reader) {
	t.Helper()
	address := h.Listener.Addr().String()
	conn, err := net.DialTimeout("tcp", address, 3*time.Second)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { conn.Close() })
	conn.SetDeadline(time.Now().Add(10 * time.Second))
	fmt.Fprintf(conn, "GET /api/ws?after=1 HTTP/1.1\r\nHost: %s\r\nOrigin: %s\r\nConnection: keep-alive, Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n", address, h.URL)
	reader := bufio.NewReader(conn)
	res, err := http.ReadResponse(reader, &http.Request{Method: "GET"})
	if err != nil {
		t.Fatal(err)
	}
	if res.StatusCode != 101 || res.Header.Get("Sec-WebSocket-Accept") != "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=" {
		t.Fatal(res)
	}
	return conn, reader
}
func readFrame(t *testing.T, r *bufio.Reader, op byte) []byte {
	t.Helper()
	var header [2]byte
	if _, err := io.ReadFull(r, header[:]); err != nil {
		t.Fatal(err)
	}
	if header[0] != 128+op || header[1]&128 != 0 {
		t.Fatal(header)
	}
	size := uint64(header[1])
	switch size {
	case 126:
		var n uint16
		if err := binary.Read(r, binary.BigEndian, &n); err != nil {
			t.Fatal(err)
		}
		size = uint64(n)
	case 127:
		if err := binary.Read(r, binary.BigEndian, &size); err != nil {
			t.Fatal(err)
		}
	}
	if size > maxEventBytes {
		t.Fatal(size)
	}
	data := make([]byte, size)
	if _, err := io.ReadFull(r, data); err != nil {
		t.Fatal(err)
	}
	return data
}

func TestStreamReplayLiveAndClose(t *testing.T) {
	s := server(t)
	h := httptest.NewServer(s)
	defer h.Close()
	for _, data := range []string{"old", "current"} {
		if err := s.Publish("dag", data); err != nil {
			t.Fatal(err)
		}
	}
	conn, r := connect(t, h)
	if !bytes.Contains(readFrame(t, r, 1), []byte("\"seq\":2")) {
		t.Fatal("replay")
	}
	if err := s.Publish("outbox", strings.Repeat("x", 66000)); err != nil {
		t.Fatal(err)
	}
	if !bytes.Contains(readFrame(t, r, 1), []byte("\"seq\":3")) {
		t.Fatal("live")
	}
	conn.Write([]byte{0x89, 0x81, 1, 2, 3, 4, 'a' ^ 1})
	if string(readFrame(t, r, 10)) != "a" {
		t.Fatal("ping")
	}
	conn.Write([]byte{0x89, 0})
	if binary.BigEndian.Uint16(readFrame(t, r, 8)) != 1002 {
		t.Fatal("unmasked ping accepted")
	}
	_, r = connect(t, h)
	readFrame(t, r, 1)
	readFrame(t, r, 1)
	s.Close()
	if _, err := r.ReadByte(); err == nil {
		t.Fatal("stream survived shutdown")
	}
}
