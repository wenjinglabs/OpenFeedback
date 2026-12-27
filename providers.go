package main

import (
	"bytes"
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/netip"
	"net/url"
	"strconv"
	"strings"
	"time"
)

var blockedAddress = errors.New("private destination")
var reservedNetworks = []netip.Prefix{
	netip.MustParsePrefix("100.64.0.0/10"), netip.MustParsePrefix("192.0.0.0/24"), netip.MustParsePrefix("192.0.2.0/24"),
	netip.MustParsePrefix("192.88.99.0/24"), netip.MustParsePrefix("198.18.0.0/15"), netip.MustParsePrefix("198.51.100.0/24"),
	netip.MustParsePrefix("203.0.113.0/24"), netip.MustParsePrefix("240.0.0.0/4"), netip.MustParsePrefix("2001::/23"),
	netip.MustParsePrefix("2001:db8::/32"), netip.MustParsePrefix("2002::/16"), netip.MustParsePrefix("3fff::/20"),
}

func publicIP(ip net.IP) bool {
	a, ok := netip.AddrFromSlice(ip)
	a = a.Unmap()
	if !ok || !a.IsGlobalUnicast() || a.IsPrivate() || a.IsLoopback() {
		return false
	}
	if a.Is6() && a.As16()[0]&0xe0 != 0x20 {
		return false
	}
	for _, p := range reservedNetworks {
		if p.Contains(a) {
			return false
		}
	}
	return true
}

// Resolve at dial time, then connect directly to the checked IP. TLS still
// verifies the original hostname. No redirects or proxy environment variables.
func publicDial(ctx context.Context, network, addr string) (net.Conn, error) {
	host, port, err := net.SplitHostPort(addr)
	if err != nil {
		return nil, err
	}
	ips, err := net.DefaultResolver.LookupIPAddr(ctx, host)
	if err != nil {
		return nil, err
	}
	for _, ip := range ips {
		if ip.Zone != "" || !publicIP(ip.IP) {
			return nil, blockedAddress
		}
	}
	d := net.Dialer{Timeout: 4 * time.Second}
	for _, ip := range ips {
		conn, e := d.DialContext(ctx, network, net.JoinHostPort(ip.IP.String(), port))
		if e == nil {
			return conn, nil
		}
		err = e
	}
	if err == nil {
		err = blockedAddress
	}
	return nil, err
}

