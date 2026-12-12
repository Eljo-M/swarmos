// Package mcp implements the local JSON-RPC tool gateway.
package mcp

import (
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"math/big"
	"regexp"
	"slices"
	"strconv"
	"strings"
	"sync"
	"unicode/utf8"

	"github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
)

const ProtocolVersion = "2025-11-25"
const maxSessionIDs = 65536

type object map[string]json.RawMessage

// Envelope retains the wire representation of IDs. Re-encoding numbers
// through float64 would alias distinct clients' 64-bit sequence numbers.
type Envelope struct {
	JSONRPC string          `json:"jsonrpc"`
	ID      json.RawMessage `json:"id,omitempty"`
	Method  string          `json:"method,omitempty"`
	Params  json.RawMessage `json:"params,omitempty"`
	Result  json.RawMessage `json:"result,omitempty"`
	Error   *RPCError       `json:"error,omitempty"`
}

type RPCError struct {
	Code    int             `json:"code"`
	Message string          `json:"message"`
	Data    json.RawMessage `json:"data,omitempty"`
}

func (e *RPCError) Error() string { return e.Message }

func invalid() *RPCError     { return &RPCError{Code: -32600, Message: "Invalid Request"} }
func badParams() *RPCError   { return &RPCError{Code: -32602, Message: "Invalid params"} }
func isObject(b []byte) bool { return len(b) > 0 && b[0] == '{' }
func stringField(b []byte) string {
	var s string
	if json.Unmarshal(b, &s) != nil {
		return ""
	}
	return s
}
func only(o object, allowed ...string) bool {
	for key := range o {
		if !slices.Contains(allowed, key) {
			return false
		}
	}
	return true
}

// Numeric IDs use a common canonical key for -0, 0, 0.0 and 0e0.
// Bound both exponent and input size before expanding a decimal number.
func idKey(id []byte) ([32]byte, bool) {
	if len(id) == 0 || len(id) > 4096 {
		return [32]byte{}, false
	}
	if id[0] == '"' {
		return sha256.Sum256([]byte("s" + stringField(id))), true
	}
	if id[0] != '-' && (id[0] < '0' || id[0] > '9') {
		return [32]byte{}, false
	}
	s := string(id)
	if i := strings.IndexAny(s, "eE"); i != -1 {
		exp, err := strconv.Atoi(s[i+1:])
		if err != nil || exp > 4096 || exp < -4096 {
			return [32]byte{}, false
		}
	}
	r, ok := new(big.Rat).SetString(s)
	if !ok || !r.IsInt() {
		return [32]byte{}, false
	}
	return sha256.Sum256([]byte("i" + r.Num().String())), true
}

// Decode validates all four envelopes in the shared MCP contract. The
// gateway never dispatches inbound results or errors as tool requests.
func Decode(raw []byte) (Envelope, *RPCError) {
	var msg Envelope
	if len(raw) > kernelbridge.MaxRequest {
		return msg, invalid()
	}
	if !utf8.Valid(raw) || !json.Valid(raw) {
		return msg, &RPCError{Code: -32700, Message: "Parse error"}
	}
	if kernelbridge.ValidateObject(raw) != nil {
		return msg, invalid()
	}
	var obj object
	if json.Unmarshal(raw, &obj) != nil || stringField(obj["jsonrpc"]) != "2.0" {
		return msg, invalid()
	}
	msg.JSONRPC = "2.0"
	if id, exists := obj["id"]; exists {
		if _, ok := idKey(id); !ok {
			return msg, invalid()
		}
		msg.ID = id
	}
	switch {
	case obj["method"] != nil:
		method := stringField(obj["method"])
		if !only(obj, "jsonrpc", "id", "method", "params") || method == "" || utf8.RuneCountInString(method) > 512 || strings.HasPrefix(method, "rpc.") {
			return msg, invalid()
		}
		msg.Method = method
		if params, ok := obj["params"]; ok {
			if !isObject(params) {
				return msg, badParams()
			}
			msg.Params = params
		}
	case obj["result"] != nil:
		if msg.ID == nil || !only(obj, "jsonrpc", "id", "result") || !isObject(obj["result"]) {
			return msg, invalid()
		}
		msg.Result = obj["result"]
	case obj["error"] != nil:
		var fields object
		if !only(obj, "jsonrpc", "id", "error") || json.Unmarshal(obj["error"], &fields) != nil || !only(fields, "code", "message", "data") || !bytes.HasPrefix(fields["message"], []byte{'"'}) || len(fields["code"]) == 0 || bytes.Equal(fields["code"], []byte("null")) {
			return msg, invalid()
		}
		var e RPCError
		if json.Unmarshal(obj["error"], &e) != nil {
			return msg, invalid()
		}
		msg.Error = &e
	default:
		return msg, invalid()
	}
	return msg, nil
}

