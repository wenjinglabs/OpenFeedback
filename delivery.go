package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"time"
)

type summary struct {
	Date    string `json:"date"`
	Created int    `json:"created"`
	Waiting int    `json:"waiting"`
}
type notification struct {
	Event   string   `json:"event"`
	Project string   `json:"project"`
	ID      int64    `json:"id,omitempty"`
	Time    int64    `json:"time"`
	Link    string   `json:"link,omitempty"`
	Preview string   `json:"preview,omitempty"`
	Digest  *summary `json:"summary,omitempty"`
}

func queueChannels(tx *sql.Tx, ticket int64, project, event string, now int64) error {
	_, err := tx.Exec(`INSERT INTO deliveries(channel,ticket,message,event,created,due)
 SELECT id,?,(SELECT max(id) FROM messages WHERE ticket=? AND role='user'),?,?,?
 FROM channels WHERE enabled=1 AND (project='' OR project=?) AND ? IN (SELECT value FROM json_each(events))`,
		ticket, ticket, event, now, now, project, event)
	return err
}

// The digest is computed for the previous local calendar day. A persisted
// date marker makes scheduling idempotent across restarts.
func (s *server) daily(now time.Time) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	rows, err := tx.Query(`SELECT id,project,offset,last_day FROM channels WHERE enabled=1 AND 'feedback.daily' IN (SELECT value FROM json_each(events))`)
	if err != nil {
		return err
	}
	defer rows.Close()
	type schedule struct {
		id       int64
		project  string
		midnight time.Time
	}
	var due []schedule
	for rows.Next() {
		var id int64
		var project, last string
		var offset int
		if err = rows.Scan(&id, &project, &offset, &last); err != nil {
			return err
		}
		local := now.In(time.FixedZone("local", offset*60))
		if local.Hour() < 9 || local.Format(time.DateOnly) <= last {
			continue
		}
		due = append(due, schedule{id, project, time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, local.Location())})
	}
	if err = rows.Err(); err != nil {
		return err
	}
	for _, d := range due {
		start := d.midnight.AddDate(0, 0, -1)
		digest := summary{Date: start.Format(time.DateOnly)}
		err = tx.QueryRow(`SELECT count(*) FILTER(WHERE created>=? AND created<?),count(*) FILTER(WHERE status IN ('new','active')) FROM tickets WHERE ?='' OR project=?`, start.UnixMilli(), d.midnight.UnixMilli(), d.project, d.project).Scan(&digest.Created, &digest.Waiting)
		if err != nil {
			return err
		}
		payload, _ := json.Marshal(digest)
		if _, err = tx.Exec("INSERT INTO deliveries(channel,event,created,due,digest) VALUES(?,'feedback.daily',?,?,?)", d.id, now.UnixMilli(), now.UnixMilli(), string(payload)); err != nil {
			return err
		}
		if _, err = tx.Exec("UPDATE channels SET last_day=? WHERE id=?", d.midnight.Format(time.DateOnly), d.id); err != nil {
			return err
		}
	}
	return tx.Commit()
}

func (s *server) runNotifications(ctx context.Context) {
	tick := time.NewTicker(time.Second)
	defer tick.Stop()
	digest := time.NewTicker(time.Minute)
	defer digest.Stop()
	busy := map[int64]bool{}
	done := make(chan int64, 8)
	s.daily(time.Now())
	for {
		select {
		case <-ctx.Done():
			return
		case <-digest.C:
			s.daily(time.Now())
		case id := <-done:
			delete(busy, id)
		case <-tick.C:
			rows, err := s.db.QueryContext(ctx, `SELECT d.channel FROM deliveries d JOIN channels c ON c.id=d.channel WHERE c.enabled=1 AND d.due<=? AND d.attempts<6 GROUP BY d.channel ORDER BY min(d.due)`, time.Now().UnixMilli())
			if err != nil {
				continue
			}
			for rows.Next() && len(busy) < 8 {
				var id int64
				if rows.Scan(&id) != nil || busy[id] {
					continue
				}
				busy[id] = true
				go func() { s.sendNext(ctx, id); done <- id }()
			}
			rows.Close()
		}
	}
}
func (s *server) sendNext(ctx context.Context, id int64) {
	var job, revision int64
	var kind, digest string
	var sealed []byte
	var event notification
	var attempt int
	var preview string
	err := s.db.QueryRowContext(ctx, `SELECT d.id,c.kind,c.config,c.revision,d.event,d.created,coalesce(d.ticket,0),d.digest,d.attempts,
 coalesce(substr(m.text,1,180),'') FROM deliveries d JOIN channels c ON c.id=d.channel
 LEFT JOIN messages m ON m.id=d.message AND m.role='user' AND m.ticket=d.ticket
 WHERE c.id=? AND c.enabled=1 AND d.attempts<6 AND d.due<=? ORDER BY d.due,d.id LIMIT 1`, id, time.Now().UnixMilli()).Scan(&job, &kind, &sealed, &revision, &event.Event, &event.Time, &event.ID, &digest, &attempt, &preview)
	if err != nil {
		return
	}
	c, err := s.notifications.open(kind, sealed)
	result := "locked"
	if err == nil {
		event.Project = c.Project
		event.Link = s.origin
		if event.ID > 0 {
			if err = s.db.QueryRowContext(ctx, "SELECT project FROM tickets WHERE id=?", event.ID).Scan(&event.Project); err != nil {
				return
			}
			if event.Link != "" {
				event.Link += fmt.Sprintf("/?ticket=%d", event.ID)
			}
			if c.Preview {
				event.Preview = preview
			}
		} else if json.Unmarshal([]byte(digest), &event.Digest) != nil {
			return
		}
		result = s.notifications.send(ctx, c, event, fmt.Sprintf("channel-%d-%d", id, job))
	}
	if ctx.Err() != nil {
		return
	}
	s.recordDelivery(id, revision, job, attempt, result)
}
func (s *server) recordDelivery(channelID, revision, job int64, attempt int, result string) error {
	tx, err := s.db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	now := time.Now()
	res, err := tx.Exec("UPDATE channels SET last_at=?,last_result=? WHERE id=? AND revision=?", now.UnixMilli(), result, channelID, revision)
	if err != nil {
		return err
	}
	if n, _ := res.RowsAffected(); n != 1 && result != "ok" {
		return errors.New("channel changed")
	}
	if result == "ok" {
		_, err = tx.Exec("DELETE FROM deliveries WHERE id=?", job)
	} else {
		_, err = tx.Exec("UPDATE deliveries SET attempts=attempts+1,due=? WHERE id=?", now.Add((10*time.Second)<<attempt).UnixMilli(), job)
	}
	if err != nil {
		return err
	}
	return tx.Commit()
}
