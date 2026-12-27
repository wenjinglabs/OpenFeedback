package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"image/png"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
)

type fixture struct {
	*server
	handler http.Handler
	cookie  *http.Cookie
	code    string
}

func (f *fixture) do(t *testing.T, method, path string, data any, want int) *httptest.ResponseRecorder {
	t.Helper()
	raw, err := json.Marshal(data)
	if err != nil {
		t.Fatal(err)
	}
	r := httptest.NewRequest(method, path, bytes.NewReader(raw))
	r.Header.Set("Content-Type", "application/json")
	if strings.HasPrefix(path, "/api/admin/") {
		r.Header.Set("X-OpenFeedback", "1")
		if f.cookie != nil {
			r.AddCookie(f.cookie)
		}
	}
	if f.code != "" {
		r.Header.Set("Authorization", "Bearer "+f.code)
	}
	w := httptest.NewRecorder()
	f.handler.ServeHTTP(w, r)
	if w.Code != want {
		t.Fatalf("%s %s got %d, expected %d: %s", method, path, w.Code, want, w.Body.String())
	}
	return w
}
func setup(t *testing.T) *fixture {
	t.Helper()
	key := rand.Text()
	s, err := openServer(filepath.Join(t.TempDir(), "test.db"), key)
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { s.db.Close() })
	f := &fixture{server: s, handler: s.routes()}
	f.do(t, "GET", "/api/admin/tickets", nil, 401)
	f.do(t, "POST", "/api/admin/login", obj{"token": "wrong"}, 401)
	login := f.do(t, "POST", "/api/admin/login", obj{"token": key}, 200)
	f.cookie = login.Result().Cookies()[0]
	if !f.cookie.HttpOnly || f.cookie.SameSite != http.SameSiteStrictMode {
		t.Fatal("session cookie")
	}
	f.do(t, "POST", "/api/admin/projects", obj{"slug": "notes", "name": "Notes"}, 200)
	return f
}

const submitURL = "/api/projects/notes/feedback"
const ticketURL = "/api/admin/tickets/1"

func (f *fixture) create(t *testing.T) {
	t.Helper()
	w := f.do(t, "POST", submitURL, obj{"text": "Sync issue", "kind": "bug", "version": "3.6", "contact": "private-contact", "files": []upload{{Name: "demo.log", Data: []byte("sample log")}}}, 201)
	var receipt struct {
		Code string
		ID   int
	}
	if json.Unmarshal(w.Body.Bytes(), &receipt) != nil || len(receipt.Code) < 26 || receipt.ID != 1 {
		t.Fatal("invalid receipt")
	}
	f.code = receipt.Code
}
func TestThreadPrivacyAndLifecycle(t *testing.T) {
	f := setup(t)
	f.create(t)
	f.do(t, "PATCH", ticketURL, obj{"revision": 1, "note": true, "text": "private-note", "priority": "high"}, 200)
	f.do(t, "PATCH", ticketURL, obj{"revision": 1, "text": "stale"}, 409)
	f.do(t, "PATCH", ticketURL, obj{"revision": 2, "text": "public answer", "status": "done"}, 200)
	public := f.do(t, "GET", "/api/thread", nil, 200).Body.String()
	for _, s := range []string{"private-note", "private-contact", "demo.log", "priority", "stale", f.code} {
		if strings.Contains(public, s) {
			t.Error("private field in thread")
		}
	}
	if !strings.Contains(public, "public answer") {
		t.Error("no answer")
	}
	private := f.do(t, "GET", ticketURL, nil, 200).Body.String()
	if !strings.Contains(private, "private-note") || !strings.Contains(private, "private-contact") || strings.Contains(private, f.code) {
		t.Error("invalid inbox detail")
	}
	list := f.do(t, "GET", "/api/admin/tickets?project=notes&kind=bug&q=3.6&priority=high", nil, 200).Body.String()
	if !strings.Contains(list, "Sync issue") {
		t.Error("filter failed")
	}
	other := f.do(t, "GET", "/api/admin/tickets?project=elsewhere", nil, 200).Body.String()
	if strings.Contains(other, "Sync issue") {
		t.Error("filter leaked ticket")
	}
	f.do(t, "POST", "/api/thread", obj{"text": "one more thing"}, 200)
	if !strings.Contains(f.do(t, "GET", "/api/thread", nil, 200).Body.String(), `"status":"new"`) {
		t.Fatal("followup must reopen")
	}
	f.do(t, "PATCH", ticketURL, obj{"revision": 4, "status": "closed"}, 200)
	f.do(t, "POST", "/api/thread", obj{"text": "after closing"}, 409)
	code := f.code
	f.code = "wrong"
	f.do(t, "GET", "/api/thread", nil, 404)
	f.do(t, "POST", "/api/thread", obj{"text": "test"}, 404)
	f.code = code
	file := f.do(t, "GET", "/api/admin/files/1", nil, 200)
	if file.Body.String() != "sample log" || !strings.HasPrefix(file.Header().Get("Content-Disposition"), "attachment") {
		t.Error("bad download")
	}
	f.do(t, "DELETE", ticketURL+"?revision=4", nil, 409)
	f.do(t, "DELETE", ticketURL+"?revision=5", nil, 200)
	f.do(t, "GET", "/api/thread", nil, 404)
	f.do(t, "GET", "/api/admin/files/1", nil, 404)
	f.do(t, "POST", "/api/admin/logout", nil, 200)
	f.do(t, "GET", "/api/admin/projects", nil, 401)
}

