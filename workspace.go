package main

import (
	"net/http"
	"strconv"
	"time"
)

// Return aggregate counts only. Days follow the administrator's UTC offset.
func (s *server) workspace(w http.ResponseWriter, r *http.Request) {
	offset, _ := strconv.Atoi(r.URL.Query().Get("offset"))
	if offset < -840 || offset > 840 {
		offset = 0
	}
	now := time.Now().In(time.FixedZone("browser", offset*60))
	start := time.Date(now.Year(), now.Month(), now.Day()-6, 0, 0, 0, 0, now.Location()).UnixMilli()
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	var total, waiting, resolved, used, failed int64
	if handled(w, tx.QueryRow(`SELECT count(*),count(*) FILTER(WHERE status IN ('new','active')),count(*) FILTER(WHERE status='done') FROM tickets`).Scan(&total, &waiting, &resolved)) {
		return
	}
	if handled(w, tx.QueryRow("SELECT coalesce(sum(length(data)),0) FROM files").Scan(&used)) {
		return
	}
	if handled(w, tx.QueryRow("SELECT count(*) FROM outbox WHERE attempts>=6").Scan(&failed)) {
		return
	}
	days := [7]int{}
	rows, err := tx.Query("SELECT (created-?)/86400000,count(*) FROM tickets WHERE created>=? GROUP BY 1", start, start)
	if handled(w, err) {
		return
	}
	defer rows.Close()
	for rows.Next() {
		var day, n int
		if handled(w, rows.Scan(&day, &n)) {
			return
		}
		if day >= 0 && day < len(days) {
			days[day] = n
		}
	}
	if handled(w, rows.Err()) || handled(w, tx.Commit()) {
		return
	}
	reply(w, 200, obj{"total": total, "waiting": waiting, "resolved": resolved, "days": days, "used": used, "budget": s.uploadBudget, "failed": failed, "webhook": s.hook != ""})
}
func (s *server) retry(w http.ResponseWriter, r *http.Request) {
	if s.hook == "" {
		fail(w, 409, "disabled")
		return
	}
	res, err := s.db.Exec("UPDATE outbox SET attempts=0,due=0 WHERE attempts>=6")
	if handled(w, err) {
		return
	}
	n, _ := res.RowsAffected()
	reply(w, 200, obj{"queued": n})
}
