//go:build cgo && !nocgo && linux

package kernelbridge

/*
#cgo CFLAGS: -std=c11 -I${SRCDIR}/../../../contracts
#cgo LDFLAGS: -L${SRCDIR}/../../../engine/build -lswarmos_kernel -lstdc++ -lcrypto -lseccomp -lpthread -lm
#include "swarmos_abi.h"
*/
import "C"

import (
	"os"
	"path/filepath"
	"sync"
	"syscall"
	"unsafe"
)

// Fail the build if the headers disagree with the wire constants. The
// runtime check in Open also covers a stale, separately built archive.
var (
	_ [ABIVersion]struct{} = [C.SWARMOS_ABI_VERSION]struct{}{}
	_ [MaxRequest]struct{} = [C.SWARMOS_MAX_REQUEST_BYTES]struct{}{}
	_ [IFC]struct{}        = [C.SWARMOS_IFC]struct{}{}
	_ [Claims]struct{}     = [C.SWARMOS_CLAIMS]struct{}{}
	_ [Merge]struct{}      = [C.SWARMOS_MERGE]struct{}{}
	_ [Conformal]struct{}  = [C.SWARMOS_CONFORMAL]struct{}{}
	_ [Snapshot]struct{}   = [C.SWARMOS_SNAPSHOT]struct{}{}
	_ [Restore]struct{}    = [C.SWARMOS_RESTORE]struct{}{}
	_ [Exec]struct{}       = [C.SWARMOS_EXEC]struct{}{}
)

func nativeError(code C.swarmos_status) error {
	switch code {
	case C.SWARMOS_OK:
		return nil
	case C.SWARMOS_INVALID:
		return ErrInvalid
	case C.SWARMOS_ABI_MISMATCH:
		return ErrMismatch
	case C.SWARMOS_UNSUPPORTED:
		return ErrUnsupported
	case C.SWARMOS_IO:
		return ErrIO
	case C.SWARMOS_LIMIT:
		return ErrLimit
	case C.SWARMOS_DENIED:
		return ErrDenied
	case C.SWARMOS_NOT_FOUND:
		return ErrMissing
	default:
		return ErrInternal
	}
}

type workspaceID struct{ dev, ino uint64 }

var nativeWorkspaces sync.Map

type nativeHandle struct {
	mu  sync.RWMutex
	ptr *C.swarmos_kernel
	id  workspaceID
	dir string
}

// Open binds one live handle to an existing workspace in this process.
// Use the device and inode so aliases cannot independently open the same
// directory. The caller must Close the handle when the workspace is idle.
func Open(workspace string) (Handle, error) {
	if !validName(workspace) {
		return nil, ErrInvalid
	}
	abs, err := filepath.Abs(workspace)
	if err != nil {
		return nil, ErrIO
	}
	dir, err := filepath.EvalSymlinks(abs)
	if err != nil {
		return nil, ErrIO
	}
	info, err := os.Stat(dir)
	if err != nil || !info.IsDir() {
		return nil, ErrIO
	}
	if C.swarmos_abi_version() != ABIVersion {
		return nil, ErrMismatch
	}
	st, ok := info.Sys().(*syscall.Stat_t)
	if !ok {
		return nil, ErrIO
	}
	id := workspaceID{st.Dev, st.Ino}
	// Restore exchanges the entire directory. Its canonical name stays
	// reserved even after the original inode has been retired.
	if _, busy := nativeWorkspaces.LoadOrStore(dir, struct{}{}); busy {
		return nil, ErrDenied
	}
	if _, busy := nativeWorkspaces.LoadOrStore(id, struct{}{}); busy {
		nativeWorkspaces.Delete(dir)
		return nil, ErrDenied
	}

	var ptr *C.swarmos_kernel
	path := []byte(dir)
	status := C.swarmos_open(ABIVersion, (*C.uint8_t)(unsafe.Pointer(&path[0])), C.size_t(len(path)), &ptr)
	if err := nativeError(status); err != nil || ptr == nil {
		nativeWorkspaces.Delete(id)
		nativeWorkspaces.Delete(dir)
		if err == nil {
			return nil, ErrInternal
		}
		return nil, err
	}
	return &nativeHandle{ptr: ptr, id: id, dir: dir}, nil
}

// Call borrows the caller's bytes only during the synchronous call. Each
// invocation owns its output slot until the kernel frees it. No allocator
// or buffer address crosses back to a caller of this Go method.
func (h *nativeHandle) Call(op Operation, request []byte) ([]byte, error) {
	h.mu.RLock()
	defer h.mu.RUnlock()
	if h.ptr == nil {
		return nil, ErrClosed
	}
	if err := ValidateObject(request); err != nil {
		return nil, err
	}
	if op < IFC || op > Exec {
		return nil, ErrUnsupported
	}
	var out C.swarmos_buffer
	status := C.swarmos_call(h.ptr, C.uint32_t(op), (*C.uint8_t)(unsafe.Pointer(&request[0])), C.size_t(len(request)), &out)
	defer C.swarmos_buffer_free(&out)
	if err := nativeError(status); err != nil {
		return nil, err
	}
	if out.data == nil || out.size == 0 {
		return nil, ErrInternal
	}
	// Apply the Go decoder's size cap before allocation and before
	// narrowing size_t to the signed C int accepted by C.GoBytes.
	if out.size > MaxRequest {
		return nil, ErrLimit
	}
	result := C.GoBytes(unsafe.Pointer(out.data), C.int(out.size))
	if err := ValidateObject(result); err != nil {
		return nil, ErrInternal
	}
	return result, nil
}

// Close drains readers before releasing native state. Repeated calls,
// including calls concurrent with a new owner, are harmless.
func (h *nativeHandle) Close() {
	h.mu.Lock()
	defer h.mu.Unlock()
	if h.ptr == nil {
		return
	}
	C.swarmos_close(h.ptr)
	h.ptr = nil
	nativeWorkspaces.Delete(h.id)
	nativeWorkspaces.Delete(h.dir)
}
