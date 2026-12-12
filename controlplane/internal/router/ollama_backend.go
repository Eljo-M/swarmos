package router

import (
	"bufio"
	"bytes"
	"encoding/json"
	"unicode/utf8"
)

// The native chat protocol emits complete function arguments in each
// message and reports generation counts only on the terminal line.
func (s *chatStream) readLines(scan *bufio.Scanner) error {
	for scan.Scan() {
		line := bytes.TrimSpace(scan.Bytes())
		if len(line) == 0 {
			continue
		}
		var frame struct {
			Error   json.RawMessage
			Message *struct {
				Role    string
				Content string
				Calls   []struct {
					ID       string
					Type     string
					Function ToolCall
				} `json:"tool_calls"`
			}
			Done   *bool
			Reason string `json:"done_reason"`
			In     *int64 `json:"prompt_eval_count"`
			Out    *int64 `json:"eval_count"`
		}
		if !utf8.Valid(line) || json.Unmarshal(line, &frame) != nil || frame.Error != nil || frame.Done == nil ||
			frame.Message == nil || (frame.Message.Role != "" && frame.Message.Role != "assistant") {
			return ErrBackend
		}
		for _, c := range frame.Message.Calls {
			if len(s.result.Calls) >= maxTools || (c.Type != "" && c.Type != "function") {
				return ErrBackend
			}
			c.Function.ID = c.ID
			s.result.Calls = append(s.result.Calls, c.Function)
		}
		if err := s.appendText(frame.Message.Content); err != nil {
			return err
		}
		if *frame.Done {
			if frame.Reason != "" && frame.Reason != "stop" && !(frame.Reason == "length" && len(s.result.Calls) == 0) {
				return ErrBackend
			}
			if frame.In == nil || frame.Out == nil {
				return ErrUsage
			}
			s.result.InputTokens, s.result.OutputTokens = *frame.In, *frame.Out
			return nil
		}
	}
	return ErrBackend
}
