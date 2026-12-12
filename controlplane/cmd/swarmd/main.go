// Command swarmd serves a local observatory, a control API and a bounded tool gateway.
package main

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"crypto/subtle"
	"encoding/hex"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	"github.com/Eljo-M/swarmos/controlplane/internal/api"
	kb "github.com/Eljo-M/swarmos/controlplane/internal/kernelbridge"
	"github.com/Eljo-M/swarmos/controlplane/internal/mcp"
	"github.com/Eljo-M/swarmos/controlplane/internal/router/showcase"
	"github.com/Eljo-M/swarmos/controlplane/internal/workflow"
)

type options struct {
	desktopMode                  bool
	companion                    string
	listen, workspace, web, unix string
	scenario, demo, stdio        bool
}

func parse(args []string, stderr io.Writer) (options, error) {
	var o options
	f := flag.NewFlagSet("swarmd", flag.ContinueOnError)
	f.SetOutput(stderr)
	f.Usage = func() {
		fmt.Fprintln(stderr, "Usage: swarmd [flags]")
		fmt.Fprintln(stderr, "Set SWARMOS_TOKEN to 32-512 printable non-space ASCII characters to enable HTTP controls and /mcp.")
		f.PrintDefaults()
	}
	f.StringVar(&o.listen, "listen", "127.0.0.1:8787", "numeric loopback address and port, with 0 for a free port")
	f.StringVar(&o.workspace, "workspace", "", "dedicated kernel workspace directory (temporary by default)")
	f.StringVar(&o.web, "web", "", "serve this single HTML file at /")
	f.BoolVar(&o.scenario, "scenario", false, "run the synthetic contradiction scenario once at startup")
	f.BoolVar(&o.demo, "demo", false, "run the signed native demonstration in a fresh temporary workspace")
	f.BoolVar(&o.desktopMode, "desktop", false, "enable local model selection and private swarm jobs")
	f.StringVar(&o.companion, "native-bridge", "", "explicitly launch a trusted Windows desktop companion with -desktop")
	f.BoolVar(&o.stdio, "stdio", false, "serve only the tool gateway on standard input/output")
	f.StringVar(&o.unix, "unix", "", "serve only the tool gateway on this private Unix socket")
	if err := f.Parse(args); err != nil {
		return o, err
	}
	if f.NArg() != 0 || o.stdio && o.unix != "" || (o.stdio || o.unix != "") && (o.web != "" || o.scenario) {
		return o, errors.New("unexpected arguments or incompatible transport options")
	}
	if o.demo && (o.workspace != "" || o.scenario || o.stdio || o.unix != "") {
		return o, errors.New("-demo requires temporary storage and a dedicated HTTP scenario")
	}
	if o.companion != "" && !o.desktopMode || o.desktopMode && (o.stdio || o.unix != "" || o.web == "") {
		return o, errors.New("native bridge requires -desktop and desktop mode requires -web over HTTP")
	}
	addr, err := netip.ParseAddrPort(o.listen)
	if err != nil || !addr.Addr().IsLoopback() || addr.Addr().Zone() != "" {
		return o, errors.New("listen address must be a numeric loopback address and port")
	}
	o.listen = addr.String()
	return o, nil
}

const schema = `{"type":"object","additionalProperties":false,"required":["alpha","calibration","score"],"properties":{"alpha":{"type":"number","exclusiveMinimum":0,"exclusiveMaximum":1},"calibration":{"type":"array","minItems":1,"maxItems":1048576,"items":{"type":"number","minimum":0,"maximum":1}},"score":{"type":"number","minimum":0,"maximum":1}}}`

func validateGate(args json.RawMessage) error {
	var fields map[string]json.RawMessage
	if kb.ValidateObject(args) != nil || json.Unmarshal(args, &fields) != nil || len(fields) != 3 {
		return kb.ErrInvalid
	}
	var alpha, score *float64
	var calibration []*float64
	if json.Unmarshal(fields["alpha"], &alpha) != nil || alpha == nil || *alpha <= 0 || *alpha >= 1 ||
		json.Unmarshal(fields["score"], &score) != nil || score == nil || *score < 0 || *score > 1 ||
		json.Unmarshal(fields["calibration"], &calibration) != nil || len(calibration) == 0 || len(calibration) > 1048576 {
		return kb.ErrInvalid
	}
	for _, x := range calibration {
		if x == nil || *x < 0 || *x > 1 {
			return kb.ErrInvalid
		}
	}
	return nil
}

