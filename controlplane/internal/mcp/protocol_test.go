package mcp

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

func TestProtocolWireContract(t *testing.T) {
	for _, s := range []string{
		`{"jsonrpc":"2.0","id":0,"method":"tools/list","params":{}}`,
		`{"jsonrpc":"2.0","method":"notifications/initialized"}`,
		`{"jsonrpc":"2.0","id":0,"result":{"tools":[]}}`,
		`{"jsonrpc":"2.0","id":"abc","error":{"code":-32601,"message":"Method not found"}}`,
		`{"jsonrpc":"2.0","error":{"code":-32700,"message":"Parse error"}}`,
	} {
		msg, err := Decode([]byte(s))
		if err != nil {
			t.Fatalf("%s: %v", s, err)
		}
		raw, e := json.Marshal(msg)
		if e != nil || string(raw) != s {
			t.Fatalf("%s: %s %v", s, raw, e)
		}
	}
	for _, s := range []string{
		`{"jsonrpc":"2.0","id":null,"method":"tools/list","params":{}}`,
		`{"jsonrpc":"2.0","id":0.5,"method":"tools/list","params":{}}`,
		`{"jsonrpc":"2.0","id":0,"method":"tools/list","params":[]}`,
		`{"jsonrpc":"1.0","id":0,"method":"tools/list","params":{}}`,
		`{"jsonrpc":"2.0","method":"rpc.test"}`,
		`{"jsonrpc":"2.0","id":"abc","error":{"code":"-32601","message":"Method not found"}}`,
		`{"jsonrpc":"2.0","id":0,"result":{"tools":[]},"error":{"code":-32601,"message":"Method not found"}}`,
		`{"jsonrpc":"2.0","id":0,"result":null}`,
		`{"jsonrpc":"2.0","id":0,"method":"ping","ID":1}`,
		`{"jsonrpc":"2.0","id":0,"method":"ping","params":{"a":1,"\u0061":2}}`,
		`{"jsonrpc":"2.0","id":0,"id":1,"method":"ping"}`,
		`{"jsonrpc":"2.0","id":1e999999999,"method":"ping"}`,
		`{"jsonrpc":"2.0","id":1,"method":"ping"} {}`,
		`{"jsonrpc":"2.0","error":{"code":null,"message":""}}`,
		`{"jsonrpc":"2.0","error":{"code":-1,"message":null}}`,
		`{"jsonrpc":"2.0","result":{}}`,
		`[]`,
	} {
		if msg, err := Decode([]byte(s)); err == nil {
			t.Fatalf("accepted %s as %+v", s, msg)
		}
	}
}

var protocolLabel = kb.Label{Principal: "guest", Integrity: kb.Untrusted, Confidentiality: kb.Public}

type protocolPolicy func(string, string, kb.Label) error

func (p protocolPolicy) Check(op, key string, l kb.Label) error { return p(op, key, l) }
func protocolSession(t *testing.T, p Policy, tools ...Tool) *Session {
	t.Helper()
	f, err := NewFactory(p, protocolLabel, tools...)
	if err != nil {
		t.Fatal(err)
	}
	return f()
}
func protocolReply(t *testing.T, s *Session, req string, code int) Envelope {
	t.Helper()
	raw := s.Handle(context.Background(), []byte(req))
	msg, err := Decode(raw)
	if err != nil {
		t.Fatalf("bad envelope %q: %v", raw, err)
	}
	if code == 0 {
		if msg.Error != nil || msg.Result == nil {
			t.Fatalf("expected success for %s, got %s", req, raw)
		}
	} else if msg.Error == nil || msg.Error.Code != code {
		t.Fatalf("expected %d for %s, got %s", code, req, raw)
	}
	return msg
}

const protocolInit = `{"jsonrpc":"2.0","method":"initialize","id":"init","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"local","version":"1"}}}`
const protocolReady = `{"jsonrpc":"2.0","method":"notifications/initialized"}`

func readyProtocol(t *testing.T, s *Session) {
	t.Helper()
	msg := protocolReply(t, s, protocolInit, 0)
	if !bytes.Contains(msg.Result, []byte(ProtocolVersion)) {
		t.Fatal("lost version")
	}
	if got := s.Handle(context.Background(), []byte(protocolReady)); got != nil {
		t.Fatalf("notification produced %s", got)
	}
}

func TestProtocolLifecycleAndReplay(t *testing.T) {
	s := protocolSession(t, nil)
	protocolReply(t, s, "{", -32700)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":1,"method":"tools/list"}`, -32002)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":2,"method":"initialize","params":{}}`, -32602)
	readyProtocol(t, s)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":1,"method":"tools/list"}`, -32600)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":"1","method":"tools/list"}`, 0)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":"\u0031","method":"tools/list"}`, -32600)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":1.0,"method":"ping"}`, -32600)
	protocolReply(t, s, `{"jsonrpc":"2.0","id":3,"method":"unknown"}`, -32601)
	for _, id := range []string{"9007199254740992", "9007199254740993", "-999999999999999999999999999999"} {
		msg := protocolReply(t, s, `{"jsonrpc":"2.0","method":"ping","id":`+id+`}`, 0)
		if string(msg.ID) != id {
			t.Fatalf("ID changed from %s to %s", id, msg.ID)
		}
	}
}

func protocolCall(id int, name string) string {
	return fmt.Sprintf(`{"jsonrpc":"2.0","method":"tools/call","id":%d,"params":{"name":%q,"arguments":{}}}`, id, name)
}
func protocolTool() Tool {
	return Tool{
		Name: "echo", InputSchema: json.RawMessage(`{"type":"object","additionalProperties":false}`),
		Validate: func(b json.RawMessage) error {
			var args object
			if json.Unmarshal(b, &args) != nil || len(args) != 0 {
				return errors.New("invalid arguments")
			}
			return nil
		},
		Run: func(ctx context.Context, b json.RawMessage, label kb.Label) (string, kb.Label, error) {
			return "done", label, nil
		},
	}
}

