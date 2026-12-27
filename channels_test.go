package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"io"
	"net"
	"net/http"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

type fakeTransport func(*http.Request) (*http.Response, error)

func (f fakeTransport) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }
func response(body string) *http.Response {
	return &http.Response{StatusCode: 200, Body: io.NopCloser(strings.NewReader(body)), Header: http.Header{}}
}

const channelsURL = "/api/admin/channels"

func exampleChannel(k string) channel {
	c := channel{Kind: k, Name: "Demo", Enabled: true, Events: []string{"feedback.created", "feedback.followup", "feedback.high", "feedback.daily"}, Offset: 480, Language: "en"}
	switch k {
	case "feishu":
		c.URL = "https://open.feishu.cn/open-apis/bot/v2/hook/sample"
		c.Secret = "example"
	case "wecom":
		c.URL = "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=example"
	case "dingtalk":
		c.URL = "https://oapi.dingtalk.com/robot/send?access_token=example"
		c.Secret = "example"
	case "telegram":
		c.Token = "12345:" + strings.Repeat("a", 20)
		c.Chat = "-23456"
	case "discord":
		c.URL = "https://discord.com/api/webhooks/123/sample"
	case "slack":
		c.URL = "https://hooks.slack.com/services/test/sample"
	case "webhook":
		c.URL = "https://receiver.example.com/incoming"
		c.Secret = "example"
	case "smtp":
		c.Host = "smtp.example.com"
		c.Port = 465
		c.TLS = "tls"
		c.User = "sender@example.com"
		c.From = c.User
		c.To = "team@example.com"
		c.Password = "demo only"
	}
	return c
}
func TestProviders(t *testing.T) {
	for _, kind := range []string{"feishu", "wecom", "dingtalk", "telegram", "discord", "slack", "webhook"} {
		t.Run(kind, func(t *testing.T) {
			f := setup(t)
			c := exampleChannel(kind)
			n := f.notifications
			calls := 0
			n.http.Transport = fakeTransport(func(r *http.Request) (*http.Response, error) {
				calls++
				if r.Method != "POST" || r.Header.Get("Content-Type") != "application/json" {
					t.Error("bad request")
				}
				data, _ := io.ReadAll(r.Body)
				var body map[string]any
				if json.Unmarshal(data, &body) != nil {
					t.Fatal("bad json")
				}
				if calls == 1 && !bytes.Contains(data, []byte("test")) {
					t.Error("no test message")
				}
				if calls == 2 && (!bytes.Contains(data, []byte("notes")) || bytes.Contains(data, []byte("Sync issue")) || bytes.Contains(data, []byte(f.code)) || bytes.Contains(data, []byte("private-contact"))) {
					t.Error("incorrect event privacy")
				}
				switch kind {
				case "feishu":
					if body["msg_type"] != "text" || body["content"].(map[string]any)["text"] == nil || body["sign"] == nil || body["timestamp"] == nil {
						t.Error("feishu")
					}
					return response(`{"code":0}`), nil
				case "dingtalk", "wecom":
					if body["msgtype"] != "text" || body["text"].(map[string]any)["content"] == nil {
						t.Error("group bot")
					}
					if kind == "dingtalk" && r.URL.Query().Get("sign") == "" {
						t.Error("missing signature")
					}
					return response(`{"errcode":0}`), nil
				case "telegram":
					if body["chat_id"] != c.Chat || r.URL.Host != "api.telegram.org" || !strings.HasSuffix(r.URL.Path, "/sendMessage") {
						t.Error("telegram")
					}
					return response(`{"ok":true}`), nil
				case "slack":
					if body["text"] == nil {
						t.Error("slack")
					}
					return response("ok"), nil
				case "discord":
					if body["content"] == nil || body["allowed_mentions"] == nil {
						t.Error("discord")
					}
					return response(""), nil
				case "webhook":
					mac := hmac.New(sha256.New, []byte(c.Secret))
					mac.Write(data)
					if r.Header.Get("X-OpenFeedback-Signature") != "sha256="+hex.EncodeToString(mac.Sum(nil)) {
						t.Error("webhook signature")
					}
				}
				return response("{}"), nil
			})
			w := f.do(t, "POST", channelsURL+"/test", c, 200)
			if !strings.Contains(w.Body.String(), `"ok":true`) {
				t.Error(w.Body.String())
			}
			if !strings.Contains(f.do(t, "GET", channelsURL, nil, 200).Body.String(), `"channels":[]`) {
				t.Fatal("test should not save")
			}
			f.do(t, "POST", channelsURL, c, 200)
			f.create(t)
			f.sendNext(t.Context(), 1)
			f.do(t, "POST", channelsURL+"/test", obj{"id": 1, "revision": 1, "saved": true}, 200)
			if calls != 3 {
				t.Fatal("expected test, automatic delivery and saved test", calls)
			}
			list := f.do(t, "GET", channelsURL, nil, 200).Body.String()
			if !strings.Contains(list, `"result":"ok"`) || strings.Contains(list, `"url":`) || strings.Contains(list, `"token":`) || strings.Contains(list, `"secret":`) {
				t.Error("incorrect response")
			}
		})
	}
}
func TestBotSignatures(t *testing.T) {
	now := time.Unix(1700000000, 123000000)
	req, _ := buildRequest(t.Context(), exampleChannel("feishu"), notification{}, "", now)
	var body map[string]any
	json.NewDecoder(req.Body).Decode(&body)
	mac := hmac.New(sha256.New, []byte("1700000000\nexample"))
	if body["timestamp"] != "1700000000" || body["sign"] != base64.StdEncoding.EncodeToString(mac.Sum(nil)) {
		t.Error("bad Feishu signing")
	}
	req, _ = buildRequest(t.Context(), exampleChannel("dingtalk"), notification{}, "", now)
	q := req.URL.Query()
	mac = hmac.New(sha256.New, []byte("example"))
	mac.Write([]byte("1700000000123\nexample"))
	if q.Get("timestamp") != "1700000000123" || q.Get("sign") != base64.StdEncoding.EncodeToString(mac.Sum(nil)) || q.Get("access_token") != "example" {
		t.Error("bad DingTalk signing")
	}
}

