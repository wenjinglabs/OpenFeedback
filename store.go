package main

import (
	"crypto/sha256"
	"database/sql"
	"fmt"
	"net/http"
	"path/filepath"
	"regexp"
	"strings"
	"time"
	"unicode/utf8"

	qrcode "github.com/skip2/go-qrcode"
)

const schema = `
PRAGMA foreign_keys=ON;
PRAGMA journal_mode=WAL;
PRAGMA busy_timeout=5000;
PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS projects(
 slug TEXT PRIMARY KEY, name TEXT NOT NULL, color TEXT NOT NULL,
 prompt TEXT NOT NULL, paused INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS tickets(
 id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL REFERENCES projects(slug),
 digest BLOB UNIQUE NOT NULL, kind TEXT NOT NULL, title TEXT NOT NULL,
 contact TEXT NOT NULL, version TEXT NOT NULL, platform TEXT NOT NULL,
 status TEXT NOT NULL DEFAULT 'new', priority TEXT NOT NULL DEFAULT 'normal',
 created INTEGER NOT NULL, updated INTEGER NOT NULL, revision INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS recent ON tickets(updated DESC,id DESC);
CREATE INDEX IF NOT EXISTS by_project ON tickets(project,status,updated DESC);
CREATE TABLE IF NOT EXISTS messages(
 id INTEGER PRIMARY KEY, ticket INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
 role TEXT NOT NULL, text TEXT NOT NULL, created INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS conversation ON messages(ticket,id);
CREATE TABLE IF NOT EXISTS files(
 id INTEGER PRIMARY KEY AUTOINCREMENT, ticket INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
 name TEXT NOT NULL, mime TEXT NOT NULL, data BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS uploads ON files(ticket);
CREATE TABLE IF NOT EXISTS outbox(
 id INTEGER PRIMARY KEY AUTOINCREMENT, ticket INTEGER NOT NULL REFERENCES tickets(id) ON DELETE CASCADE,
 payload BLOB NOT NULL, attempts INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS channels(
 id INTEGER PRIMARY KEY AUTOINCREMENT, kind TEXT NOT NULL, config BLOB NOT NULL, revision INTEGER NOT NULL,
 enabled INTEGER NOT NULL, project TEXT NOT NULL, events TEXT NOT NULL, offset INTEGER NOT NULL,
 last_day TEXT NOT NULL DEFAULT '', last_at INTEGER NOT NULL DEFAULT 0, last_result TEXT NOT NULL DEFAULT ''
);
CREATE TABLE IF NOT EXISTS deliveries(
 id INTEGER PRIMARY KEY AUTOINCREMENT, channel INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
 ticket INTEGER REFERENCES tickets(id) ON DELETE CASCADE, message INTEGER, event TEXT NOT NULL,
 created INTEGER NOT NULL, digest TEXT NOT NULL DEFAULT '', attempts INTEGER NOT NULL DEFAULT 0, due INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS delivery_due ON deliveries(channel,due);
PRAGMA user_version=2;`

func openServer(path, key string) (*server, error) {
	db, err := sql.Open("sqlite", path)
	if err != nil {
		return nil, err
	}
	// A single persistent connection keeps the SQLite PRAGMAs and serializes writers.
	db.SetMaxOpenConns(1)
	var version int
	if err = db.QueryRow("PRAGMA user_version").Scan(&version); err != nil || version > 2 {
		db.Close()
		if err != nil {
			return nil, err
		}
		return nil, fmt.Errorf("database version %d needs a newer OpenFeedback", version)
	}
	if _, err = db.Exec(schema); err != nil {
		db.Close()
		return nil, err
	}
	notifications, err := newNotificationService(filepath.Join(filepath.Dir(path), "notify-key"))
	if err != nil {
		db.Close()
		return nil, err
	}
	return &server{db: db, notifications: notifications, key: sha256.Sum256([]byte(key)), sessions: make(map[[32]byte]time.Time), limits: make(map[string]bucket), uploads: make(chan struct{}, 4), uploadBudget: 1 << 30}, nil
}

