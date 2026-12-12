//go:build !linux || nocgo || !cgo

package kernelbridge

import (
	"crypto/sha256"
	"encoding/hex"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"sync"
	"time"
)

// Portable snapshots live only for the lifetime of a Handle. The host must
// dedicate a quiescent directory and a trusted parent on the same filesystem.
// This build supports regular files and directories, never follows links,
// and rolls back a failed installation without promising crash atomicity.
type portableSnapshots struct {
	mu      sync.Mutex
	root    string
	trees   map[string][]treeEntry
	blobs   map[[32]byte][]byte
	size    int
	entries int
}

type treeEntry struct {
	path     string
	mode     fs.FileMode
	modified time.Time
	digest   [32]byte
}

const maxTreeBytes = 64 << 20
const maxTreeEntries = 16384

func readRegular(path string, before fs.FileInfo, limit int) ([]byte, error) {
	if before.Size() > int64(limit) {
		return nil, ErrLimit
	}
	f, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	check := func() bool {
		info, e := f.Stat()
		return e == nil && info.Mode().IsRegular() && os.SameFile(before, info) && info.Size() == before.Size() && info.ModTime().Equal(before.ModTime())
	}
	if !check() {
		return nil, ErrIO
	}
	b, err := io.ReadAll(io.LimitReader(f, int64(limit)+1))
	if err != nil || len(b) > limit || int64(len(b)) != before.Size() || !check() {
		return nil, ErrIO
	}
	return b, nil
}

func (s *portableSnapshots) scan() (string, []treeEntry, map[[32]byte][]byte, error) {
	var tree []treeEntry
	pending := map[[32]byte][]byte{}
	remaining := maxTreeBytes
	hash := sha256.New()
	writeField(hash, "swarmos/portable-files/v1")
	err := filepath.WalkDir(s.root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if len(tree) >= maxTreeEntries {
			return ErrLimit
		}
		info, err := d.Info()
		if err != nil {
			return err
		}
		if !info.IsDir() && !info.Mode().IsRegular() {
			return ErrUnsupported
		}
		rel, err := filepath.Rel(s.root, path)
		if err != nil || !filepath.IsLocal(rel) {
			return ErrInvalid
		}
		if rel == "." && !info.IsDir() {
			return ErrInvalid
		}
		entry := treeEntry{path: rel, mode: info.Mode(), modified: info.ModTime()}
		if !info.IsDir() {
			b, err := readRegular(path, info, remaining)
			if err != nil {
				return err
			}
			remaining -= len(b)
			entry.digest = sha256.Sum256(b)
			if _, ok := s.blobs[entry.digest]; !ok {
				pending[entry.digest] = b
			}
		}
		writeField(hash, filepath.ToSlash(rel))
		writeField(hash, fmt.Sprintf("%o/%d/%d", entry.mode, entry.modified.Unix(), entry.modified.Nanosecond()))
		hash.Write(entry.digest[:])
		tree = append(tree, entry)
		return nil
	})
	if err != nil {
		return "", nil, nil, err
	}
	return hex.EncodeToString(hash.Sum(nil)), tree, pending, nil
}

func (s *portableSnapshots) Snapshot() (string, error) {
	s.mu.Lock()
	defer s.mu.Unlock()
	id, tree, pending, err := s.scan()
	if err != nil {
		return "", err
	}
	if _, ok := s.trees[id]; ok {
		return id, nil
	}
	total := s.size
	for _, b := range pending {
		total += len(b)
	}
	if total > 4*maxTreeBytes || len(s.trees) >= 1024 || s.entries+len(tree) > 262144 {
		return "", ErrLimit
	}
	if s.trees == nil {
		s.trees = map[string][]treeEntry{}
		s.blobs = map[[32]byte][]byte{}
	}
	for k, v := range pending {
		s.blobs[k] = v
	}
	s.size = total
	s.entries += len(tree)
	s.trees[id] = tree
	return id, nil
}

func (s *portableSnapshots) materialize(path string, tree []treeEntry) error {
	for _, e := range tree {
		dst := filepath.Join(path, e.path)
		if e.mode.IsDir() {
			if err := os.Mkdir(dst, 0700); err != nil {
				return err
			}
		} else {
			b, ok := s.blobs[e.digest]
			if !ok || sha256.Sum256(b) != e.digest {
				return ErrIO
			}
			if err := os.WriteFile(dst, b, 0600); err != nil {
				return err
			}
		}
	}
	for i := len(tree) - 1; i >= 0; i-- {
		e := tree[i]
		dst := filepath.Join(path, e.path)
		if err := os.Chtimes(dst, e.modified, e.modified); err != nil {
			return err
		}
		if err := os.Chmod(dst, e.mode.Perm()); err != nil {
			return err
		}
	}
	return nil
}

func (s *portableSnapshots) Restore(id string) error {
	s.mu.Lock()
	defer s.mu.Unlock()
	tree, ok := s.trees[id]
	if !ok {
		return ErrMissing
	}
	if !filepath.IsAbs(s.root) || filepath.Dir(s.root) == s.root {
		return ErrDenied
	}
	current, _, _, err := s.scan()
	if err != nil {
		return err
	}
	if current == id {
		return nil
	}
	tmp, err := os.MkdirTemp(filepath.Dir(s.root), ".swarmos-restore-")
	if err != nil {
		return err
	}
	fresh, old := filepath.Join(tmp, "next"), filepath.Join(tmp, "prior")
	keep := false
	defer func() {
		if !keep {
			os.RemoveAll(tmp)
		}
	}()
	if err := s.materialize(fresh, tree); err != nil {
		return err
	}
	// Detect changes made while staging. Never retire an unexamined tree.
	again, _, _, err := s.scan()
	if err != nil {
		return err
	}
	if again != current {
		return ErrIO
	}
	if err := os.Rename(s.root, old); err != nil {
		return err
	}
	if err := os.Rename(fresh, s.root); err != nil {
		if rollback := os.Rename(old, s.root); rollback != nil {
			keep = true
			return errors.Join(err, fmt.Errorf("prior workspace preserved at %s: %w", old, rollback))
		}
		return err
	}
	return nil
}
