package router

import (
	"bufio"
	"bytes"
	"encoding/json"
	"strings"
	"unicode/utf8"
)

type eventChunk struct {
	Error   json.RawMessage
	Choices []struct {
		Index  int
		Finish string `json:"finish_reason"`
		Delta  struct {
			Role    string
			Content string
			Calls   []struct {
				Index    *int
				ID       string
				Type     string
				Function struct{ Name, Arguments string }
			} `json:"tool_calls"`
		}
	}
	Usage *struct {
		In  *int64 `json:"prompt_tokens"`
		Out *int64 `json:"completion_tokens"`
	}
}

// The event protocol can interleave several calls, splitting an argument
// even inside a JSON string. Keep separate buffers by call index.
type callParts struct{ id, name, args strings.Builder }

func (s *chatStream) readEvents(scan *bufio.Scanner) error {
	var data bytes.Buffer
	var calls [maxTools]callParts
	count := 0
	finish := ""
	usage := false
	for scan.Scan() {
		line := scan.Bytes()
		if !utf8.Valid(line) {
			return ErrBackend
		}
		if len(line) > 0 {
			if value, ok := bytes.CutPrefix(line, []byte("data:")); ok {
				data.Write(bytes.TrimPrefix(value, []byte(" ")))
				data.WriteByte('\n')
			} else if !bytes.HasPrefix(line, []byte(":")) && !bytes.HasPrefix(line, []byte("id:")) &&
				!bytes.HasPrefix(line, []byte("event:")) && !bytes.HasPrefix(line, []byte("retry:")) {
				return ErrBackend
			}
			continue
		}
		if data.Len() == 0 {
			continue
		}
		raw := bytes.TrimSpace(data.Bytes())
		if bytes.Equal(raw, []byte("[DONE]")) {
			if finish == "" || (finish == "tool_calls" && count == 0) || (finish == "length" && count > 0) {
				return ErrBackend
			}
			if !usage {
				return ErrUsage
			}
			for i := range count {
				p := &calls[i]
				s.result.Calls = append(s.result.Calls, ToolCall{ID: p.id.String(), Name: p.name.String(), Arguments: json.RawMessage(p.args.String())})
			}
			return nil
		}
		var f eventChunk
		if json.Unmarshal(raw, &f) != nil || f.Error != nil || len(f.Choices) > 1 || (len(f.Choices) == 0 && f.Usage == nil) {
			return ErrBackend
		}
		data.Reset()
		if len(f.Choices) > 0 {
			c := f.Choices[0]
			if finish != "" || c.Index != 0 || (c.Delta.Role != "" && c.Delta.Role != "assistant") {
				return ErrBackend
			}
			finish = c.Finish
			if finish != "" && finish != "stop" && finish != "tool_calls" && finish != "length" {
				return ErrBackend
			}
			if err := s.appendText(c.Delta.Content); err != nil {
				return err
			}
			for _, d := range c.Delta.Calls {
				if d.Index == nil || *d.Index < 0 || *d.Index >= maxTools || (d.Type != "" && d.Type != "function") {
					return ErrBackend
				}
				p := &calls[*d.Index]
				count = max(count, *d.Index+1)
				p.id.WriteString(d.ID)
				p.name.WriteString(d.Function.Name)
				p.args.WriteString(d.Function.Arguments)
			}
		}
		if f.Usage != nil {
			if finish == "" || usage || f.Usage.In == nil || f.Usage.Out == nil {
				return ErrUsage
			}
			usage = true
			s.result.InputTokens, s.result.OutputTokens = *f.Usage.In, *f.Usage.Out
		}
	}
	return ErrBackend
}
