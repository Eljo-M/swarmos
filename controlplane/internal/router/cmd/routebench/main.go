// Command routebench pairs loopback inference with exact-request replay on
// temporary unavailability. It never sends user data or executes model text.
package main

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"github.com/Eljo-M/swarmos/controlplane/internal/router"
	"net/http"
	"net/http/httptest"
	"os"
	"strings"
	"time"
)

type sample struct {
	Prompt   string `json:"prompt"`
	Expected string `json:"expected"`
	Match    bool   `json:"exact_match"`
	Input    int64  `json:"input_tokens"`
	Output   int64  `json:"output_tokens"`
	Digest   string `json:"response_sha256"`
	Local    int64  `json:"inference_ns"`
	Replay   int64  `json:"unavailable_replay_ns"`
}
type report struct {
	Model     string    `json:"model"`
	Protocol  string    `json:"protocol"`
	System    string    `json:"system"`
	MaxTokens int64     `json:"max_tokens"`
	Started   time.Time `json:"started_at"`
	Rows      []sample  `json:"samples"`
}

func run(ctx context.Context, protocol, url, model string) (report, error) {
	r := report{Model: model, Protocol: protocol, System: "Return just the integer answer, with no explanation.", MaxTokens: 16, Started: time.Now().UTC()}
	client, err := router.NewLocalChat(protocol, url, 4096)
	if err != nil {
		return r, err
	}
	defer client.CloseIdleConnections()
	if err = client.Health(ctx); err != nil {
		return r, err
	}
	unavailable := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) { w.WriteHeader(http.StatusServiceUnavailable) }))
	defer unavailable.Close()
	standby, err := router.NewLocalChat(protocol, unavailable.URL, 4096)
	if err != nil {
		return r, err
	}
	defer standby.CloseIdleConnections()
	for _, item := range [][2]string{
		{"6 * 7", "42"}, {"15 + 27", "42"}, {"81 / 9", "9"}, {"22 - 13", "9"},
		{"What is the length of [2, 5, 8]?", "3"}, {"How many bytes are in ASCII 'cat' without quotes?", "3"},
		{"In Go what does 19 % 5 evaluate to?", "4"}, {"How many bits in two bytes?", "16"},
		{"Sum the integers from 1 to 10 inclusive.", "55"}, {"What is 12 squared?", "144"},
		{"Index of 7 in the zero-based array [4,7,9]?", "1"}, {"How many seconds in 3 minutes?", "180"},
	} {
		q := router.Request{Model: model, System: r.System, Prompt: item[0], MaxOutputTokens: r.MaxTokens}
		start := time.Now()
		live, err := client.Generate(ctx, q)
		elapsed := time.Since(start)
		if err != nil {
			return r, fmt.Errorf("live query %d: %w", len(r.Rows)+1, err)
		}
		replay, err := router.NewReplay(map[router.Request]router.Response{q: live})
		if err != nil {
			return r, err
		}
		start = time.Now()
		fallback, err := standby.GenerateOrReplay(ctx, q, replay)
		delay := time.Since(start)
		if err != nil {
			return r, err
		}
		if fallback.Source != "replay" || fallback.Response != live || elapsed <= 0 || delay <= 0 {
			return r, errors.New("failed replay or insufficient clock resolution")
		}
		digest := sha256.Sum256([]byte(live.Text))
		r.Rows = append(r.Rows, sample{item[0], item[1], strings.TrimSpace(live.Text) == item[1], live.InputTokens, live.OutputTokens, hex.EncodeToString(digest[:]), elapsed.Nanoseconds(), delay.Nanoseconds()})
	}
	return r, nil
}

func main() {
	protocol := flag.String("protocol", "sse", "sse or ndjson")
	url := flag.String("url", "http://127.0.0.1:18081", "trusted local origin")
	model := flag.String("model", "local", "served model alias")
	flag.Parse()
	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Minute)
	defer cancel()
	result, err := run(ctx, *protocol, *url, *model)
	if err == nil {
		err = json.NewEncoder(os.Stdout).Encode(result)
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