func TestAccessAndAssets(t *testing.T) {
	f := setup(t)
	for _, p := range []string{"/", "/track", "/p/notes", "/logo.svg", "/style.css", "/common.js", "/app.js", "/form.js", "/widget.js", "/projects.js", "/healthz"} {
		w := f.do(t, "GET", p, nil, 200)
		if w.Header().Get("Referrer-Policy") != "no-referrer" || w.Header().Get("Content-Security-Policy") == "" {
			t.Errorf("missing headers for %s", p)
		}
	}
	for _, p := range []string{"/data/admin-token", "/data/feedback.db", "/go.mod", "/web/index.html"} {
		f.do(t, "GET", p, nil, 404)
	}
	qr := f.do(t, "GET", "/api/admin/projects/notes/qr", nil, 200)
	if _, err := png.Decode(qr.Body); err != nil {
		t.Error(err)
	}
	w := httptest.NewRecorder()
	r := httptest.NewRequest("GET", "/api/admin/projects", nil)
	r.AddCookie(f.cookie)
	f.handler.ServeHTTP(w, r)
	if w.Code != 403 {
		t.Error("missing admin header")
	}
	r.Header.Set("X-OpenFeedback", "1")
	r.Header.Set("Sec-Fetch-Site", "cross-site")
	w = httptest.NewRecorder()
	f.handler.ServeHTTP(w, r)
	if w.Code != 403 {
		t.Error("cross-site admin request")
	}
	if f.do(t, "OPTIONS", submitURL, nil, 204).Header().Get("Access-Control-Allow-Origin") != "*" {
		t.Fatal("submit preflight")
	}
	f.cookie = nil
	for _, path := range []string{ticketURL, "/api/admin/projects", "/api/admin/files/1"} {
		f.do(t, "GET", path, nil, 401)
	}
}