func TestDeliveryIsolationAndPrivacy(t *testing.T) {
	f := setup(t)
	f.origin = "https://notes.example.com"
	c := exampleChannel("wecom")
	c.Project = "notes"
	f.do(t, "POST", channelsURL, c, 200)
	other := exampleChannel("webhook")
	other.Events = []string{"feedback.followup", "feedback.high"}
	other.Preview = true
	f.do(t, "POST", channelsURL, other, 200)
	f.do(t, "POST", "/api/admin/projects", obj{"slug": "other", "name": "Other"}, 200)
	f.create(t)
	f.do(t, "POST", "/api/projects/other/feedback", obj{"text": "skip"}, 201)
	f.do(t, "POST", "/api/thread", obj{"text": "user update"}, 200)
	f.do(t, "PATCH", ticketURL, obj{"revision": 2, "priority": "high", "note": true, "text": "never send me"}, 200)
	f.do(t, "PATCH", ticketURL, obj{"revision": 3, "priority": "high"}, 200)
	var count int
	f.db.QueryRow("SELECT count(*) FROM deliveries").Scan(&count)
	if count != 5 {
		t.Fatalf("expected 5 filtered events, got %d", count)
	}
	f.notifications.http.Transport = fakeTransport(func(r *http.Request) (*http.Response, error) {
		data, _ := io.ReadAll(r.Body)
		if !bytes.Contains(data, []byte("/?ticket=1")) || bytes.Contains(data, []byte("never send me")) {
			t.Error("wrong link or leaked note")
		}
		if r.URL.Host == "qyapi.weixin.qq.com" {
			return response(`{"errcode":93000,"errmsg":"do not echo"}`), nil
		}
		if !bytes.Contains(data, []byte("user update")) {
			t.Error("missing preview")
		}
		return response("ok"), nil
	})
	for range 6 {
		f.db.Exec("UPDATE deliveries SET due=0 WHERE channel=1 AND event='feedback.created'")
		f.sendNext(t.Context(), 1)
	}
	f.sendNext(t.Context(), 2)
	f.sendNext(t.Context(), 2)
	list := f.do(t, "GET", channelsURL, nil, 200).Body.String()
	if !strings.Contains(list, `"failed":1`) || !strings.Contains(list, "provider_93000") || strings.Contains(list, "do not echo") {
		t.Fatal("missing safe failure status")
	}
	f.do(t, "POST", channelsURL+"/1/retry", obj{}, 200)
	c.ID = 1
	c.Revision = 1
	c.Enabled = false
	c.URL = ""
	f.do(t, "POST", channelsURL, c, 200)
	f.do(t, "POST", channelsURL, c, 409)
	f.db.QueryRow("SELECT count(*) FROM deliveries").Scan(&count)
	if count != 0 {
		t.Error("stale jobs not removed")
	}
	f.do(t, "DELETE", channelsURL+"/1?revision=2", nil, 200)
}
func TestDailyAndRedaction(t *testing.T) {
	f := setup(t)
	c := exampleChannel("smtp")
	f.do(t, "POST", channelsURL, c, 200)
	var data []byte
	f.db.QueryRow("SELECT config FROM channels").Scan(&data)
	if bytes.Contains(data, []byte(c.Password)) || bytes.Contains(data, []byte(c.To)) {
		t.Error("configuration not encrypted")
	}
	if strings.Contains(f.do(t, "GET", channelsURL, nil, 200).Body.String(), c.Password) {
		t.Error("exposed password")
	}
	c.ID = 1
	c.Revision = 1
	c.Password = ""
	c.Host = "new.example.com"
	f.do(t, "POST", channelsURL, c, 400)
	c.Host = "smtp.example.com"
	f.do(t, "POST", channelsURL, c, 200)
	f.db.Exec("UPDATE channels SET last_day='2026-03-01'")
	for _, hour := range []int{0, 1, 8} {
		now := time.Date(2026, 3, 2, hour, 0, 0, 0, time.UTC)
		if err := f.daily(now); err != nil {
			t.Fatal(err)
		}
		var n int
		f.db.QueryRow("SELECT count(*) FROM deliveries WHERE digest LIKE '%2026-03-01%'").Scan(&n)
		if (hour == 0 && n != 0) || (hour > 0 && n != 1) {
			t.Fatalf("wrong digest schedule %d %d", hour, n)
		}
	}
}
func TestKeyAndMigration(t *testing.T) {
	path := filepath.Join(t.TempDir(), "feedback.db")
	s, err := openServer(path, "initial")
	if err != nil {
		t.Fatal(err)
	}
	_, err = s.db.Exec("INSERT INTO projects(slug,name,color,prompt) VALUES('demo','Demo','blue','');DROP TABLE deliveries;DROP TABLE channels;PRAGMA user_version=1;")
	if err != nil {
		t.Fatal(err)
	}
	s.db.Close()
	s, err = openServer(path, "rotated")
	if err != nil {
		t.Fatal(err)
	}
	var name string
	if err = s.db.QueryRow("SELECT name FROM projects").Scan(&name); err != nil || name != "Demo" {
		t.Fatal("upgrade failed")
	}
	conf := exampleChannel("feishu")
	sealed, _ := s.notifications.seal(conf)
	s.db.Close()
	s, err = openServer(path, "next")
	if err != nil {
		t.Fatal(err)
	}
	defer s.db.Close()
	decoded, err := s.notifications.open("feishu", sealed)
	if err != nil || decoded.URL != conf.URL {
		t.Error("lost settings after restart")
	}
}
func TestPauseSuppressesTests(t *testing.T) {
	f := setup(t)
	f.pauseNotifications = true
	f.notifications.http.Transport = fakeTransport(func(r *http.Request) (*http.Response, error) {
		t.Fatal("paused mode must not send")
		return nil, nil
	})
	f.do(t, "POST", channelsURL+"/test", exampleChannel("feishu"), 409)
}
func TestNotificationValidation(t *testing.T) {
	f := setup(t)
	for _, ip := range []string{"127.0.0.1", "10.1.1.1", "::1", "169.254.1.1", "::ffff:192.168.0.1", "fc00::1", "100.64.0.1"} {
		if publicIP(net.ParseIP(ip)) {
			t.Error("not public", ip)
		}
	}
	for _, addr := range []string{"https://127.0.0.1/", "http://example.com", "https://[::1]/"} {
		c := exampleChannel("webhook")
		c.URL = addr
		f.do(t, "POST", channelsURL+"/test", c, 400)
	}
	c := exampleChannel("feishu")
	c.URL = "https://example.com"
	f.do(t, "POST", channelsURL, c, 400)
	c = exampleChannel("smtp")
	c.To = "recipient@example.com\r\nBcc: test@example.com"
	f.do(t, "POST", channelsURL, c, 400)
	f.cookie = nil
	f.do(t, "GET", channelsURL, nil, 401)
	f.do(t, "POST", channelsURL+"/test", c, 401)
}