func length(v string) int { return utf8.RuneCountInString(v) }

type project struct {
	Slug   string `json:"slug"`
	Name   string `json:"name"`
	Color  string `json:"color"`
	Prompt string `json:"prompt"`
	Paused bool   `json:"paused"`
}

var slugPattern = regexp.MustCompile("^[a-z0-9][a-z0-9-]{0,39}$")

func (s *server) project(w http.ResponseWriter, r *http.Request) {
	var p project
	err := s.db.QueryRow("SELECT slug,name,color,prompt,paused FROM projects WHERE slug=?", r.PathValue("slug")).Scan(&p.Slug, &p.Name, &p.Color, &p.Prompt, &p.Paused)
	if !handled(w, err) {
		reply(w, 200, p)
	}
}
func (s *server) projects(w http.ResponseWriter, r *http.Request) {
	rows, err := s.db.Query("SELECT slug,name,color,prompt,paused FROM projects ORDER BY rowid")
	if handled(w, err) {
		return
	}
	defer rows.Close()
	list := []project{}
	for rows.Next() {
		var p project
		if handled(w, rows.Scan(&p.Slug, &p.Name, &p.Color, &p.Prompt, &p.Paused)) {
			return
		}
		list = append(list, p)
	}
	if handled(w, rows.Err()) {
		return
	}
	var failed int
	if handled(w, s.db.QueryRow("SELECT count(*) FROM outbox WHERE attempts>=6").Scan(&failed)) {
		return
	}
	var failedChannels int
	if handled(w, s.db.QueryRow("SELECT count(*) FROM deliveries WHERE attempts>=6").Scan(&failedChannels)) {
		return
	}
	reply(w, 200, obj{"failedChannels": failedChannels, "projects": list, "origin": s.origin, "webhook": s.hook != "", "failed": failed})
}
func (s *server) saveProject(w http.ResponseWriter, r *http.Request) {
	var p project
	if !readJSON(w, r, &p, 8192) {
		return
	}
	p.Name = strings.TrimSpace(p.Name)
	p.Prompt = strings.TrimSpace(p.Prompt)
	if p.Color == "" {
		p.Color = "iris"
	}
	if !slugPattern.MatchString(p.Slug) || p.Name == "" || length(p.Name) > 48 || length(p.Prompt) > 180 || !oneOf(p.Color, "iris", "blue", "mint", "rose", "amber", "ink") {
		fail(w, 400, "project")
		return
	}
	if r.Method == "POST" {
		result, err := s.db.Exec("INSERT INTO projects(slug,name,color,prompt,paused) VALUES(?,?,?,?,?) ON CONFLICT(slug) DO NOTHING", p.Slug, p.Name, p.Color, p.Prompt, p.Paused)
		if handled(w, err) {
			return
		}
		if n, _ := result.RowsAffected(); n == 0 {
			fail(w, 409, "taken")
			return
		}
	} else {
		if p.Slug != r.PathValue("slug") {
			fail(w, 400, "project")
			return
		}
		res, err := s.db.Exec("UPDATE projects SET name=?,color=?,prompt=?,paused=? WHERE slug=?", p.Name, p.Color, p.Prompt, p.Paused, p.Slug)
		if handled(w, err) {
			return
		}
		if n, _ := res.RowsAffected(); n == 0 {
			fail(w, 404, "missing")
			return
		}
	}
	reply(w, 200, p)
}
func (s *server) qr(w http.ResponseWriter, r *http.Request) {
	slug := r.PathValue("slug")
	if !slugPattern.MatchString(slug) {
		fail(w, 400, "project")
		return
	}
	base := s.origin
	if base == "" {
		base = "http://" + r.Host
		if r.TLS != nil {
			base = "https://" + r.Host
		}
	}
	data, err := qrcode.Encode(base+"/p/"+slug, qrcode.Medium, 320)
	if handled(w, err) {
		return
	}
	w.Header().Set("Content-Type", "image/png")
	w.Write(data)
}
func oneOf(s string, allowed ...string) bool {
	for _, v := range allowed {
		if v == s {
			return true
		}
	}
	return false
}
