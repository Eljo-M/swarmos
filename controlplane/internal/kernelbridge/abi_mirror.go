//go:build !linux || nocgo || !cgo

package kernelbridge

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"
)

type portable struct {
	mu        sync.RWMutex
	workspace string
	data      portableSnapshots
	closed    bool
}

var workspaces sync.Map

func Open(workspace string) (SignedHandle, error) {
	if !validName(workspace) {
		return nil, ErrInvalid
	}
	abs, err := filepath.Abs(workspace)
	if err != nil {
		return nil, ErrInvalid
	}
	info, err := os.Stat(abs)
	if err != nil || !info.IsDir() {
		return nil, ErrIO
	}
	abs, err = filepath.EvalSymlinks(abs)
	if err != nil {
		return nil, ErrIO
	}
	if _, ok := workspaces.LoadOrStore(abs, true); ok {
		return nil, ErrDenied
	}
	return &portable{workspace: abs, data: portableSnapshots{root: abs}}, nil
}
func (p *portable) Close() {
	p.mu.Lock()
	defer p.mu.Unlock()
	if !p.closed {
		p.closed = true
		workspaces.Delete(p.workspace)
	}
}

func fields(raw []byte, v any, names ...string) bool {
	var obj map[string]json.RawMessage
	if json.Unmarshal(raw, &obj) != nil || len(obj) != len(names) {
		return false
	}
	for _, name := range names {
		val := obj[name]
		if val == nil || bytes.Equal(val, []byte("null")) {
			return false
		}
	}
	d := json.NewDecoder(bytes.NewReader(raw))
	d.DisallowUnknownFields()
	return d.Decode(v) == nil
}

var idPattern = regexp.MustCompile("^[a-zA-Z0-9][a-zA-Z0-9_.:-]{0,127}$")
var hostPattern = regexp.MustCompile("^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?([.][a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?)*$")
var shaPattern = regexp.MustCompile("^[a-f0-9]{64}$")

func namesOK(names []string, re *regexp.Regexp, maxSize int) bool {
	if names == nil || len(names) > maxSize {
		return false
	}
	seen := map[string]bool{}
	for _, s := range names {
		if len(s) > 253 || !re.MatchString(s) || seen[s] {
			return false
		}
		seen[s] = true
	}
	return true
}

func (p *portable) Call(op Operation, b []byte) ([]byte, error) {
	p.mu.RLock()
	defer p.mu.RUnlock()
	if p.closed {
		return nil, ErrClosed
	}
	return p.call(op, b)
}

func (p *portable) call(op Operation, b []byte) ([]byte, error) {
	if err := ValidateObject(b); err != nil {
		return nil, err
	}
	switch op {
	case IFC:
		var q struct {
			Principal, Domain string
			Allow, Delegated  []string
			Labels            []json.RawMessage
		}
		if !fields(b, &q, "principal", "domain", "allow", "delegated", "labels") || !idPattern.MatchString(q.Principal) || !namesOK([]string{q.Domain}, hostPattern, 1) || !namesOK(q.Allow, hostPattern, 256) || !namesOK(q.Delegated, hostPattern, 256) || len(q.Labels) == 0 || len(q.Labels) > 4096 {
			return nil, ErrInvalid
		}
		reason := "allowed"
		if !slices.Contains(q.Allow, q.Domain) || !slices.Contains(q.Delegated, q.Domain) {
			reason = "domain"
		}
		for _, r := range q.Labels {
			var l Label
			if !fields(r, &l, "principal", "integrity", "confidentiality") || !l.Valid() || !idPattern.MatchString(l.Principal) {
				return nil, ErrInvalid
			}
			if reason == "allowed" {
				switch {
				case l.Principal != q.Principal:
					reason = "principal"
				case l.Integrity != Trusted:
					reason = "untrusted"
				case l.Confidentiality != Public:
					reason = "confidential"
				}
			}
		}
		return json.Marshal(map[string]any{"allowed": reason == "allowed", "reason": reason})
	case Conformal:
		var q struct {
			Alpha, Score float64
			Calibration  []*float64
		}
		if !fields(b, &q, "alpha", "score", "calibration") || q.Alpha <= 0 || q.Alpha >= 1 || q.Score < 0 || q.Score > 1 || len(q.Calibration) < 1 || len(q.Calibration) > 1048576 {
			return nil, ErrInvalid
		}
		scores := make([]float64, len(q.Calibration))
		for i, x := range q.Calibration {
			if x == nil || *x < 0 || *x > 1 {
				return nil, ErrInvalid
			}
			scores[i] = *x
		}
		slices.Sort(scores)
		rank, err := ConformalRank(len(scores), q.Alpha)
		if err != nil {
			return nil, err
		}
		var t *float64
		if rank <= len(scores) {
			t = &scores[rank-1]
		}
		return json.Marshal(map[string]any{"rank": rank, "threshold": t, "accepted": t != nil && q.Score > *t})
	case Claims:
		return mirrorClaims(b)
	case Merge:
		return mirrorMerge(b)
	case Snapshot:
		if !fields(b, &struct{}{}) {
			return nil, ErrInvalid
		}
		id, err := p.data.Snapshot()
		if err != nil {
			return nil, err
		}
		return json.Marshal(map[string]string{"root": id})
	case Restore:
		var q struct{ Root string }
		if !fields(b, &q, "root") || !shaPattern.MatchString(q.Root) {
			return nil, ErrInvalid
		}
		if err := p.data.Restore(q.Root); err != nil {
			return nil, err
		}
		return []byte("{}"), nil
	case Exec:
		var q struct {
			Argv    []*string
			Timeout int `json:"timeout_ms"`
		}
		if !fields(b, &q, "argv", "timeout_ms") || len(q.Argv) < 1 || len(q.Argv) > 128 || q.Timeout < 1 || q.Timeout > 60000 {
			return nil, ErrInvalid
		}
		for _, arg := range q.Argv {
			if arg == nil || strings.ContainsRune(*arg, 0) {
				return nil, ErrInvalid
			}
		}
		if !strings.HasPrefix(*q.Argv[0], "/") && !filepath.IsAbs(*q.Argv[0]) {
			return nil, ErrInvalid
		}
		// The portable build cannot prove confinement. Never execute on the host.
		return nil, ErrUnsupported
	default:
		return nil, ErrUnsupported
	}
}
