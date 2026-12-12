package api

import (
	"crypto/sha256"
	"encoding/json"
	"fmt"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	v "github.com/Eljo-M/swarmos/controlplane/internal/verifier"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
	"net/http"
	"strings"
	"testing"
)

func TestResearchControl(t *testing.T) {
	s := server(t)
	const claim = "The gate is open."
	source := func(id, body, quote string) v.Evidence {
		start := strings.Index(body, quote)
		return v.Evidence{ID: id, SourceURL: "https://private:password@example.org/" + id + "?token=hidden", FetchTimestamp: "2026-01-01T00:00:00Z", Source: body, Quote: quote, SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(body))), ByteStart: start, ByteEnd: start + len(quote)}
	}
	job := workflow.Review{Text: claim, Supporting: []v.Evidence{source("alpha", claim, claim), source("beta", claim, claim)}, Challenges: []v.Evidence{}, Alpha: .25, Calibration: []float64{.2, .3, .4}}
	post := func(status int, want kb.Verdict) {
		t.Helper()
		b, err := json.Marshal(job)
		if err != nil {
			t.Fatal(err)
		}
		w := request(s, "/api/research", string(b), nil)
		if w.Code != status {
			t.Fatal(w.Code, w.Body.String())
		}
		if status == 200 {
			var result workflow.Outcome
			if json.Unmarshal(w.Body.Bytes(), &result) != nil || result.Verdict != want || len(result.Digest) != 64 || len(result.Snapshot) != 64 {
				t.Fatal(w.Body.String())
			}
		}
	}
	if w := request(s, "/api/research", "{}", func(r *http.Request) { r.Header.Del("Authorization") }); w.Code != 401 {
		t.Fatal(w.Code)
	}
	post(200, kb.Verified)
	// Two records from one host are capped at one independent source.
	job.Calibration = []float64{.2, .3, .58}
	post(200, kb.Abstain)
	job.Challenges = []v.Evidence{source("correction", "private notes\nThe gate is not open.\n", "The gate is not open.")}
	post(200, kb.Contested)
	job.Supporting[0] = source("alpha", "Refuted: "+claim, claim)
	post(422, "")
	job.Supporting[0].SHA256 = strings.Repeat("a", 64)
	post(422, "")
	events := request(s, "/api/events", "", nil).Body.String()
	for _, secret := range []string{"password", "hidden", "private notes", "?token="} {
		if strings.Contains(events, secret) {
			t.Errorf("leaked %s", secret)
		}
	}
	for _, kind := range []string{"dag", "claims", "outbox", "ifc", "checkpoint"} {
		if !strings.Contains(events, "\"kind\":\""+kind+"\"") {
			t.Fatal(kind)
		}
	}
}
