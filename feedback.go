package main

import (
	"bytes"
	"crypto/rand"
	"crypto/sha256"
	"database/sql"
	"image"
	_ "image/jpeg"
	_ "image/png"
	"mime"
	"net/http"
	"path"
	"strconv"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"
)

type upload struct {
	Name  string `json:"name"`
	Data  []byte `json:"data"`
	media string
}

func (f *upload) validate() bool {
	if len(f.Data) == 0 || len(f.Name) == 0 || length(f.Name) > 120 || strings.ContainsAny(f.Name, "/\\") || strings.IndexFunc(f.Name, unicode.IsControl) >= 0 {
		return false
	}
	switch strings.ToLower(path.Ext(f.Name)) {
	case ".txt", ".log":
		if !utf8.Valid(f.Data) || bytes.IndexByte(f.Data, 0) >= 0 {
			return false
		}
		f.media = "text/plain"
	case ".png", ".jpg", ".jpeg":
		c, format, err := image.DecodeConfig(bytes.NewReader(f.Data))
		if err != nil || c.Width > 12000 || c.Height > 12000 || c.Width*c.Height > 32000000 {
			return false
		}
		f.media = "image/" + format
	default:
		return false
	}
	return true
}

type submission struct {
	Title    string   `json:"title"`
	Text     string   `json:"text"`
	Kind     string   `json:"kind"`
	Version  string   `json:"version"`
	Platform string   `json:"platform"`
	Contact  string   `json:"contact"`
	Files    []upload `json:"files"`
}

func (s *server) submit(w http.ResponseWriter, r *http.Request) {
	if !s.allow(w, r, "create", 12) {
		return
	}
	select {
	case s.uploads <- struct{}{}:
		defer func() { <-s.uploads }()
	default:
		fail(w, 429, "limit")
		return
	}
	var in submission
	if !readJSON(w, r, &in, 6<<20) {
		return
	}
	in.Text = strings.TrimSpace(in.Text)
	in.Title = strings.TrimSpace(in.Title)
	if in.Kind == "" {
		in.Kind = "other"
	}
	if in.Text == "" || length(in.Text) > 5000 || length(in.Title) > 120 || !oneOf(in.Kind, "bug", "idea", "other") || length(in.Contact) > 200 || length(in.Version) > 80 || length(in.Platform) > 120 {
		fail(w, 400, "fields")
		return
	}
	if in.Title == "" {
		first := []rune(strings.SplitN(in.Text, "\n", 2)[0])
		if len(first) > 72 {
			first = append(first[:71], '…')
		}
		in.Title = string(first)
	}
	if len(in.Files) > 3 {
		fail(w, 400, "size")
		return
	}
	total := 0
	for i := range in.Files {
		total += len(in.Files[i].Data)
		if total > 4<<20 {
			fail(w, 413, "size")
			return
		}
		if !in.Files[i].validate() {
			fail(w, 400, "file")
			return
		}
	}
	slug := r.PathValue("slug")
	code := rand.Text()
	digest := sha256.Sum256([]byte(code))
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	var paused bool
	if handled(w, tx.QueryRow("SELECT paused FROM projects WHERE slug=?", slug).Scan(&paused)) {
		return
	}
	if total > 0 {
		var used int64
		if handled(w, tx.QueryRow("SELECT coalesce(sum(length(data)),0) FROM files").Scan(&used)) {
			return
		}
		if used+int64(total) > s.uploadBudget {
			fail(w, 507, "quota")
			return
		}
	}
	if paused {
		fail(w, 409, "paused")
		return
	}
	now := time.Now().UnixMilli()
	result, err := tx.Exec("INSERT INTO tickets(project,digest,kind,title,contact,version,platform,created,updated) VALUES(?,?,?,?,?,?,?,?,?)", slug, digest[:], in.Kind, in.Title, strings.TrimSpace(in.Contact), strings.TrimSpace(in.Version), strings.TrimSpace(in.Platform), now, now)
	if handled(w, err) {
		return
	}
	id, err := result.LastInsertId()
	if handled(w, err) {
		return
	}
	if handled(w, addMessage(tx, id, "user", in.Text, now)) {
		return
	}
	for _, f := range in.Files {
		if _, err = tx.Exec("INSERT INTO files(ticket,name,mime,data) VALUES(?,?,?,?)", id, f.Name, f.media, f.Data); handled(w, err) {
			return
		}
	}
	if handled(w, s.enqueue(tx, id, slug, "feedback.created", now)) || handled(w, tx.Commit()) {
		return
	}
	reply(w, 201, obj{"id": id, "code": code})
}

