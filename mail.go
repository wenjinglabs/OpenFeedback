package main

import (
	"context"
	"crypto/tls"
	"encoding/base64"
	"errors"
	"fmt"
	"io"
	"mime"
	"net"
	"net/smtp"
	"strconv"
	"strings"
	"time"
)

// Some mail providers advertise LOGIN without PLAIN. Both mechanisms are
// used only after a certificate-verified TLS handshake.
type loginAuth struct {
	user, password string
	step           int
}

func (a *loginAuth) Start(s *smtp.ServerInfo) (string, []byte, error) {
	if !s.TLS {
		return "", nil, errors.New("TLS required")
	}
	return "LOGIN", nil, nil
}
func (a *loginAuth) Next(_ []byte, more bool) ([]byte, error) {
	if !more {
		return nil, nil
	}
	a.step++
	switch a.step {
	case 1:
		return []byte(a.user), nil
	case 2:
		return []byte(a.password), nil
	}
	return nil, errors.New("unexpected LOGIN challenge")
}

func (n *notificationService) sendMail(ctx context.Context, c channel, e notification) string {
	conn, err := n.dial(ctx, "tcp", net.JoinHostPort(c.Host, strconv.Itoa(c.Port)))
	if err != nil {
		return networkCode(err)
	}
	defer conn.Close()
	stop := context.AfterFunc(ctx, func() { conn.Close() })
	defer stop()
	if deadline, ok := ctx.Deadline(); ok {
		conn.SetDeadline(deadline)
	}
	cfg := n.smtpTLS.Clone()
	cfg.ServerName = c.Host
	var wire net.Conn = conn
	if c.TLS == "tls" {
		secure := tls.Client(conn, cfg)
		if secure.HandshakeContext(ctx) != nil {
			return "smtp_tls"
		}
		wire = secure
	}
	client, err := smtp.NewClient(wire, c.Host)
	if err != nil {
		return "smtp_connect"
	}
	defer client.Close()
	if c.TLS == "starttls" {
		if ok, _ := client.Extension("STARTTLS"); !ok || client.StartTLS(cfg) != nil {
			return "smtp_tls"
		}
	}
	if _, ok := client.TLSConnectionState(); !ok {
		return "smtp_tls"
	}
	ok, methods := client.Extension("AUTH")
	if !ok {
		return "smtp_auth"
	}
	var auth smtp.Auth = smtp.PlainAuth("", c.User, c.Password, c.Host)
	if !strings.Contains(methods, "PLAIN") && strings.Contains(methods, "LOGIN") {
		auth = &loginAuth{user: c.User, password: c.Password}
	}
	if client.Auth(auth) != nil {
		return "smtp_auth"
	}
	if client.Mail(c.From) != nil || client.Rcpt(c.To) != nil {
		return "smtp_address"
	}
	w, err := client.Data()
	if err != nil {
		return "smtp_data"
	}
	subject, text := e.message(c.Language)
	header := fmt.Sprintf("From: %s\r\nTo: %s\r\nDate: %s\r\nSubject: %s\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n", c.From, c.To, time.Now().Format(time.RFC1123Z), mime.BEncoding.Encode("UTF-8", subject))
	if _, err = io.WriteString(w, header); err != nil {
		return "smtp_data"
	}
	data := base64.StdEncoding.EncodeToString([]byte(text))
	for len(data) > 0 {
		n := min(76, len(data))
		if _, err = io.WriteString(w, data[:n]+"\r\n"); err != nil {
			return "smtp_data"
		}
		data = data[n:]
	}
	if w.Close() != nil {
		return "smtp_data"
	}
	// The server has accepted DATA. A missing QUIT response must not duplicate it.
	client.Quit()
	return "ok"
}
