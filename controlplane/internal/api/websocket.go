package api

import (
	"bufio"
	"crypto/sha1"
	"encoding/base64"
	"encoding/binary"
	"errors"
	"io"
	"net"
	"net/http"
	"strings"
	"sync"
	"time"
	"unicode/utf8"
)

const (
	wsGUID        = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
	writeTimeout  = 5 * time.Second
	pingFrequency = 20 * time.Second
)

func headerToken(h http.Header, name, token string) bool {
	for _, v := range h.Values(name) {
		for _, part := range strings.Split(v, ",") {
			if strings.EqualFold(strings.TrimSpace(part), token) {
				return true
			}
		}
	}
	return false
}

type stream struct {
	net.Conn
	writeMu sync.Mutex
	closed  bool
}

func (c *stream) frame(op byte, data []byte) error {
	c.writeMu.Lock()
	defer c.writeMu.Unlock()
	if c.closed {
		return net.ErrClosed
	}
	if op == 8 {
		c.closed = true
	}
	var head [10]byte
	n := 2
	head[0] = 0x80 | op
	switch {
	case len(data) <= 125:
		head[1] = byte(len(data))
	case len(data) <= 65535:
		head[1] = 126
		binary.BigEndian.PutUint16(head[2:], uint16(len(data)))
		n = 4
	default:
		head[1] = 127
		binary.BigEndian.PutUint64(head[2:], uint64(len(data)))
		n = 10
	}
	if err := c.SetWriteDeadline(time.Now().Add(writeTimeout)); err != nil {
		return err
	}
	buffers := net.Buffers{head[:n], data}
	_, err := buffers.WriteTo(c.Conn)
	return err
}

func (c *stream) end(code uint16) {
	_ = c.frame(8, []byte{byte(code >> 8), byte(code)})
}

func validClose(payload []byte) bool {
	if len(payload) == 0 {
		return true
	}
	if len(payload) < 2 || !utf8.Valid(payload[2:]) {
		return false
	}
	code := binary.BigEndian.Uint16(payload)
	return code >= 3000 && code < 5000 || code >= 1000 && code <= 1014 && code != 1004 && code != 1005 && code != 1006
}

// Only masked client control frames are allowed. No untrusted length is
// ever used for allocation. Commands belong on authenticated HTTP routes.
func (c *stream) controls(reader *bufio.Reader, done chan<- struct{}) {
	defer close(done)
	var header [6]byte
	var payload [125]byte
	for {
		if c.SetReadDeadline(time.Now().Add(3*pingFrequency)) != nil {
			return
		}
		if _, err := io.ReadFull(reader, header[:2]); err != nil {
			return
		}
		op := header[0] & 0x0f
		size := int(header[1] & 127)
		if header[0]&0xf0 != 0x80 || header[1]&0x80 == 0 || size > 125 {
			c.end(1002)
			return
		}
		if op != 8 && op != 9 && op != 10 {
			c.end(1003)
			return
		}
		if _, err := io.ReadFull(reader, header[2:]); err != nil {
			return
		}
		msg := payload[:size]
		if _, err := io.ReadFull(reader, msg); err != nil {
			return
		}
		for i := range msg {
			msg[i] ^= header[2+i%4]
		}
		switch op {
		case 8:
			if !validClose(msg) {
				c.end(1002)
				return
			}
			_ = c.frame(8, msg)
			return
		case 9:
			if c.frame(10, msg) != nil {
				return
			}
		}
	}
}

func (s *Server) socket(w http.ResponseWriter, r *http.Request, after uint64) {
	key := r.Header.Get("Sec-WebSocket-Key")
	nonce, err := base64.StdEncoding.Strict().DecodeString(key)
	if r.ProtoMajor != 1 || r.ProtoMinor != 1 || r.ContentLength != 0 || len(r.TransferEncoding) > 0 ||
		!headerToken(r.Header, "Connection", "upgrade") || !headerToken(r.Header, "Upgrade", "websocket") ||
		len(r.Header.Values("Sec-WebSocket-Version")) != 1 || r.Header.Get("Sec-WebSocket-Version") != "13" ||
		len(r.Header.Values("Sec-WebSocket-Key")) != 1 || err != nil || len(nonce) != 16 {
		w.Header().Set("Sec-WebSocket-Version", "13")
		deny(w, 400)
		return
	}
	select {
	case s.slots <- struct{}{}:
		defer func() { <-s.slots }()
	default:
		deny(w, 429)
		return
	}
	conn, rw, err := http.NewResponseController(w).Hijack()
	if err != nil {
		if errors.Is(err, http.ErrNotSupported) {
			deny(w, 500)
		}
		return
	}
	defer conn.Close()
	s.mu.Lock()
	if s.closed {
		s.mu.Unlock()
		return
	}
	s.clients[conn] = struct{}{}
	s.mu.Unlock()
	defer func() { s.mu.Lock(); delete(s.clients, conn); s.mu.Unlock() }()
	// RFC 6455 specifies SHA-1 here solely as an upgrade handshake nonce.
	sum := sha1.Sum([]byte(key + wsGUID))
	accept := base64.StdEncoding.EncodeToString(sum[:])
	if conn.SetWriteDeadline(time.Now().Add(writeTimeout)) != nil {
		return
	}
	_, err = rw.WriteString("HTTP/1.1 101 Switching Protocols\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Accept: " + accept + "\r\n\r\n")
	if err != nil || rw.Flush() != nil {
		return
	}
	c := &stream{Conn: conn}
	done := make(chan struct{})
	go c.controls(rw.Reader, done)
	defer func() { conn.Close(); <-done }()
	tick := time.NewTicker(pingFrequency)
	defer tick.Stop()
	for {
		batch, changed, closed := s.since(after, 1)
		if closed {
			return
		}
		if after > batch.Latest {
			after = 0
			continue
		}
		if len(batch.Events) > 0 {
			if after > 0 && after+1 < batch.Oldest {
				c.end(1013)
				return
			}
			if c.frame(1, batch.Events[0]) != nil {
				return
			}
			after = max(after+1, batch.Oldest)
			// Maintain liveness even on continuous output.
			select {
			case <-done:
				return
			case <-r.Context().Done():
				return
			case <-tick.C:
				if c.frame(9, nil) != nil {
					return
				}
			default:
			}
			continue
		}
		select {
		case <-r.Context().Done():
			return
		case <-done:
			return
		case <-changed:
		case <-tick.C:
			if c.frame(9, nil) != nil {
				return
			}
		}
	}
}