func addMessage(tx *sql.Tx, id int64, role, text string, now int64) error {
	_, err := tx.Exec("INSERT INTO messages(ticket,role,text,created) VALUES(?,?,?,?)", id, role, text, now)
	return err
}
func receipt(r *http.Request) []byte {
	token, _ := strings.CutPrefix(r.Header.Get("Authorization"), "Bearer ")
	digest := sha256.Sum256([]byte(strings.ToUpper(strings.TrimSpace(token))))
	return digest[:]
}
func (s *server) thread(w http.ResponseWriter, r *http.Request) {
	if !s.allow(w, r, "read", 90) {
		return
	}
	s.readThread(w, r, false)
}
func (s *server) detail(w http.ResponseWriter, r *http.Request) { s.readThread(w, r, true) }
func (s *server) readThread(w http.ResponseWriter, r *http.Request, admin bool) {
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	where := "digest=?"
	var arg any = receipt(r)
	if admin {
		where = "id=?"
		arg = r.PathValue("id")
	}
	var id, created, revision int64
	var slug, title, status, kind, priority, contact, version, platform, name string
	err = tx.QueryRow("SELECT id,project,title,status,kind,priority,contact,version,platform,created,revision,(SELECT name FROM projects WHERE slug=project) FROM tickets WHERE "+where, arg).Scan(&id, &slug, &title, &status, &kind, &priority, &contact, &version, &platform, &created, &revision, &name)
	if handled(w, err) {
		return
	}
	result := obj{"id": id, "project": slug, "name": name, "title": title, "status": status, "kind": kind, "created": created}
	if admin {
		result["priority"] = priority
		result["contact"] = contact
		result["version"] = version
		result["platform"] = platform
		result["revision"] = revision
		files := []obj{}
		rows, err := tx.Query("SELECT id,name,mime,length(data) FROM files WHERE ticket=? ORDER BY id", id)
		if handled(w, err) {
			return
		}
		defer rows.Close()
		for rows.Next() {
			var i, size int
			var n, m string
			if handled(w, rows.Scan(&i, &n, &m, &size)) {
				return
			}
			files = append(files, obj{"id": i, "name": n, "type": m, "size": size})
		}
		if handled(w, rows.Err()) {
			return
		}
		result["files"] = files
	}
	messages := []obj{}
	rows, err := tx.Query("SELECT role,text,created FROM messages WHERE ticket=? AND (? OR role!='note') ORDER BY id", id, admin)
	if handled(w, err) {
		return
	}
	defer rows.Close()
	for rows.Next() {
		var role, text string
		var at int64
		if handled(w, rows.Scan(&role, &text, &at)) {
			return
		}
		messages = append(messages, obj{"role": role, "text": text, "created": at})
	}
	if handled(w, rows.Err()) {
		return
	}
	result["messages"] = messages
	if !handled(w, tx.Commit()) {
		reply(w, 200, result)
	}
}
func (s *server) followup(w http.ResponseWriter, r *http.Request) {
	if !s.allow(w, r, "follow", 20) {
		return
	}
	var in struct{ Text string }
	if !readJSON(w, r, &in, 32768) {
		return
	}
	in.Text = strings.TrimSpace(in.Text)
	if in.Text == "" || length(in.Text) > 5000 {
		fail(w, 400, "fields")
		return
	}
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	var id int64
	var slug, status string
	if handled(w, tx.QueryRow("SELECT id,project,status FROM tickets WHERE digest=?", receipt(r)).Scan(&id, &slug, &status)) {
		return
	}
	if status == "closed" {
		fail(w, 409, "closed")
		return
	}
	var n int
	if handled(w, tx.QueryRow("SELECT count(*) FROM messages WHERE ticket=? AND role='user'", id).Scan(&n)) {
		return
	}
	if n >= 100 {
		fail(w, 409, "full")
		return
	}
	now := time.Now().UnixMilli()
	if handled(w, addMessage(tx, id, "user", in.Text, now)) {
		return
	}
	_, err = tx.Exec("UPDATE tickets SET status='new',updated=?,revision=revision+1 WHERE id=?", now, id)
	if handled(w, err) || handled(w, s.enqueue(tx, id, slug, "feedback.followup", now)) || handled(w, tx.Commit()) {
		return
	}
	reply(w, 200, obj{"ok": true})
}

func (s *server) file(w http.ResponseWriter, r *http.Request) {
	var name, media string
	var data []byte
	if handled(w, s.db.QueryRow("SELECT name,mime,data FROM files WHERE id=?", r.PathValue("id")).Scan(&name, &media, &data)) {
		return
	}
	w.Header().Set("Content-Disposition", mime.FormatMediaType("attachment", map[string]string{"filename": name}))
	w.Header().Set("Content-Type", media)
	w.Header().Set("Content-Length", strconv.Itoa(len(data)))
	w.Write(data)
}
