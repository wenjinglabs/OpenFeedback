// OpenFeedback serves the public forms and the private inbox from one binary.
package main

import (
	"context"
	"crypto/rand"
	"crypto/sha256"
	"database/sql"
	"embed"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"log"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"os"
	"os/signal"
	"path/filepath"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	_ "modernc.org/sqlite"
)

//go:embed web/index.html web/*.js web/style.css web/logo.svg
var assets embed.FS

type server struct {
	db                   *sql.DB
	key                  [32]byte
	sessions             map[[32]byte]time.Time
	limits               map[string]bucket
	mu                   sync.Mutex
	origin, hook, secret string
	uploads              chan struct{}
	uploadBudget         int64
	proxy                netip.Prefix
	notifications        *notificationService
	pauseNotifications   bool
}

func env(k, fallback string) string {
	if v := os.Getenv("OF_" + k); v != "" {
		return v
	}
	return fallback
}

func adminKey(dir string) (string, error) {
	if key := strings.TrimSpace(os.Getenv("OF_ADMIN_TOKEN")); key != "" {
		return key, nil
	}
	name := filepath.Join(dir, "admin-token")
	data, err := os.ReadFile(name)
	if !os.IsNotExist(err) {
		return strings.TrimSpace(string(data)), err
	}
	f, err := os.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
	if err != nil {
		return "", err
	}
	key := rand.Text() + rand.Text()
	_, err = fmt.Fprintln(f, key)
	if err != nil {
		f.Close()
		return "", err
	}
	return key, f.Close()
}