func TestProtocolIFC(t *testing.T) {
	allowed := protocolTool()
	denied := protocolTool()
	denied.Name = "forbidden"
	denied.Run = func(context.Context, json.RawMessage, kb.Label) (string, kb.Label, error) {
		t.Fatal("called denied tool")
		return "", kb.Label{}, nil
	}
	secret := protocolTool()
	secret.Name = "secret"
	secret.Run = func(_ context.Context, _ json.RawMessage, label kb.Label) (string, kb.Label, error) {
		label.Confidentiality = kb.Secret
		return "classified", label, nil
	}
	cross := protocolTool()
	cross.Name = "cross"
	cross.Run = func(_ context.Context, _ json.RawMessage, label kb.Label) (string, kb.Label, error) {
		label.Principal = "other"
		return "classified", label, nil
	}
	policy := protocolPolicy(func(op, name string, l kb.Label) error {
		if name == "forbidden" || l != protocolLabel {
			return kb.ErrDenied
		}
		if op != "invoke" && op != "return" {
			return kb.ErrDenied
		}
		return nil
	})
	allowed.Run = func(_ context.Context, _ json.RawMessage, label kb.Label) (string, kb.Label, error) {
		if label != protocolLabel {
			t.Fatal("client changed taint")
		}
		label.Integrity = kb.Trusted
		return "done", label, nil
	}
	s := protocolSession(t, policy, denied, allowed, secret, cross)
	allowed.InputSchema[0] = '!'
	readyProtocol(t, s)
	list := protocolReply(t, s, `{"jsonrpc":"2.0","method":"tools/list","id":0}`, 0)
	if bytes.Contains(list.Result, []byte("forbidden")) || !bytes.Contains(list.Result, []byte("echo")) {
		t.Fatal(string(list.Result))
	}
	msg := protocolReply(t, s, protocolCall(1, "echo"), 0)
	if !bytes.Contains(msg.Result, []byte(`"integrity":"untrusted"`)) {
		t.Fatalf("taint lost: %s", msg.Result)
	}
	protocolReply(t, s, protocolCall(2, "forbidden"), -32003)
	protocolReply(t, s, protocolCall(3, "secret"), -32003)
	protocolReply(t, s, protocolCall(4, "cross"), -32003)
	protocolReply(t, s, strings.Replace(protocolCall(5, "echo"), `"arguments":{}`, `"arguments":{"principal":"admin"}`, 1), -32602)
	protocolReply(t, s, protocolCall(6, "unknown"), -32602)
}

func TestProtocolCancellationAndDuplicateRace(t *testing.T) {
	started := make(chan struct{})
	var calls atomic.Int32
	tool := protocolTool()
	tool.Run = func(ctx context.Context, _ json.RawMessage, l kb.Label) (string, kb.Label, error) {
		if calls.Add(1) == 1 {
			close(started)
		}
		<-ctx.Done()
		return "", l, ctx.Err()
	}
	s := protocolSession(t, protocolPolicy(func(string, string, kb.Label) error { return nil }), tool)
	readyProtocol(t, s)
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
	defer cancel()
	var wg sync.WaitGroup
	response := make(chan []byte, 10)
	for range 10 {
		wg.Add(1)
		go func() { defer wg.Done(); response <- s.Handle(ctx, []byte(protocolCall(7, "echo"))) }()
	}
	select {
	case <-started:
	case <-ctx.Done():
		t.Fatal("call did not start")
	}
	if got := s.Handle(ctx, []byte(`{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":7}}`)); got != nil {
		t.Fatal("cancellation produced output")
	}
	wg.Wait()
	close(response)
	counts := map[int]int{}
	for raw := range response {
		msg, err := Decode(raw)
		if err != nil || msg.Error == nil {
			t.Fatalf("expected cancellation or duplicate: %s", raw)
		}
		counts[msg.Error.Code]++
	}
	if counts[-32600] != 9 || counts[-32800] != 1 || calls.Load() != 1 || ctx.Err() != nil {
		t.Fatalf("unexpected counts %v, calls=%d", counts, calls.Load())
	}
}

func TestProtocolCatalogAndFailureIsolation(t *testing.T) {
	p := protocolPolicy(func(string, string, kb.Label) error { return nil })
	tool := protocolTool()
	if _, err := NewFactory(nil, protocolLabel, tool); err == nil {
		t.Fatal("missing policy")
	}
	if _, err := NewFactory(p, protocolLabel, tool, tool); err == nil {
		t.Fatal("duplicate tool")
	}
	tool.Run = func(context.Context, json.RawMessage, kb.Label) (string, kb.Label, error) { panic("secret") }
	s := protocolSession(t, p, tool)
	readyProtocol(t, s)
	msg := protocolReply(t, s, protocolCall(1, "echo"), -32603)
	if strings.Contains(msg.Error.Message, "secret") {
		t.Fatal("panic was exposed")
	}
	protocolReply(t, s, `{"jsonrpc":"2.0","id":2,"method":"ping"}`, 0)
	tool.Run = func(context.Context, json.RawMessage, kb.Label) (string, kb.Label, error) {
		return "secret", kb.Label{}, errors.New("secret")
	}
	s = protocolSession(t, p, tool)
	readyProtocol(t, s)
	msg = protocolReply(t, s, protocolCall(1, "echo"), 0)
	if bytes.Contains(msg.Result, []byte("secret")) || !bytes.Contains(msg.Result, []byte(`"isError":true`)) {
		t.Fatalf("bad failure %s", msg.Result)
	}
}
