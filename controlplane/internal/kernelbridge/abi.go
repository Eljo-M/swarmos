package kernelbridge

import (
	"bytes"
	"encoding/json"
	"errors"
	"io"
	"math/big"
	"strconv"
	"unicode/utf8"
)

const ABIVersion = 1
const MaxRequest = 16777216

// ConformalRank evaluates ceil((n+1)*(1-alpha)) on the decimal value
// transmitted in JSON. The equivalent integer subtraction avoids rounding
// an integral rank up by one after binary floating-point cancellation.
func ConformalRank(n int, alpha float64) (int, error) {
	if n < 1 || n > 1048576 || !(alpha > 0 && alpha < 1) {
		return 0, ErrInvalid
	}
	a, ok := new(big.Rat).SetString(strconv.FormatFloat(alpha, 'g', -1, 64))
	if !ok {
		return 0, ErrInvalid
	}
	count := big.NewInt(int64(n + 1))
	count.Mul(count, a.Num())
	return n + 1 - int(count.Quo(count, a.Denom()).Int64()), nil
}

type Operation uint32

const (
	IFC Operation = iota + 1
	Claims
	Merge
	Conformal
	Snapshot
	Restore
	Exec
)

var (
	ErrClosed      = errors.New("kernel: handle closed")
	ErrUnsupported = errors.New("kernel: unsupported operation")
	ErrLimit       = errors.New("kernel: size limit")
	ErrMismatch    = errors.New("kernel: ABI mismatch")
	ErrIO          = errors.New("kernel: I/O failure")
	ErrInternal    = errors.New("kernel: internal failure")
)

// Handle mirrors the ownership contract of swarmos_open, swarmos_call and
// swarmos_close. A response belongs to the caller, even after Close.
type Handle interface {
	Call(Operation, []byte) ([]byte, error)
	Close()
}

// Reject duplicate fields (including escaped aliases) before decoding.
// encoding/json otherwise silently keeps the last value.
func ValidateObject(raw []byte) error {
	if len(raw) > MaxRequest {
		return ErrLimit
	}
	raw = bytes.TrimSpace(raw)
	if len(raw) == 0 || raw[0] != '{' || !utf8.Valid(raw) {
		return ErrInvalid
	}
	d := json.NewDecoder(bytes.NewReader(raw))
	d.UseNumber()
	var walk func(int) error
	walk = func(depth int) error {
		if depth > 128 {
			return ErrLimit
		}
		t, err := d.Token()
		if err != nil {
			return ErrInvalid
		}
		delim, ok := t.(json.Delim)
		if !ok {
			return nil
		}
		seen := map[string]bool{}
		for d.More() {
			if delim == '{' {
				key, err := d.Token()
				s, ok := key.(string)
				if err != nil || !ok || seen[s] {
					return ErrInvalid
				}
				seen[s] = true
			}
			if err := walk(depth + 1); err != nil {
				return err
			}
		}
		if _, err := d.Token(); err != nil {
			return ErrInvalid
		}
		return nil
	}
	if err := walk(0); err != nil {
		return err
	}
	if _, err := d.Token(); err != io.EOF {
		return ErrInvalid
	}
	return nil
}

func Invoke(h Handle, op Operation, req, out any) error {
	if h == nil || out == nil {
		return ErrInvalid
	}
	b, err := json.Marshal(req)
	if err != nil {
		return err
	}
	response, err := h.Call(op, b)
	if err != nil {
		return err
	}
	if err := ValidateObject(response); err != nil {
		return err
	}
	dec := json.NewDecoder(bytes.NewReader(response))
	dec.DisallowUnknownFields()
	return dec.Decode(out)
}
