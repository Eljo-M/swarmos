package kernelbridge

import (
	"encoding/json"
	"os"
	"reflect"
	"strconv"
	"strings"
	"sync"
	"testing"
)

func testHandle(t *testing.T) Handle {
	t.Helper()
	h, e := Open(t.TempDir())
	if e != nil {
		t.Fatal(e)
	}
	t.Cleanup(h.Close)
	return h
}

func TestLockedWireVectors(t *testing.T) {
	h := testHandle(t)
	raw, err := os.ReadFile("../../../contracts/vectors.json")
	if err != nil {
		t.Fatal(err)
	}
	var vectors map[string]struct {
		Request, Response json.RawMessage
		Reject            [][]any
	}
	if err = json.Unmarshal(raw, &vectors); err != nil {
		t.Fatal(err)
	}
	for name, op := range map[string]Operation{"claim_dag": Claims, "ifc_policy": IFC, "ast_merge": Merge, "conformal_gate": Conformal} {
		t.Run(name, func(t *testing.T) {
			v := vectors[name]
			out, err := h.Call(op, v.Request)
			if err != nil {
				t.Fatal(err)
			}
			var want, got any
			if json.Unmarshal(v.Response, &want) != nil || json.Unmarshal(out, &got) != nil || !reflect.DeepEqual(want, got) {
				t.Fatalf("response %s, want %s", out, v.Response)
			}
			for _, r := range v.Reject {
				if r[0] != "request" {
					continue
				}
				t.Run(r[1].(string), func(t *testing.T) {
					var obj any
					if err := json.Unmarshal(v.Request, &obj); err != nil {
						t.Fatal(err)
					}
					cursor := obj
					parts := strings.Split(r[1].(string), "/")[1:]
					for i, key := range parts {
						switch p := cursor.(type) {
						case map[string]any:
							if i == len(parts)-1 {
								p[key] = r[2]
							}
							cursor = p[key]
						case []any:
							j, e := strconv.Atoi(key)
							if e != nil {
								t.Fatal(e)
							}
							if i == len(parts)-1 {
								p[j] = r[2]
							}
							cursor = p[j]
						default:
							t.Fatal("bad pointer")
						}
					}
					invalid, err := json.Marshal(obj)
					if err != nil {
						t.Fatal(err)
					}
					if _, err = h.Call(op, invalid); err == nil {
						t.Errorf("accepted invalid request %s", invalid)
					}
				})
			}
		})
	}
}
func TestDecimalRankBoundary(t *testing.T) {
	h := testHandle(t)
	var result struct {
		Rank      int
		Threshold float64
		Accepted  bool
	}
	err := Invoke(h, Conformal, map[string]any{
		"calibration": []float64{.1, .2, .3, .4, .5, .6, .7, .8, .9},
		"alpha":       .7, "score": .35,
	}, &result)
	if err != nil || result.Rank != 3 || result.Threshold != .3 || !result.Accepted {
		t.Fatal(result, err)
	}
}

func TestHandleLifetime(t *testing.T) {
	h := testHandle(t)
	var snap struct {
		Root string `json:"root"`
	}
	if err := Invoke(h, Snapshot, struct{}{}, &snap); err != nil || len(snap.Root) != 64 {
		t.Fatal(snap, err)
	}
	if err := Invoke(h, Restore, snap, &struct{}{}); err != nil {
		t.Fatal(err)
	}
	var wg sync.WaitGroup
	for range 24 {
		wg.Add(1)
		go func() {
			defer wg.Done()
			_, err := h.Call(Snapshot, []byte("{}"))
			if err != nil && err != ErrClosed {
				t.Error(err)
			}
		}()
	}
	h.Close()
	wg.Wait()
	if _, err := h.Call(Snapshot, []byte("{}")); err != ErrClosed {
		t.Fatal(err)
	}
}
func TestInvalidWireInput(t *testing.T) {
	for _, s := range []string{`{"x":1,"\u0078":2}`, `{"x":[{"i":1,"i":2}]}`, "[]", "null", "{}{}", "{", "", "{\"x\":\"\xff\"}"} {
		if ValidateObject([]byte(s)) == nil {
			t.Errorf("accepted %q", s)
		}
	}
	if ValidateObject(make([]byte, MaxRequest+1)) != ErrLimit {
		t.Fatal("missing request cap")
	}
}