// Policy is provided by the host. The request cannot supply its own
// authority, grant, or trust label.
type Policy interface {
	Check(operation, resource string, input kernelbridge.Label) error
}

// Tool.Validate enforces InputSchema plus domain-specific constraints before
// Run is invoked. Run must honor cancellation and return its output label.
type Tool struct {
	Name        string                                                                                         `json:"name"`
	Description string                                                                                         `json:"description,omitempty"`
	InputSchema json.RawMessage                                                                                `json:"inputSchema"`
	Validate    func(json.RawMessage) error                                                                    `json:"-"`
	Run         func(context.Context, json.RawMessage, kernelbridge.Label) (string, kernelbridge.Label, error) `json:"-"`
}

type gateway struct {
	policy  Policy
	input   kernelbridge.Label
	tools   map[string]Tool
	ordered []string
}

// Session owns the initialization and request replay state of one peer.
// Calls may overlap. Notifications never consume an ID.
type Session struct {
	gateway     *gateway
	mu          sync.Mutex
	initialized bool
	ready       bool
	used        map[[32]byte]struct{}
	running     map[[32]byte]context.CancelFunc
}

var toolPattern = regexp.MustCompile("^[a-zA-Z0-9._-]{1,128}$")

// NewFactory freezes the catalog once. Each transport connection must use
// a fresh session. The factory label is chosen by the authenticated host.
func NewFactory(policy Policy, input kernelbridge.Label, tools ...Tool) (func() *Session, error) {
	if !input.Valid() || (len(tools) != 0 && policy == nil) {
		return nil, errors.New("mcp: missing policy or invalid label")
	}
	g := &gateway{policy: policy, input: input, tools: make(map[string]Tool)}
	for _, t := range tools {
		var schema object
		if !toolPattern.MatchString(t.Name) || !utf8.ValidString(t.Description) || t.Validate == nil || t.Run == nil || kernelbridge.ValidateObject(t.InputSchema) != nil || json.Unmarshal(t.InputSchema, &schema) != nil || stringField(schema["type"]) != "object" {
			return nil, errors.New("mcp: invalid tool definition")
		}
		if _, exists := g.tools[t.Name]; exists {
			return nil, errors.New("mcp: duplicate tool")
		}
		t.InputSchema = bytes.Clone(t.InputSchema)
		g.tools[t.Name] = t
		g.ordered = append(g.ordered, t.Name)
	}
	slices.Sort(g.ordered)
	return func() *Session {
		return &Session{gateway: g, used: make(map[[32]byte]struct{}), running: make(map[[32]byte]context.CancelFunc)}
	}, nil
}

func reply(id json.RawMessage, result any, failure *RPCError) []byte {
	e := Envelope{JSONRPC: "2.0", ID: id, Error: failure}
	if failure == nil {
		encoded, err := json.Marshal(result)
		if err != nil || !isObject(encoded) || len(encoded) > kernelbridge.MaxRequest {
			e.Error = &RPCError{Code: -32603, Message: "Internal error"}
		} else {
			e.Result = encoded
		}
	}
	b, err := json.Marshal(e)
	if err != nil || len(b) > kernelbridge.MaxRequest {
		return []byte(`{"jsonrpc":"2.0","error":{"code":-32603,"message":"Internal error"}}`)
	}
	return b
}

func (s *Session) notify(method string, params object) {
	s.mu.Lock()
	defer s.mu.Unlock()
	switch method {
	case "notifications/initialized":
		if s.initialized {
			s.ready = true
		}
	case "notifications/cancelled":
		if key, valid := idKey(params["requestId"]); valid {
			if stop := s.running[key]; stop != nil {
				stop()
			}
		}
	}
}