func TestValidationAndPause(t *testing.T) {
	f := setup(t)
	f.do(t, "POST", "/api/admin/projects", obj{"slug": "notes", "name": "Again"}, 409)
	f.do(t, "POST", "/api/admin/projects", obj{"slug": "bad slug", "name": "Bad"}, 400)
	f.do(t, "POST", submitURL, obj{"text": " "}, 400)
	f.do(t, "POST", submitURL, obj{"text": "new", "unknown": "extra"}, 400)
	f.do(t, "POST", submitURL, obj{"text": "new", "files": []upload{{Name: "broken.png", Data: []byte("not a PNG")}}}, 400)
	f.do(t, "POST", submitURL, obj{"text": "new", "files": []upload{{Name: "path/bad.log", Data: []byte("file")}}}, 400)
	f.uploadBudget = 2
	f.do(t, "POST", submitURL, obj{"text": "new", "files": []upload{{Name: "one.log", Data: []byte("long")}}}, 507)
	f.do(t, "POST", submitURL, obj{"text": "minimal"}, 201)
	f.do(t, "PUT", "/api/admin/projects/notes", obj{"slug": "notes", "name": "Notes", "paused": true}, 200)
	f.do(t, "POST", submitURL, obj{"text": "new"}, 409)
	f.do(t, "POST", "/api/projects/missing/feedback", obj{"text": "new"}, 404)
}

func TestConcurrentEdits(t *testing.T) {
	f := setup(t)
	f.create(t)
	var wg sync.WaitGroup
	out := make(chan int, 2)
	for range 2 {
		wg.Go(func() {
			r := httptest.NewRequest("PATCH", ticketURL, strings.NewReader(`{"text":"reply","revision":1}`))
			r.AddCookie(f.cookie)
			r.Header.Set("Content-Type", "application/json")
			r.Header.Set("X-OpenFeedback", "1")
			w := httptest.NewRecorder()
			f.handler.ServeHTTP(w, r)
			out <- w.Code
		})
	}
	wg.Wait()
	a, b := <-out, <-out
	if !(a == 200 && b == 409 || a == 409 && b == 200) {
		t.Errorf("unexpected results %d %d", a, b)
	}
}
func TestWebhookDelivery(t *testing.T) {
	f := setup(t)
	f.secret = rand.Text()
	sent := make(chan []byte, 2)
	srv := httptest.NewTLSServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		data, _ := io.ReadAll(r.Body)
		mac := hmac.New(sha256.New, []byte(f.secret))
		mac.Write(data)
		if r.Header.Get("X-OpenFeedback-Signature") != "sha256="+hex.EncodeToString(mac.Sum(nil)) {
			t.Error("signature mismatch")
		}
		sent <- data
		if len(sent) == 1 {
			w.WriteHeader(503)
		} else {
			w.WriteHeader(204)
		}
	}))
	defer srv.Close()
	f.hook = srv.URL
	f.create(t)
	f.sendOne(context.Background(), srv.Client())
	var attempts int
	if err := f.db.QueryRow("SELECT attempts FROM outbox").Scan(&attempts); err != nil || attempts != 1 {
		t.Fatal("failed delivery not queued")
	}
	f.db.Exec("UPDATE outbox SET due=0")
	f.sendOne(context.Background(), srv.Client())
	if len(sent) != 2 {
		t.Fatal("retry missing")
	}
	first, second := <-sent, <-sent
	if !bytes.Equal(first, second) || !bytes.Contains(first, []byte("feedback.created")) {
		t.Error("invalid payload")
	}
	for _, private := range []string{"private-contact", f.code, "Sync issue", "sample log"} {
		if strings.Contains(string(first), private) {
			t.Error("private data in webhook")
		}
	}
	var n int
	if err := f.db.QueryRow("SELECT count(*) FROM outbox").Scan(&n); err != nil || n != 0 {
		t.Error("queue should be empty")
	}
}
func TestGeneratedKeyAndThrottle(t *testing.T) {
	t.Setenv("OF_ADMIN_TOKEN", "")
	dir := t.TempDir()
	first, err := adminKey(dir)
	if err != nil || len(first) < 32 {
		t.Fatal("key generation")
	}
	second, err := adminKey(dir)
	if err != nil || first != second {
		t.Fatal("key did not persist")
	}
	if _, err = os.Stat(filepath.Join(dir, "admin-token")); err != nil {
		t.Fatal(err)
	}
	f := setup(t)
	for range 8 {
		f.do(t, "POST", "/api/admin/login", obj{}, 401)
	}
	f.do(t, "POST", "/api/admin/login", obj{}, 429)
}
