package kernelbridge

import (
	"bytes"
	"errors"
	"os"
	"path/filepath"
	"testing"
)

func TestWorkspaceRestoresCapturedBytes(t *testing.T) {
	dir := filepath.Join(t.TempDir(), "root")
	if err := os.MkdirAll(filepath.Join(dir, "nested"), 0700); err != nil {
		t.Fatal(err)
	}
	h, err := Open(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer h.Close()
	path := filepath.Join(dir, "nested", "value")
	before := []byte{0, 1, 255, 4}
	if err := os.WriteFile(path, before, 0600); err != nil {
		t.Fatal(err)
	}
	type ref struct {
		Root string `json:"root"`
	}
	snapshot := func() ref {
		var point ref
		if err := Invoke(h, Snapshot, struct{}{}, &point); err != nil {
			t.Fatal(err)
		}
		return point
	}
	first := snapshot()
	if err := os.WriteFile(path, []byte("changed"), 0600); err != nil {
		t.Fatal(err)
	}
	after := filepath.Join(dir, "after")
	if err := os.WriteFile(after, []byte("later"), 0600); err != nil {
		t.Fatal(err)
	}
	second := snapshot()
	if first == second {
		t.Fatal("snapshot identity did not reflect a file edit")
	}
	if err := Invoke(h, Restore, first, &struct{}{}); err != nil {
		t.Fatal(err)
	}
	if b, err := os.ReadFile(path); err != nil || !bytes.Equal(b, before) {
		t.Fatal(b, err)
	}
	if _, err := os.Stat(after); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("future file survived", err)
	}
	if dup, err := Open(dir); err != ErrDenied {
		if dup != nil {
			dup.Close()
		}
		t.Fatal("second owner after restore", err)
	}
	if err := Invoke(h, Restore, second, &struct{}{}); err != nil {
		t.Fatal(err)
	}
	if b, err := os.ReadFile(after); err != nil || string(b) != "later" {
		t.Fatal(b, err)
	}
}