// Handle returns exactly one JSON object for a request. Notifications
// and responses produce no wire output. A tool panic remains session-local.
func (s *Session) Handle(ctx context.Context, raw []byte) (output []byte) {
	msg, err := Decode(raw)
	if err != nil {
		if msg.Method != "" && msg.ID == nil {
			return nil
		}
		return reply(msg.ID, nil, err)
	}
	if msg.Method == "" {
		return nil
	}
	var params object
	if msg.Params != nil {
		if json.Unmarshal(msg.Params, &params) != nil {
			return reply(msg.ID, nil, badParams())
		}
	}
	if msg.ID == nil {
		s.notify(msg.Method, params)
		return nil
	}
	key, _ := idKey(msg.ID)
	s.mu.Lock()
	if _, seen := s.used[key]; seen {
		s.mu.Unlock()
		return reply(msg.ID, nil, invalid())
	}
	if len(s.used) >= maxSessionIDs {
		s.mu.Unlock()
		return reply(msg.ID, nil, &RPCError{Code: -32001, Message: "Session request limit reached"})
	}
	s.used[key] = struct{}{}
	ready := s.ready
	if msg.Method == "initialize" {
		var client object
		valid := !s.initialized && stringField(params["protocolVersion"]) != "" && isObject(params["capabilities"]) && json.Unmarshal(params["clientInfo"], &client) == nil && stringField(client["name"]) != "" && stringField(client["version"]) != ""
		if valid {
			s.initialized = true
		}
		s.mu.Unlock()
		if !valid {
			return reply(msg.ID, nil, badParams())
		}
		return reply(msg.ID, map[string]any{"protocolVersion": ProtocolVersion, "capabilities": map[string]any{"tools": map[string]bool{"listChanged": false}}, "serverInfo": map[string]string{"name": "swarmos", "version": "1.0.0"}}, nil)
	}
	ctx, cancel := context.WithCancel(ctx)
	s.running[key] = cancel
	s.mu.Unlock()
	defer func() {
		cancel()
		s.mu.Lock()
		delete(s.running, key)
		s.mu.Unlock()
		if recover() != nil {
			output = reply(msg.ID, nil, &RPCError{Code: -32603, Message: "Internal error"})
		}
	}()
	if msg.Method == "ping" {
		return reply(msg.ID, struct{}{}, nil)
	}
	if !ready {
		return reply(msg.ID, nil, &RPCError{Code: -32002, Message: "Session not initialized"})
	}
	if ctx.Err() != nil {
		return reply(msg.ID, nil, &RPCError{Code: -32800, Message: "Request cancelled"})
	}
	switch msg.Method {
	case "tools/list":
		if !only(params, "_meta") {
			return reply(msg.ID, nil, badParams())
		}
		list := make([]Tool, 0, len(s.gateway.ordered))
		for _, name := range s.gateway.ordered {
			if s.gateway.policy.Check("invoke", name, s.gateway.input) == nil {
				list = append(list, s.gateway.tools[name])
			}
		}
		return reply(msg.ID, map[string]any{"tools": list}, nil)
	case "tools/call":
		return s.gateway.invoke(ctx, msg.ID, params)
	default:
		return reply(msg.ID, nil, &RPCError{Code: -32601, Message: "Method not found"})
	}
}

func (g *gateway) invoke(ctx context.Context, id json.RawMessage, params object) []byte {
	tool, exists := g.tools[stringField(params["name"])]
	if !exists || !only(params, "name", "arguments", "_meta") {
		return reply(id, nil, badParams())
	}
	args := params["arguments"]
	if args == nil {
		args = json.RawMessage("{}")
	}
	if !isObject(args) {
		return reply(id, nil, badParams())
	}
	denied := &RPCError{Code: -32003, Message: "Policy denied"}
	if g.policy.Check("invoke", tool.Name, g.input) != nil {
		return reply(id, nil, denied)
	}
	if tool.Validate(bytes.Clone(args)) != nil {
		return reply(id, nil, badParams())
	}
	cancelled := &RPCError{Code: -32800, Message: "Request cancelled"}
	if ctx.Err() != nil {
		return reply(id, nil, cancelled)
	}
	text, label, err := tool.Run(ctx, args, g.input)
	if ctx.Err() != nil {
		return reply(id, nil, cancelled)
	}
	if err != nil {
		// Internal errors can contain paths, input fragments and credentials.
		return reply(id, map[string]any{"isError": true, "content": []map[string]string{{"type": "text", "text": "Tool execution failed"}}}, nil)
	}
	combined, err := g.input.Join(label)
	if err != nil || g.policy.Check("return", tool.Name, combined) != nil {
		return reply(id, nil, denied)
	}
	if !utf8.ValidString(text) || len(text) > kernelbridge.MaxRequest {
		return reply(id, nil, &RPCError{Code: -32603, Message: "Invalid tool result"})
	}
	return reply(id, map[string]any{"content": []map[string]string{{"type": "text", "text": text}}, "_meta": map[string]any{"swarmos/label": combined}}, nil)
}