// The gateway exposes a single pure operation with no caller-selected
// principal, workspace, executable or destination. Results keep the input label.
func gateway(h kb.Handle) (func() *mcp.Session, error) {
	const tool = "conformal_gate"
	label := kb.Label{Principal: "local", Integrity: kb.Untrusted, Confidentiality: kb.Internal}
	grants := []kb.Grant{}
	for _, op := range []string{"invoke", "return"} {
		grants = append(grants, kb.Grant{Principal: label.Principal, Operation: op, Resource: tool, Clearance: label.Confidentiality, AllowUntrusted: true})
	}
	policy, err := kb.New(grants)
	if err != nil {
		return nil, err
	}
	return mcp.NewFactory(policy, label, mcp.Tool{
		Name: tool, Description: "Apply a strict upper-tail split-conformal decision to a support score.",
		InputSchema: json.RawMessage(schema), Validate: validateGate,
		Run: func(ctx context.Context, args json.RawMessage, input kb.Label) (string, kb.Label, error) {
			if err := ctx.Err(); err != nil {
				return "", input, err
			}
			raw, err := h.Call(kb.Conformal, args)
			return string(raw), input, err
		},
	})
}

func authorized(token string, next http.Handler) http.Handler {
	expected := sha256.Sum256([]byte("Bearer " + token))
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		got := sha256.Sum256([]byte(r.Header.Get("Authorization")))
		if len(r.Header.Values("Authorization")) != 1 || subtle.ConstantTimeCompare(expected[:], got[:]) != 1 {
			w.Header().Set("WWW-Authenticate", "Bearer")
			http.Error(w, "Unauthorized", http.StatusUnauthorized)
			return
		}
		next.ServeHTTP(w, r)
	})
}

func routes(server *api.Server, factory func() *mcp.Session, token, web string) (http.Handler, error) {
	mux := http.NewServeMux()
	mux.Handle("/api/", server)
	if token != "" {
		mux.Handle("/mcp", authorized(token, mcp.NewHTTPHandler(factory)))
	}
	if web != "" {
		f, err := os.Open(web)
		if err != nil {
			return nil, err
		}
		defer f.Close()
		info, err := f.Stat()
		if err != nil {
			return nil, err
		}
		const limit = 8 << 20
		if !info.Mode().IsRegular() || info.Size() > limit {
			return nil, errors.New("web page must be a regular file up to 8 MiB")
		}
		page, err := io.ReadAll(io.LimitReader(f, limit+1))
		if err != nil {
			return nil, err
		}
		if len(page) == 0 || len(page) > limit {
			return nil, errors.New("invalid web page size")
		}
		mux.HandleFunc("GET /{$}", func(w http.ResponseWriter, r *http.Request) {
			// Only this origin may receive telemetry. Some browsers need
			// an explicit WebSocket source in addition to 'self'.
			authority := r.Host
			if authority == "localhost" || net.ParseIP(authority).To4() != nil || authority == "[::1]" {
				authority += ":80"
			}
			host, _, err := net.SplitHostPort(authority)
			if err != nil || (host != "localhost" && !net.ParseIP(host).IsLoopback()) {
				http.Error(w, "Forbidden", http.StatusForbidden)
				return
			}
			ws := ""
			local, ok := r.Context().Value(http.LocalAddrContextKey).(*net.TCPAddr)
			if !ok || net.JoinHostPort(host, fmt.Sprint(local.Port)) != authority {
				http.Error(w, "Forbidden", http.StatusForbidden)
				return
			}
			if host == "localhost" || net.ParseIP(host).To4() != nil {
				ws = " ws://" + r.Host
			}
			w.Header().Set("Content-Type", "text/html; charset=utf-8")
			w.Header().Set("Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'"+ws+"; img-src data:; frame-ancestors 'none'; base-uri 'none'; form-action 'none'")
			w.Header().Set("X-Content-Type-Options", "nosniff")
			w.Header().Set("Cache-Control", "no-store")
			_, _ = w.Write(page)
		})
	}
	return mux, nil
}