func main() {
	dir := env("DATA", "data")
	if err := os.MkdirAll(dir, 0700); err != nil {
		log.Fatal(err)
	}
	key, err := adminKey(dir)
	if err != nil {
		log.Fatal(err)
	}
	if len(key) < 24 {
		log.Fatal("Use a random OF_ADMIN_TOKEN of at least 24 characters")
	}
	s, err := openServer(filepath.Join(dir, "feedback.db"), key)
	if err != nil {
		log.Fatal(err)
	}
	defer s.db.Close()
	s.origin = strings.TrimRight(os.Getenv("OF_PUBLIC_URL"), "/")
	if s.origin != "" {
		u, err := url.Parse(s.origin)
		if err != nil || u.Host == "" || u.User != nil || u.Path != "" || u.RawQuery != "" || u.Fragment != "" || (u.Scheme != "https" && u.Scheme != "http") {
			log.Fatal("OF_PUBLIC_URL must be an HTTP(S) origin")
		}
	}
	if proxy := os.Getenv("OF_TRUSTED_PROXY"); proxy != "" {
		s.proxy, err = netip.ParsePrefix(proxy)
		if err != nil {
			log.Fatal("OF_TRUSTED_PROXY must be a CIDR")
		}
	}
	budget, err := strconv.ParseInt(env("UPLOAD_BUDGET_MB", "1024"), 10, 32)
	if err != nil || budget < 0 {
		log.Fatal("OF_UPLOAD_BUDGET_MB must be a non-negative integer")
	}
	s.uploadBudget = budget << 20
	s.hook = os.Getenv("OF_WEBHOOK_URL")
	s.secret = os.Getenv("OF_WEBHOOK_SECRET")
	if s.hook != "" {
		u, err := url.Parse(s.hook)
		if err != nil || u.Host == "" || u.User != nil || u.Scheme != "https" {
			log.Fatal("OF_WEBHOOK_URL must be HTTPS")
		}
	}
	s.pauseNotifications = os.Getenv("OF_PAUSE_NOTIFICATIONS") == "1"
	addr := env("ADDR", "127.0.0.1:8787")
	listener, err := net.Listen("tcp", addr)
	if err != nil {
		log.Fatal(err)
	}
	log.Print("OpenFeedback • ", env("PUBLIC_URL", "http://"+addr))
	if strings.TrimSpace(os.Getenv("OF_ADMIN_TOKEN")) == "" {
		log.Print("Admin token file • ", filepath.Join(dir, "admin-token"))
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	go s.expire(ctx)
	if !s.pauseNotifications {
		go s.runNotifications(ctx)
		if s.hook != "" {
			go s.deliver(ctx)
		}
	}
	httpd := &http.Server{Handler: s.routes(), ReadHeaderTimeout: 5 * time.Second, ReadTimeout: 30 * time.Second, WriteTimeout: 45 * time.Second, IdleTimeout: 90 * time.Second, MaxHeaderBytes: 32768}
	done := make(chan struct{})
	go func() {
		<-ctx.Done()
		shutdown, cancel := context.WithTimeout(context.Background(), 15*time.Second)
		defer cancel()
		httpd.Shutdown(shutdown)
		close(done)
	}()
	if err = httpd.Serve(listener); err != nil && err != http.ErrServerClosed {
		log.Fatal(err)
	}
	<-done
}

func (s *server) routes() http.Handler {
	m := http.NewServeMux()
	files, _ := fs.Sub(assets, "web")
	// Serve only embedded assets. Never expose the working or data directory.
	for _, file := range []string{"app.js", "projects.js", "notifications.js", "common.js", "form.js", "style.css", "widget.js", "logo.svg"} {
		m.Handle("GET /"+file, http.FileServerFS(files))
	}
	page := func(w http.ResponseWriter, r *http.Request) {
		b, _ := fs.ReadFile(files, "index.html")
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.Write(b)
	}
	m.HandleFunc("GET /{$}", page)
	m.HandleFunc("GET /p/{slug}", page)
	m.HandleFunc("GET /track", page)
	m.HandleFunc("GET /healthz", func(w http.ResponseWriter, r *http.Request) {
		if s.db.PingContext(r.Context()) != nil {
			fail(w, 503, "unavailable")
			return
		}
		reply(w, 200, obj{"ok": true})
	})
	m.HandleFunc("GET /api/projects/{slug}", s.project)
	m.HandleFunc("POST /api/projects/{slug}/feedback", s.submit)
	m.HandleFunc("OPTIONS /api/projects/{slug}/feedback", func(w http.ResponseWriter, r *http.Request) { w.WriteHeader(204) })
	m.HandleFunc("GET /api/thread", s.thread)
	m.HandleFunc("POST /api/thread", s.followup)
	admin := func(pattern string, handler http.HandlerFunc) {
		m.HandleFunc(pattern, func(w http.ResponseWriter, r *http.Request) {
			if r.Header.Get("X-OpenFeedback") != "1" || (r.Header.Get("Sec-Fetch-Site") != "" && r.Header.Get("Sec-Fetch-Site") != "same-origin") {
				fail(w, 403, "forbidden")
				return
			}
			if pattern != "POST /api/admin/login" && !s.authorized(r) {
				fail(w, 401, "auth")
				return
			}
			handler(w, r)
		})
	}
	admin("POST /api/admin/login", s.login)
	admin("POST /api/admin/logout", s.logout)
	admin("GET /api/admin/projects", s.projects)
	admin("GET /api/admin/workspace", s.workspace)
	admin("POST /api/admin/retry", s.retry)
	admin("GET /api/admin/channels", s.channels)
	admin("POST /api/admin/channels", s.configureChannel)
	admin("POST /api/admin/channels/test", s.configureChannel)
	admin("DELETE /api/admin/channels/{id}", s.removeChannel)
	admin("POST /api/admin/channels/{id}/retry", s.retryChannel)
	admin("POST /api/admin/projects", s.saveProject)
	admin("PUT /api/admin/projects/{slug}", s.saveProject)
	admin("GET /api/admin/projects/{slug}/qr", s.qr)
	admin("GET /api/admin/tickets", s.inbox)
	admin("GET /api/admin/tickets/{id}", s.detail)
	admin("PATCH /api/admin/tickets/{id}", s.update)
	admin("DELETE /api/admin/tickets/{id}", s.remove)
	admin("GET /api/admin/files/{id}", s.file)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		p := r.URL.Path
		h := w.Header()
		h.Set("Cache-Control", "no-store")
		h.Set("Referrer-Policy", "no-referrer")
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Permissions-Policy", "camera=(), microphone=(), geolocation=()")
		frame := "frame-ancestors 'none'"
		if strings.HasPrefix(p, "/p/") || p == "/track" {
			frame = "frame-ancestors *"
		}
		h.Set("Content-Security-Policy", "default-src 'self'; img-src 'self' blob: data:; style-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; "+frame)
		if strings.HasPrefix(p, "/api/projects/") && strings.HasSuffix(p, "/feedback") {
			h.Set("Access-Control-Allow-Origin", "*")
			h.Set("Access-Control-Allow-Methods", "POST")
			h.Set("Access-Control-Allow-Headers", "Content-Type")
			h.Set("Access-Control-Max-Age", "600")
		}
		m.ServeHTTP(w, r)
	})
}

