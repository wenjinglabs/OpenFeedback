package main

import (
	"net/http"
	"strconv"
	"strings"
	"time"
)

func (s *server) inbox(w http.ResponseWriter, r *http.Request) {
	q := r.URL.Query()
	page, _ := strconv.Atoi(q.Get("page"))
	if page < 1 || page > 1000000 {
		page = 1
	}
	const size = 40
	term := strings.TrimSpace(q.Get("q"))
	if length(term) > 150 {
		fail(w, 400, "fields")
		return
	}
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	counts := map[string]int{"new": 0, "active": 0, "done": 0, "closed": 0, "all": 0}
	perProject := map[string]int{}
	rows, err := tx.Query("SELECT project,status,count(*) FROM tickets GROUP BY project,status")
	if handled(w, err) {
		return
	}
	defer rows.Close()
	for rows.Next() {
		var project, status string
		var n int
		if handled(w, rows.Scan(&project, &status, &n)) {
			return
		}
		if status == "new" {
			perProject[project] = n
		}
		if q.Get("project") == "" || q.Get("project") == project {
			counts[status] += n
			counts["all"] += n
		}
	}
	if handled(w, rows.Err()) {
		return
	}

	where := " WHERE 1=1"
	args := []any{}
	for _, k := range []string{"project", "status", "kind", "priority"} {
		if v := q.Get(k); v != "" {
			where += " AND " + k + "=?"
			args = append(args, v)
		}
	}
	if exact, err := strconv.ParseInt(strings.TrimPrefix(term, "#"), 10, 64); err == nil && strings.HasPrefix(term, "#") && exact > 0 {
		where += " AND id=?"
		args = append(args, exact)
	} else if term != "" {
		where += " AND (cast(id as text)=? OR instr(lower(title),lower(?)) OR instr(lower(contact),lower(?)) OR instr(lower(version),lower(?)) OR EXISTS(SELECT 1 FROM messages WHERE ticket=tickets.id AND instr(lower(text),lower(?))))"
		args = append(args, strings.TrimPrefix(term, "#"), term, term, term, term)
	}
	var total int
	if handled(w, tx.QueryRow("SELECT count(*) FROM tickets"+where, args...).Scan(&total)) {
		return
	}
	order := "updated DESC,id DESC"
	if q.Get("sort") == "oldest" {
		order = "updated,id"
	}
	if q.Get("sort") == "priority" {
		order = "CASE priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END,updated DESC,id DESC"
	}
	results, err := tx.Query(`SELECT id,project,title,kind,status,priority,created,updated,version,
 (SELECT substr(text,1,140) FROM messages WHERE ticket=tickets.id AND role!='note' ORDER BY id DESC LIMIT 1),
 EXISTS(SELECT 1 FROM files WHERE ticket=tickets.id) FROM tickets`+where+" ORDER BY "+order+" LIMIT ? OFFSET ?", append(args, size, (page-1)*size)...)
	if handled(w, err) {
		return
	}
	defer results.Close()
	list := []obj{}
	for results.Next() {
		var id, created, updated int64
		var project, title, kind, status, priority, version, excerpt string
		var attachment bool
		if handled(w, results.Scan(&id, &project, &title, &kind, &status, &priority, &created, &updated, &version, &excerpt, &attachment)) {
			return
		}
		list = append(list, obj{"id": id, "project": project, "title": title, "kind": kind, "status": status, "priority": priority, "created": created, "updated": updated, "version": version, "excerpt": excerpt, "attachment": attachment})
	}
	if handled(w, results.Err()) || handled(w, tx.Commit()) {
		return
	}
	reply(w, 200, obj{"items": list, "counts": counts, "projects": perProject, "total": total, "pageSize": size})
}

func (s *server) update(w http.ResponseWriter, r *http.Request) {
	var in struct {
		Status, Priority, Text string
		Note                   bool
		Revision               int64
	}
	if !readJSON(w, r, &in, 32768) {
		return
	}
	in.Text = strings.TrimSpace(in.Text)
	if !oneOf(in.Status, "", "new", "active", "done", "closed") || !oneOf(in.Priority, "", "low", "normal", "high") || length(in.Text) > 5000 || (in.Status == "" && in.Priority == "" && in.Text == "") {
		fail(w, 400, "fields")
		return
	}
	id, err := strconv.ParseInt(r.PathValue("id"), 10, 64)
	if err != nil {
		fail(w, 404, "missing")
		return
	}
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	var previous, project string
	if in.Priority == "high" {
		if handled(w, tx.QueryRow("SELECT priority,project FROM tickets WHERE id=?", id).Scan(&previous, &project)) {
			return
		}
	}
	now := time.Now().UnixMilli()
	res, err := tx.Exec(`UPDATE tickets SET status=coalesce(nullif(?,''),status),priority=coalesce(nullif(?,''),priority),updated=?,revision=revision+1 WHERE id=? AND revision=?`, in.Status, in.Priority, now, id, in.Revision)
	if handled(w, err) {
		return
	}
	if n, _ := res.RowsAffected(); n == 0 {
		fail(w, 409, "conflict")
		return
	}
	if in.Text != "" {
		role := "admin"
		if in.Note {
			role = "note"
		}
		if handled(w, addMessage(tx, id, role, in.Text, now)) {
			return
		}
	}
	if in.Priority == "high" && previous != "high" && handled(w, queueChannels(tx, id, project, "feedback.high", now)) {
		return
	}
	if !handled(w, tx.Commit()) {
		reply(w, 200, obj{"ok": true})
	}
}

func (s *server) remove(w http.ResponseWriter, r *http.Request) {
	res, err := s.db.Exec("DELETE FROM tickets WHERE id=? AND revision=?", r.PathValue("id"), r.URL.Query().Get("revision"))
	if handled(w, err) {
		return
	}
	if n, _ := res.RowsAffected(); n == 0 {
		fail(w, 409, "conflict")
		return
	}
	reply(w, 200, obj{"ok": true})
}
