package main

import (
	"context"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"crypto/tls"
	"encoding/json"
	"errors"
	"net"
	"net/http"
	"net/mail"
	"net/url"
	"os"
	"regexp"
	"slices"
	"strings"
	"time"
)

// Credentials live in the encrypted configuration only. The browser receives
// empty credential fields and presence flags, never partially masked secrets.
type channel struct {
	ID       int64    `json:"id"`
	Revision int64    `json:"revision"`
	Kind     string   `json:"kind"`
	Name     string   `json:"name"`
	Enabled  bool     `json:"enabled"`
	Project  string   `json:"project"`
	Events   []string `json:"events"`
	Offset   int      `json:"offset"`
	Preview  bool     `json:"preview"`
	Language string   `json:"language"`
	URL      string   `json:"url,omitempty"`
	Secret   string   `json:"secret,omitempty"`
	Token    string   `json:"token,omitempty"`
	Chat     string   `json:"chat,omitempty"`
	Host     string   `json:"host,omitempty"`
	Port     int      `json:"port,omitempty"`
	TLS      string   `json:"tls,omitempty"`
	User     string   `json:"user,omitempty"`
	Password string   `json:"password,omitempty"`
	From     string   `json:"from,omitempty"`
	To       string   `json:"to,omitempty"`
}
type notificationService struct {
	key     cipher.AEAD
	http    *http.Client
	dial    func(context.Context, string, string) (net.Conn, error)
	smtpTLS *tls.Config
}

func newNotificationService(path string) (*notificationService, error) {
	raw, err := os.ReadFile(path)
	if os.IsNotExist(err) {
		raw = make([]byte, 32)
		if _, err = rand.Read(raw); err != nil {
			return nil, err
		}
		f, e := os.OpenFile(path, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0600)
		if e != nil {
			return nil, e
		}
		_, err = f.Write(raw)
		if e = f.Close(); e != nil {
			return nil, e
		}
	}
	if err != nil {
		return nil, err
	}
	if len(raw) != 32 {
		return nil, errors.New("invalid notify-key file, restore from backup")
	}
	block, err := aes.NewCipher(raw)
	if err != nil {
		return nil, err
	}
	key, err := cipher.NewGCMWithRandomNonce(block)
	if err != nil {
		return nil, err
	}
	return &notificationService{
		key: key, dial: publicDial, smtpTLS: &tls.Config{MinVersion: tls.VersionTLS12},
		http: &http.Client{Transport: &http.Transport{DialContext: publicDial, TLSHandshakeTimeout: 6 * time.Second, IdleConnTimeout: 60 * time.Second, MaxResponseHeaderBytes: 32768}, CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse }},
	}, nil
}
func (n *notificationService) seal(c channel) ([]byte, error) {
	raw, err := json.Marshal(c)
	if err != nil {
		return nil, err
	}
	return n.key.Seal(nil, nil, raw, []byte(c.Kind)), nil
}
func (n *notificationService) open(kind string, data []byte) (channel, error) {
	var c channel
	raw, err := n.key.Open(nil, nil, data, []byte(kind))
	if err != nil {
		return c, err
	}
	err = json.Unmarshal(raw, &c)
	return c, err
}

