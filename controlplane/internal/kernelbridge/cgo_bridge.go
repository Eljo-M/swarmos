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
	_ [ExtensionVersion]struct{} = [C.SWARMOS_EXTENSION_VERSION]struct{}{}
	_ [VerifiedExec]struct{}     = [C.SWARMOS_VERIFIED_EXEC]struct{}{}
	_ [RefutedExec]struct{}      = [C.SWARMOS_REFUTED_EXEC]struct{}{}
	_ [ClaimDAG]struct{}         = [C.SWARMOS_CLAIM_DAG]struct{}{}
	_ [CoWRoot]struct{}          = [C.SWARMOS_COW_ROOT]struct{}{}
	_ [32]struct{}               = [C.SWARMOS_SEED_BYTES]struct{}{}
	_ [32]struct{}               = [C.SWARMOS_PUBLIC_KEY_BYTES]struct{}{}
	_ [64]struct{}               = [C.SWARMOS_SIGNATURE_BYTES]struct{}{}
	_ [ABIVersion]struct{}       = [C.SWARMOS_ABI_VERSION]struct{}{}
	_ [MaxRequest]struct{}       = [C.SWARMOS_MAX_REQUEST_BYTES]struct{}{}
	_ [IFC]struct{}              = [C.SWARMOS_IFC]struct{}{}
	_ [Claims]struct{}           = [C.SWARMOS_CLAIMS]struct{}{}
	_ [Merge]struct{}            = [C.SWARMOS_MERGE]struct{}{}
	_ [Conformal]struct{}        = [C.SWARMOS_CONFORMAL]struct{}{}
	_ [Snapshot]struct{}         = [C.SWARMOS_SNAPSHOT]struct{}{}
	_ [Restore]struct{}          = [C.SWARMOS_RESTORE]struct{}{}
	_ [Exec]struct{}             = [C.SWARMOS_EXEC]struct{}{}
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
func Open(workspace string) (SignedHandle, error) {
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
	if C.swarmos_abi_version() != ABIVersion || C.swarmos_extension_version() != ExtensionVersion {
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
	return copyResponse(out)
}

func copyResponse(out C.swarmos_buffer) ([]byte, error) {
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

func cBytes(b []byte) *C.uint8_t { return (*C.uint8_t)(unsafe.Pointer(unsafe.SliceData(b))) }

func publicKey(seed []byte) ([]byte, error) {
	key := make([]byte, C.SWARMOS_PUBLIC_KEY_BYTES)
	if err := nativeError(C.swarmos_public_key(cBytes(seed), cBytes(key))); err != nil {
		return nil, err
	}
	return key, nil
}

func sign(seed []byte, kind ReceiptKind, ts uint64, payload []byte) ([]byte, error) {
	signature := make([]byte, C.SWARMOS_SIGNATURE_BYTES)
	status := C.swarmos_receipt_sign(cBytes(seed), C.uint32_t(kind), C.uint64_t(ts), cBytes(payload), C.size_t(len(payload)), cBytes(signature))
	if err := nativeError(status); err != nil {
		return nil, err
	}
	return signature, nil
}

func verify(key, payload []byte, r Receipt) error {
	return nativeError(C.swarmos_receipt_verify(cBytes(key), C.uint32_t(r.Kind), C.uint64_t(r.TimestampMS),
		cBytes(payload), C.size_t(len(payload)), cBytes(r.Signature)))
}

func (h *nativeHandle) CallSigned(op Operation, request, seed []byte, ts uint64) ([]byte, Receipt, error) {
	h.mu.RLock()
	defer h.mu.RUnlock()
	if h.ptr == nil {
		return nil, Receipt{}, ErrClosed
	}
	if err := validateSignedCall(op, seed, ts); err != nil {
		return nil, Receipt{}, err
	}
	if err := ValidateObject(request); err != nil {
		return nil, Receipt{}, err
	}
	var out C.swarmos_buffer
	var kind C.uint32_t
	signature := make([]byte, C.SWARMOS_SIGNATURE_BYTES)
	status := C.swarmos_call_signed(h.ptr, C.uint32_t(op), cBytes(request), C.size_t(len(request)),
		cBytes(seed), C.uint64_t(ts), &out, &kind, cBytes(signature))
	defer C.swarmos_buffer_free(&out)
	if err := nativeError(status); err != nil {
		return nil, Receipt{}, err
	}
	result, err := copyResponse(out)
	if err != nil {
		return nil, Receipt{}, err
	}
	return result, Receipt{ReceiptKind(kind), ts, signature}, nil
}

func (h *nativeHandle) RestoreVerified(root string, key []byte, r Receipt) error {
	h.mu.RLock()
	defer h.mu.RUnlock()
	if h.ptr == nil {
		return ErrClosed
	}
	digest, err := restoreDigest(root, key, r)
	if err != nil {
		return err
	}
	return nativeError(C.swarmos_restore_verified(h.ptr, cBytes(digest), cBytes(key), C.uint64_t(r.TimestampMS), cBytes(r.Signature)))
}

type aciState struct{ ptr *C.swarmos_aci }

func openACI(calibration []float64, alpha, gamma float64, observations, errors uint64) (*aciState, error) {
	if C.swarmos_extension_version() != ExtensionVersion {
		return nil, ErrMismatch
	}
	var ptr *C.swarmos_aci
	status := C.swarmos_aci_open((*C.double)(unsafe.Pointer(&calibration[0])), C.size_t(len(calibration)),
		C.double(alpha), C.double(gamma), C.uint64_t(observations), C.uint64_t(errors), &ptr)
	if err := nativeError(status); err != nil {
		return nil, err
	}
	if ptr == nil {
		return nil, ErrInternal
	}
	return &aciState{ptr}, nil
}

func (s *aciState) evaluate(score float64, observe bool) (ACIResult, error) {
	var update C.uint32_t
	if observe {
		update = 1
	}
	var out C.swarmos_aci_result
	if err := nativeError(C.swarmos_aci_evaluate(s.ptr, C.double(score), update, &out)); err != nil {
		return ACIResult{}, err
	}
	d := ACIResult{
		LevelBefore: float64(out.level_before), LevelAfter: float64(out.level_after),
		Observations: uint64(out.observations), Errors: uint64(out.errors),
		Rank: uint64(out.rank), Accepted: out.accepted != 0,
	}
	if out.has_threshold != 0 {
		t := float64(out.threshold)
		d.Threshold = &t
	}
	return d, nil
}

func (s *aciState) close() { C.swarmos_aci_close(s.ptr) }
