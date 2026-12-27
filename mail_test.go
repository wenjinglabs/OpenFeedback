package main

import (
	"bufio"
	"context"
	"crypto/tls"
	"crypto/x509"
	"encoding/base64"
	"fmt"
	"net"
	"net/http/httptest"
	"net/textproto"
	"strings"
	"testing"
	"time"
)

func TestSMTP(t *testing.T) {
	certServer := httptest.NewTLSServer(nil)
	defer certServer.Close()
	roots := x509.NewCertPool()
	roots.AddCert(certServer.Certificate())
	for _, mode := range []string{"tls", "starttls"} {
		t.Run(mode, func(t *testing.T) {
			f := setup(t)
			c := exampleChannel("smtp")
			c.TLS = mode
			if mode == "starttls" {
				c.Port = 587
			}
			ln, err := net.Listen("tcp", "127.0.0.1:0")
			if err != nil {
				t.Fatal(err)
			}
			defer ln.Close()
			f.notifications.smtpTLS.RootCAs = roots
			c.Host = certServer.Certificate().DNSNames[0]
			f.notifications.dial = func(ctx context.Context, network, address string) (net.Conn, error) {
				if address != fmt.Sprintf("%s:%d", c.Host, c.Port) {
					t.Error("wrong SMTP host")
				}
				return (&net.Dialer{}).DialContext(ctx, network, ln.Addr().String())
			}
			done := make(chan error, 1)
			go func() { done <- acceptMail(ln, c, certServer.TLS) }()
			response := f.do(t, "POST", channelsURL+"/test", c, 200)
			if !strings.Contains(response.Body.String(), `"ok":true`) {
				t.Error(response.Body.String())
			}
			select {
			case err := <-done:
				if err != nil {
					t.Fatal(err)
				}
			case <-time.After(6 * time.Second):
				t.Fatal("SMTP timeout")
			}
		})
	}
}
func acceptMail(ln net.Listener, c channel, config *tls.Config) error {
	conn, err := ln.Accept()
	if err != nil {
		return err
	}
	defer conn.Close()
	conn.SetDeadline(time.Now().Add(5 * time.Second))
	if c.TLS == "tls" {
		conn = tls.Server(conn, config)
	}
	read := textproto.NewReader(bufio.NewReader(conn))
	send := func(s string) { fmt.Fprint(conn, s+"\r\n") }
	send("220 local test")
	if c.TLS == "starttls" {
		if line, _ := read.ReadLine(); !strings.HasPrefix(line, "EHLO ") {
			return fmt.Errorf("expected EHLO")
		}
		send("250-localhost\r\n250 STARTTLS")
		if line, _ := read.ReadLine(); line != "STARTTLS" {
			return fmt.Errorf("must upgrade before authentication")
		}
		send("220 begin TLS")
		conn = tls.Server(conn, config)
		read = textproto.NewReader(bufio.NewReader(conn))
	}
	if line, _ := read.ReadLine(); !strings.HasPrefix(line, "EHLO ") {
		return fmt.Errorf("expected secure EHLO")
	}
	if c.TLS == "starttls" {
		send("250-localhost\r\n250 AUTH PLAIN")
		line, _ := read.ReadLine()
		if line != "AUTH PLAIN "+base64.StdEncoding.EncodeToString([]byte("\x00"+c.User+"\x00"+c.Password)) {
			return fmt.Errorf("PLAIN mismatch")
		}
	} else {
		send("250-localhost\r\n250 AUTH LOGIN")
		if line, _ := read.ReadLine(); line != "AUTH LOGIN" {
			return fmt.Errorf("expected LOGIN")
		}
		for _, value := range []string{c.User, c.Password} {
			send("334 YWJj")
			if line, _ := read.ReadLine(); line != base64.StdEncoding.EncodeToString([]byte(value)) {
				return fmt.Errorf("LOGIN mismatch")
			}
		}
	}
	send("235 ok")
	for _, command := range []string{"MAIL FROM:<" + c.From + ">", "RCPT TO:<" + c.To + ">"} {
		if line, _ := read.ReadLine(); line != command {
			return fmt.Errorf("wrong envelope")
		}
		send("250 ok")
	}
	if line, _ := read.ReadLine(); line != "DATA" {
		return fmt.Errorf("expected DATA")
	}
	send("354 send body")
	msg, err := read.ReadDotBytes()
	if err != nil {
		return err
	}
	parts := strings.SplitN(string(msg), "\n\n", 2)
	if len(parts) != 2 || !strings.Contains(parts[0], "Subject: [OpenFeedback] Test notification") {
		return fmt.Errorf("wrong headers")
	}
	raw, err := base64.StdEncoding.DecodeString(parts[1])
	if err != nil || !strings.Contains(string(raw), "connected") {
		return fmt.Errorf("wrong body")
	}
	send("250 accepted")
	read.ReadLine()
	send("221 bye")
	return nil
}