func (e notification) message(lang string) (string, string) {
	zh := lang != "en"
	label := map[string]string{"notification.test": "Test notification", "feedback.created": "New feedback", "feedback.followup": "New follow-up", "feedback.high": "High priority", "feedback.daily": "Daily digest"}[e.Event]
	if zh {
		label = map[string]string{"notification.test": "测试通知", "feedback.created": "收到新反馈", "feedback.followup": "用户追加了反馈", "feedback.high": "已标记为高优先级", "feedback.daily": "反馈日报"}[e.Event]
	}
	subject := "[OpenFeedback] " + label
	if e.Project != "" {
		subject += " · " + e.Project
	}
	if e.ID != 0 {
		subject += fmt.Sprintf(" #%d", e.ID)
	}
	body := subject
	if e.Event == "notification.test" {
		if zh {
			body += "\n通知渠道已连通。这是一条测试消息。"
		} else {
			body += "\nYour notification channel is connected. This is a test."
		}
	}
	if d := e.Digest; d != nil {
		format := "\n%s · %d new · %d currently open"
		if zh {
			format = "\n%s 新增 %d 条，当前未解决 %d 条"
		}
		body += fmt.Sprintf(format, d.Date, d.Created, d.Waiting)
	}
	if e.Preview != "" {
		// Treat user content as untrusted text, never as mentions or rich markup.
		body += "\n" + strings.NewReplacer("<", "＜", ">", "＞", "@", "＠").Replace(strings.Join(strings.Fields(e.Preview), " "))
	}
	if e.Link != "" {
		body += "\n" + e.Link
	}
	return subject, body
}
func sign(key, data string) []byte {
	mac := hmac.New(sha256.New, []byte(key))
	mac.Write([]byte(data))
	return mac.Sum(nil)
}
func buildRequest(ctx context.Context, c channel, e notification, delivery string, now time.Time) (*http.Request, error) {
	dest := c.URL
	_, text := e.message(c.Language)
	var payload any
	switch c.Kind {
	case "feishu":
		data := obj{"msg_type": "text", "content": obj{"text": text}}
		if c.Secret != "" {
			stamp := strconv.FormatInt(now.Unix(), 10)
			data["timestamp"] = stamp
			data["sign"] = base64.StdEncoding.EncodeToString(sign(stamp+"\n"+c.Secret, ""))
		}
		payload = data
	case "wecom", "dingtalk":
		payload = obj{"msgtype": "text", "text": obj{"content": text}}
		if c.Kind == "dingtalk" && c.Secret != "" {
			u, err := url.Parse(dest)
			if err != nil {
				return nil, err
			}
			stamp := strconv.FormatInt(now.UnixMilli(), 10)
			q := u.Query()
			q.Set("timestamp", stamp)
			q.Set("sign", base64.StdEncoding.EncodeToString(sign(c.Secret, stamp+"\n"+c.Secret)))
			u.RawQuery = q.Encode()
			dest = u.String()
		}
	case "telegram":
		dest = "https://api.telegram.org/bot" + c.Token + "/sendMessage"
		payload = obj{"chat_id": c.Chat, "text": text, "link_preview_options": obj{"is_disabled": true}}
	case "slack":
		payload = obj{"text": text, "unfurl_links": false, "unfurl_media": false, "mrkdwn": false}
	case "discord":
		payload = obj{"content": text, "allowed_mentions": obj{"parse": []string{}}, "flags": 4}
	case "webhook":
		payload = e
	default:
		return nil, errors.New("unknown provider")
	}
	raw, err := json.Marshal(payload)
	if err != nil {
		return nil, err
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, dest, bytes.NewReader(raw))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/json")
	if c.Kind == "webhook" {
		req.Header.Set("X-OpenFeedback-Delivery", delivery)
		if c.Secret != "" {
			req.Header.Set("X-OpenFeedback-Signature", "sha256="+hex.EncodeToString(sign(c.Secret, string(raw))))
		}
	}
	return req, nil
}
func networkCode(err error) string {
	if errors.Is(err, blockedAddress) {
		return "blocked"
	}
	var n net.Error
	if errors.As(err, &n) && n.Timeout() {
		return "timeout"
	}
	return "network"
}
func (n *notificationService) send(ctx context.Context, c channel, e notification, delivery string) string {
	ctx, cancel := context.WithTimeout(ctx, 12*time.Second)
	defer cancel()
	if c.Kind == "smtp" {
		return n.sendMail(ctx, c, e)
	}
	req, err := buildRequest(ctx, c, e, delivery, time.Now())
	if err != nil {
		return "endpoint"
	}
	res, err := n.http.Do(req)
	if err != nil {
		return networkCode(err)
	}
	defer res.Body.Close()
	if res.StatusCode < 200 || res.StatusCode >= 300 {
		return fmt.Sprintf("http_%d", res.StatusCode)
	}
	if c.Kind == "webhook" || c.Kind == "discord" {
		return "ok"
	}
	raw, err := io.ReadAll(io.LimitReader(res.Body, 65536))
	if err != nil {
		return "network"
	}
	if c.Kind == "slack" {
		if strings.TrimSpace(string(raw)) == "ok" {
			return "ok"
		}
		return "rejected"
	}
	// Several bot APIs return HTTP 200 for application errors. Store numeric
	// status codes only. Provider text can contain the URL or echoed user data.
	var result struct {
		Code      *int  `json:"code"`
		Legacy    *int  `json:"StatusCode"`
		ErrCode   *int  `json:"errcode"`
		OK        *bool `json:"ok"`
		ErrorCode *int  `json:"error_code"`
	}
	if json.Unmarshal(raw, &result) != nil {
		return "response"
	}
	var code *int
	switch c.Kind {
	case "feishu":
		code = result.Code
		if code == nil {
			code = result.Legacy
		}
	case "telegram":
		if result.OK != nil && *result.OK {
			return "ok"
		}
		code = result.ErrorCode
		if code == nil || *code == 0 {
			return "rejected"
		}
	default:
		code = result.ErrCode
	}
	if code == nil {
		return "response"
	}
	if *code != 0 {
		return fmt.Sprintf("provider_%d", *code)
	}
	return "ok"
}