var chatPattern = regexp.MustCompile(`^(-?[0-9]{1,20}|@[a-zA-Z0-9_]{3,64})$`)
var tokenPattern = regexp.MustCompile(`^[0-9]{1,24}:[a-zA-Z0-9_-]{12,128}$`)
var smtpHost = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9.-]{0,251}[a-zA-Z0-9]$`)

func validAddress(addr string) bool {
	a, err := mail.ParseAddress(addr)
	return err == nil && a.Address == addr && len(addr) <= 254 && !strings.ContainsAny(addr, "\r\n") && len(addr) == length(addr)
}
func (c *channel) validate() string {
	c.Name = strings.TrimSpace(c.Name)
	if c.Name == "" {
		c.Name = c.Kind
	}
	if length(c.Name) > 48 || !oneOf(c.Kind, "feishu", "wecom", "dingtalk", "telegram", "smtp", "slack", "discord", "webhook") || c.Offset < -840 || c.Offset > 840 || !oneOf(c.Language, "", "en", "zh") {
		return "channel"
	}
	if len(c.Events) == 0 || len(c.Events) > 4 {
		return "events"
	}
	seen := map[string]bool{}
	for _, k := range c.Events {
		if !oneOf(k, "feedback.created", "feedback.followup", "feedback.high", "feedback.daily") || seen[k] {
			return "events"
		}
		seen[k] = true
	}
	if len(c.Secret) > 512 {
		return "channel"
	}
	switch c.Kind {
	case "telegram":
		if !tokenPattern.MatchString(c.Token) || !chatPattern.MatchString(c.Chat) {
			return "telegram"
		}
	case "smtp":
		if !smtpHost.MatchString(c.Host) || !(c.Port == 465 || c.Port == 587 || c.Port == 25 || c.Port == 2525) || !oneOf(c.TLS, "tls", "starttls") || c.User == "" || strings.ContainsAny(c.User, "\r\n\x00") || c.Password == "" || len(c.Password) > 1024 || !validAddress(c.From) || !validAddress(c.To) {
			return "smtp"
		}
	default:
		u, err := url.Parse(c.URL)
		if err != nil || len(c.URL) > 2048 || u.Scheme != "https" || u.Hostname() == "" || u.User != nil || u.Fragment != "" || strings.ContainsAny(c.URL, "\r\n") {
			return "endpoint"
		}
		host := strings.ToLower(u.Hostname())
		if c.Kind != "webhook" && u.Port() != "" && u.Port() != "443" {
			return "endpoint"
		}
		if ip := net.ParseIP(host); ip != nil && !publicIP(ip) {
			return "blocked"
		}
		switch c.Kind {
		case "feishu":
			if !oneOf(host, "open.feishu.cn", "open.larksuite.com") || !strings.HasPrefix(u.Path, "/open-apis/bot/v2/hook/") || strings.HasSuffix(u.Path, "/") {
				return "endpoint"
			}
		case "dingtalk":
			if host != "oapi.dingtalk.com" || u.Path != "/robot/send" || u.Query().Get("access_token") == "" {
				return "endpoint"
			}
		case "wecom":
			if host != "qyapi.weixin.qq.com" || u.Path != "/cgi-bin/webhook/send" || u.Query().Get("key") == "" {
				return "endpoint"
			}
		case "slack":
			if host != "hooks.slack.com" || !strings.HasPrefix(u.Path, "/services/") {
				return "endpoint"
			}
		case "discord":
			if !oneOf(host, "discord.com", "discordapp.com") || !strings.HasPrefix(u.Path, "/api/webhooks/") {
				return "endpoint"
			}
		}
	}
	return ""
}
func (s *server) channels(w http.ResponseWriter, r *http.Request) {
	rows, err := s.db.Query(`SELECT id,kind,revision,config,last_at,last_result,
 (SELECT count(*) FROM deliveries WHERE channel=channels.id AND attempts<6),
 (SELECT count(*) FROM deliveries WHERE channel=channels.id AND attempts>=6)
 FROM channels ORDER BY id`)
	if handled(w, err) {
		return
	}
	defer rows.Close()
	list := []obj{}
	for rows.Next() {
		var id, rev, at int64
		var kind, result string
		var raw []byte
		var pending, failed int
		if handled(w, rows.Scan(&id, &kind, &rev, &raw, &at, &result, &pending, &failed)) {
			return
		}
		c, err := s.notifications.open(kind, raw)
		if err != nil {
			c = channel{Kind: kind, Name: kind}
			result = "locked"
		}
		c.ID = id
		c.Revision = rev
		signed := c.Secret != ""
		c.URL = ""
		c.Secret = ""
		c.Token = ""
		c.Password = ""
		list = append(list, obj{"config": c, "signed": signed, "at": at, "result": result, "failed": failed, "pending": pending})
	}
	if handled(w, rows.Err()) {
		return
	}
	reply(w, 200, obj{"channels": list, "legacy": s.hook != "", "linked": s.origin != "", "paused": s.pauseNotifications})
}
func (s *server) configureChannel(w http.ResponseWriter, r *http.Request) {
	var in struct {
		channel
		ClearSecret bool `json:"clearSecret"`
		Saved       bool `json:"saved"`
	}
	if !readJSON(w, r, &in, 16384) {
		return
	}
	c := in.channel
	test := r.URL.Path == "/api/admin/channels/test"
	if test && s.pauseNotifications {
		fail(w, 409, "notifications_paused")
		return
	}
	if test && !s.allow(w, r, "channel-test", 20) {
		return
	}
	var old channel
	if c.ID != 0 {
		var kind string
		var raw []byte
		var rev int64
		if handled(w, s.db.QueryRow("SELECT kind,config,revision FROM channels WHERE id=?", c.ID).Scan(&kind, &raw, &rev)) {
			return
		}
		if c.Revision != rev {
			fail(w, 409, "conflict")
			return
		}
		var err error
		old, err = s.notifications.open(kind, raw)
		if err != nil {
			fail(w, 409, "locked")
			return
		}
		old.ID = c.ID
		old.Revision = rev
		if in.Saved && test {
			c = old
		}
		if c.Kind != kind {
			fail(w, 400, "channel")
			return
		}
		if c.URL == "" {
			c.URL = old.URL
		}
		if c.Token == "" {
			c.Token = old.Token
		}
		if c.Secret == "" && !in.ClearSecret {
			c.Secret = old.Secret
		}
		if c.Kind == "smtp" && c.Password == "" {
			if c.Host != old.Host || c.Port != old.Port || c.User != old.User || c.TLS != old.TLS {
				fail(w, 400, "password")
				return
			}
			c.Password = old.Password
		}
	}
	if code := c.validate(); code != "" {
		fail(w, 400, code)
		return
	}
	if c.Project != "" {
		var n int
		if handled(w, s.db.QueryRow("SELECT count(*) FROM projects WHERE slug=?", c.Project).Scan(&n)) {
			return
		}
		if n == 0 {
			fail(w, 400, "project")
			return
		}
	}
	if test {
		event := notification{Event: "notification.test", Project: c.Project, Time: time.Now().UnixMilli(), Link: s.origin}
		result := s.notifications.send(r.Context(), c, event, "test-"+rand.Text())
		if in.Saved && c.ID > 0 {
			_, err := s.db.Exec("UPDATE channels SET last_result=?,last_at=? WHERE id=? AND revision=?", result, event.Time, c.ID, c.Revision)
			if handled(w, err) {
				return
			}
		}
		reply(w, 200, obj{"ok": result == "ok", "result": result})
		return
	}
	c.Revision = old.Revision + 1
	data, err := s.notifications.seal(c)
	if handled(w, err) {
		return
	}
	events, _ := json.Marshal(c.Events)
	tx, err := s.db.BeginTx(r.Context(), nil)
	if handled(w, err) {
		return
	}
	defer tx.Rollback()
	// A newly enabled digest should wait for the next 09:00, not send immediately.
	lastDay := ""
	if c.Enabled && slices.Contains(c.Events, "feedback.daily") && (!old.Enabled || !slices.Contains(old.Events, "feedback.daily") || old.Project != c.Project) {
		local := time.Now().In(time.FixedZone("local", c.Offset*60))
		if local.Hour() >= 9 {
			lastDay = local.Format(time.DateOnly)
		}
	}
	if c.ID == 0 {
		var count int
		if handled(w, tx.QueryRow("SELECT count(*) FROM channels").Scan(&count)) {
			return
		}
		if count >= 64 {
			fail(w, 409, "capacity")
			return
		}
		result, err := tx.Exec("INSERT INTO channels(kind,revision,config,enabled,project,events,offset) VALUES(?,1,?,?,?,?,?)", c.Kind, data, c.Enabled, c.Project, string(events), c.Offset)
		if handled(w, err) {
			return
		}
		c.ID, err = result.LastInsertId()
		if handled(w, err) {
			return
		}
	} else {
		// Never forward an old backlog to a newly configured destination.
		reset := c.URL != old.URL || c.Token != old.Token || c.Chat != old.Chat || c.To != old.To || c.Host != old.Host || c.From != old.From || c.User != old.User || c.Project != old.Project || !c.Enabled
		res, err := tx.Exec(`UPDATE channels SET revision=?,config=?,enabled=?,project=?,events=?,offset=?,last_at=0,last_result='' WHERE id=? AND revision=?`, c.Revision, data, c.Enabled, c.Project, string(events), c.Offset, c.ID, old.Revision)
		if handled(w, err) {
			return
		}
		if n, _ := res.RowsAffected(); n != 1 {
			fail(w, 409, "conflict")
			return
		}
		if _, err = tx.Exec("DELETE FROM deliveries WHERE channel=? AND (? OR event NOT IN (SELECT value FROM json_each(?)))", c.ID, reset, string(events)); handled(w, err) {
			return
		}
		if !old.Preview && c.Preview {
			if _, err = tx.Exec("UPDATE deliveries SET message=NULL WHERE channel=?", c.ID); handled(w, err) {
				return
			}
		}
	}
	if lastDay != "" {
		if _, err = tx.Exec("UPDATE channels SET last_day=? WHERE id=?", lastDay, c.ID); handled(w, err) {
			return
		}
	}
	if !handled(w, tx.Commit()) {
		reply(w, 200, obj{"id": c.ID, "revision": c.Revision})
	}
}
func (s *server) removeChannel(w http.ResponseWriter, r *http.Request) {
	result, err := s.db.Exec("DELETE FROM channels WHERE id=? AND revision=?", r.PathValue("id"), r.URL.Query().Get("revision"))
	if handled(w, err) {
		return
	}
	if n, _ := result.RowsAffected(); n != 1 {
		fail(w, 409, "conflict")
		return
	}
	reply(w, 200, obj{"ok": true})
}
func (s *server) retryChannel(w http.ResponseWriter, r *http.Request) {
	res, err := s.db.Exec("UPDATE deliveries SET attempts=0,due=0 WHERE channel=? AND attempts>=6", r.PathValue("id"))
	if handled(w, err) {
		return
	}
	n, _ := res.RowsAffected()
	reply(w, 200, obj{"queued": n})
}