type obj = map[string]any

func reply(w http.ResponseWriter, status int, data any) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.WriteHeader(status)
	json.NewEncoder(w).Encode(data)
}
func fail(w http.ResponseWriter, status int, code string) { reply(w, status, obj{"error": code}) }
func handled(w http.ResponseWriter, err error) bool {
	if err == nil {
		return false
	}
	if errors.Is(err, sql.ErrNoRows) {
		fail(w, 404, "missing")
	} else {
		fail(w, 500, "storage")
	}
	return true
}
func readJSON(w http.ResponseWriter, r *http.Request, v any, size int64) bool {
	if strings.TrimSpace(strings.ToLower(strings.Split(r.Header.Get("Content-Type"), ";")[0])) != "application/json" {
		fail(w, 415, "json")
		return false
	}
	dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, size))
	dec.DisallowUnknownFields()
	if err := dec.Decode(v); err != nil {
		var max *http.MaxBytesError
		if errors.As(err, &max) {
			fail(w, 413, "size")
		} else {
			fail(w, 400, "json")
		}
		return false
	}
	if dec.Decode(new(any)) != io.EOF {
		fail(w, 400, "json")
		return false
	}
	return true
}

type bucket struct {
	count int
	until time.Time
}

func (s *server) allow(w http.ResponseWriter, r *http.Request, scope string, max int) bool {
	ip, _, _ := net.SplitHostPort(r.RemoteAddr)
	// Only a configured upstream may replace the peer address.
	if peer, err := netip.ParseAddr(ip); err == nil && s.proxy.Contains(peer.Unmap()) {
		if real := net.ParseIP(r.Header.Get("X-Real-IP")); real != nil {
			ip = real.String()
		}
	}
	k := scope + ip
	now := time.Now()
	s.mu.Lock()
	defer s.mu.Unlock()
	if len(s.limits) > 16384 {
		for k, b := range s.limits {
			if now.After(b.until) {
				delete(s.limits, k)
			}
		}
	}
	b := s.limits[k]
	if now.After(b.until) {
		b = bucket{until: now.Add(time.Minute)}
	}
	if b.count >= max || len(s.limits) > 16384 {
		w.Header().Set("Retry-After", "60")
		fail(w, 429, "limit")
		return false
	}
	b.count++
	s.limits[k] = b
	return true
}
func (s *server) expire(ctx context.Context) {
	ticker := time.NewTicker(time.Minute)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			s.mu.Lock()
			for k, b := range s.limits {
				if now.After(b.until) {
					delete(s.limits, k)
				}
			}
			for k, expiry := range s.sessions {
				if now.After(expiry) {
					delete(s.sessions, k)
				}
			}
			s.mu.Unlock()
		}
	}
}
func sessionID(r *http.Request) [32]byte {
	c, err := r.Cookie("of_session")
	if err != nil {
		return [32]byte{}
	}
	return sha256.Sum256([]byte(c.Value))
}
func (s *server) authorized(r *http.Request) bool {
	s.mu.Lock()
	defer s.mu.Unlock()
	return time.Now().Before(s.sessions[sessionID(r)])
}
func (s *server) cookie(w http.ResponseWriter, r *http.Request, token string, age int) {
	http.SetCookie(w, &http.Cookie{Name: "of_session", Value: token, MaxAge: age, Path: "/api/admin/", HttpOnly: true, Secure: r.TLS != nil || strings.HasPrefix(s.origin, "https://"), SameSite: http.SameSiteStrictMode})
}
func (s *server) login(w http.ResponseWriter, r *http.Request) {
	if !s.allow(w, r, "login", 10) {
		return
	}
	var in struct{ Token string }
	if !readJSON(w, r, &in, 4096) {
		return
	}
	if sha256.Sum256([]byte(in.Token)) != s.key {
		fail(w, 401, "wrong")
		return
	}
	token := rand.Text() + rand.Text()
	s.mu.Lock()
	delete(s.sessions, sessionID(r))
	s.sessions[sha256.Sum256([]byte(token))] = time.Now().Add(12 * time.Hour)
	s.mu.Unlock()
	s.cookie(w, r, token, 43200)
	reply(w, 200, obj{"ok": true})
}
func (s *server) logout(w http.ResponseWriter, r *http.Request) {
	s.mu.Lock()
	delete(s.sessions, sessionID(r))
	s.mu.Unlock()
	s.cookie(w, r, "", -1)
	reply(w, 200, obj{"ok": true})
}