func TestBackgroundQueue(t *testing.T) {
	f := setup(t)
	c := exampleChannel("feishu")
	c.Events = []string{"feedback.created"}
	f.do(t, "POST", channelsURL, c, 200)
	c = exampleChannel("webhook")
	c.Events = []string{"feedback.created"}
	f.do(t, "POST", channelsURL, c, 200)
	started := make(chan struct{}, 1)
	delivered := make(chan struct{}, 1)
	release := make(chan struct{})
	f.notifications.http.Transport = fakeTransport(func(req *http.Request) (*http.Response, error) {
		if req.URL.Host == "open.feishu.cn" {
			started <- struct{}{}
			<-release
			return response(`{"code":0}`), nil
		}
		delivered <- struct{}{}
		return response("{}"), nil
	})
	f.create(t)
	ctx, cancel := context.WithCancel(t.Context())
	defer cancel()
	finished := make(chan struct{})
	go func() { f.runNotifications(ctx); close(finished) }()
	select {
	case <-started:
	case <-time.After(4 * time.Second):
		t.Fatal("delivery never started")
	}
	select {
	case <-delivered:
	case <-time.After(3 * time.Second):
		t.Error("slow provider blocked another channel")
	}
	close(release)
	deadline := time.Now().Add(3 * time.Second)
	for {
		var pending int
		if err := f.db.QueryRow("SELECT count(*) FROM deliveries").Scan(&pending); err != nil {
			t.Fatal(err)
		}
		if pending == 0 {
			break
		}
		if time.Now().After(deadline) {
			t.Fatal("queue did not drain")
		}
		time.Sleep(10 * time.Millisecond)
	}
	cancel()
	<-finished
}

func TestChannelChangeDoesNotForwardOldFeedback(t *testing.T) {
	f := setup(t)
	c := exampleChannel("webhook")
	f.do(t, "POST", channelsURL, c, 200)
	f.create(t)
	c.ID = 1
	c.Revision = 1
	c.URL = "https://other.example.com/events"
	f.do(t, "POST", channelsURL, c, 200)
	var count int
	f.db.QueryRow("SELECT count(*) FROM deliveries").Scan(&count)
	if count != 0 {
		t.Error("old data would be sent to a new target")
	}
	f.do(t, "POST", "/api/thread", obj{"text": "additional detail"}, 200)
	f.do(t, "DELETE", ticketURL+"?revision=2", nil, 200)
	f.db.QueryRow("SELECT count(*) FROM deliveries").Scan(&count)
	if count != 0 {
		t.Error("ticket deletion did not remove queued event")
	}
}