func serve(ctx context.Context, ln net.Listener, handler http.Handler) error {
	server := &http.Server{
		Handler: handler, ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 15 * time.Second,
		WriteTimeout: 70 * time.Second, IdleTimeout: 60 * time.Second, MaxHeaderBytes: 32 << 10,
		BaseContext: func(net.Listener) context.Context { return ctx },
	}
	done := make(chan error, 1)
	go func() { done <- server.Serve(ln) }()
	select {
	case err := <-done:
		_ = server.Close()
		return err
	case <-ctx.Done():
		deadline, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		if err := server.Shutdown(deadline); err != nil {
			_ = server.Close()
			return err
		}
		if err := <-done; !errors.Is(err, http.ErrServerClosed) {
			return err
		}
		return nil
	}
}

func run(ctx context.Context, o options, token string, in io.Reader, out, stderr io.Writer) error {
	if o.workspace == "" {
		dir, err := os.MkdirTemp("", "swarmd-")
		if err != nil {
			return err
		}
		defer os.RemoveAll(dir)
		// Keep the kernel's sibling snapshot store inside the temporary
		// parent so shutdown also retires any workspace data it contains.
		o.workspace = filepath.Join(dir, "workspace")
		if err := os.Mkdir(o.workspace, 0700); err != nil {
			return err
		}
	} else if err := os.MkdirAll(o.workspace, 0700); err != nil {
		return err
	}
	h, err := kb.Open(o.workspace)
	if err != nil {
		return err
	}
	defer h.Close()
	factory, err := gateway(h)
	if err != nil {
		return err
	}
	if o.stdio {
		return mcp.ServeStdio(ctx, in, out, factory)
	}
	if o.unix != "" {
		return mcp.ServeUnix(ctx, o.unix, factory)
	}

	// With no configured credential, keep telemetry readable but do not
	// disclose a usable control credential to any client or console.
	secret := token
	if secret == "" {
		var b [32]byte
		if _, err := rand.Read(b[:]); err != nil {
			return err
		}
		secret = hex.EncodeToString(b[:])
	}
	events, err := api.New(h, secret)
	if err != nil {
		return err
	}
	defer events.Close()
	handler, err := routes(events, factory, token, o.web)
	if err != nil {
		return err
	}
	ln, err := net.Listen("tcp", o.listen)
	if err != nil {
		return err
	}
	defer ln.Close()
	if o.demo || o.desktopMode {
		access := token
		if access == "" {
			var nonce [16]byte
			if _, err := rand.Read(nonce[:]); err != nil {
				return err
			}
			access = hex.EncodeToString(nonce[:])
			fmt.Fprintf(stderr, "Private desktop code (enter locally, do not share): %s\n", access)
		}
		var cleanup func()
		handler, cleanup, err = desktop(ctx, access, o.companion, events.Publish, handler)
		if err != nil {
			return err
		}
		defer cleanup()
	}
	if o.demo {
		if err := showcase.Run(ctx, h, o.workspace, events.Publish, stderr); err != nil {
			return fmt.Errorf("demo: %w", err)
		}
	}
	if o.scenario {
		if _, err := workflow.Scenario(ctx, h, events.Publish); err != nil {
			return fmt.Errorf("scenario: %w", err)
		}
	}
	fmt.Fprintf(stderr, "swarmd listening at http://%s/ (controls enabled: %t)\n", ln.Addr(), token != "")
	return serve(ctx, ln, handler)
}

func main() {
	o, err := parse(os.Args[1:], os.Stderr)
	if errors.Is(err, flag.ErrHelp) {
		return
	}
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(2)
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	if o.desktopMode && os.Getenv("SWARMOS_DESKTOP_STDIN") == "1" {
		go func() {
			_, _ = io.Copy(io.Discard, os.Stdin)
			stop()
		}()
	}
	err = run(ctx, o, os.Getenv("SWARMOS_TOKEN"), os.Stdin, os.Stdout, os.Stderr)
	stop()
	if err != nil && !errors.Is(err, context.Canceled) {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
