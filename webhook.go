package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"strconv"
	"time"
)

// Queue only identifiers. Text, contact details, attachments and receipts stay local.
func (s *server) enqueue(tx *sql.Tx, id int64, project, event string, now int64) error {
	if err := queueChannels(tx, id, project, event, now); err != nil {
		return err
	}
	if s.hook == "" {
		return nil
	}
	data, err := json.Marshal(obj{"event": event, "project": project, "id": id, "time": now})
	if err != nil {
		return err
	}
	_, err = tx.Exec("INSERT INTO outbox(ticket,payload,due) VALUES(?,?,?)", id, data, now)
	return err
}
func (s *server) deliver(ctx context.Context) {
	client := &http.Client{Timeout: 8 * time.Second, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }}
	ticker := time.NewTicker(2 * time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			s.sendOne(ctx, client)
		}
	}
}
func (s *server) sendOne(ctx context.Context, client *http.Client) {
	var id int64
	var attempts int
	var data []byte
	err := s.db.QueryRowContext(ctx, "SELECT id,payload,attempts FROM outbox WHERE due<=? AND attempts<6 ORDER BY due,id LIMIT 1", time.Now().UnixMilli()).Scan(&id, &data, &attempts)
	if err != nil {
		return
	}
	req, err := http.NewRequestWithContext(ctx, "POST", s.hook, bytes.NewReader(data))
	if err != nil {
		return
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("X-OpenFeedback-Delivery", strconv.FormatInt(id, 10))
	if s.secret != "" {
		mac := hmac.New(sha256.New, []byte(s.secret))
		mac.Write(data)
		req.Header.Set("X-OpenFeedback-Signature", "sha256="+hex.EncodeToString(mac.Sum(nil)))
	}
	res, err := client.Do(req)
	if err == nil {
		res.Body.Close()
		if res.StatusCode >= 200 && res.StatusCode < 300 {
			s.db.Exec("DELETE FROM outbox WHERE id=?", id)
			return
		}
	}
	next := time.Now().Add((10 * time.Second) << attempts)
	s.db.Exec("UPDATE outbox SET attempts=attempts+1,due=? WHERE id=?", next.UnixMilli(), id)
}
