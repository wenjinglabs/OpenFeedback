//! Bounded, TLS-only SMTP submission with PLAIN or LOGIN authentication.
use crate::{ApiResult, Error, channels::Channel, delivery::Event, now, providers};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader},
    net::TcpStream,
    time::timeout,
};

use tokio_rustls::{
    TlsConnector,
    rustls::{ClientConfig, RootCertStore, pki_types::ServerName},
};

type Outcome<T = ()> = Result<T, &'static str>;

fn hostname(s: &str) -> bool {
    (3..=253).contains(&s.len())
        && s.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

fn mailbox(s: &str) -> bool {
    s.len() <= 254
        && s.split_once('@').is_some_and(|(local, host)| {
            hostname(host)
                && !local.is_empty()
                && local.len() <= 64
                && !local.starts_with('.')
                && !local.ends_with('.')
                && !local.contains("..")
                && local
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+-/=?^_`{|}~".contains(&b))
        })
}

pub fn validate(c: &Channel) -> ApiResult<()> {
    if !hostname(&c.host)
        || !matches!(c.port, 465 | 587 | 25 | 2525)
        || !matches!(c.tls.as_str(), "tls" | "starttls")
        || c.user.is_empty()
        || c.user.contains(['\r', '\n', '\0'])
        || c.password.is_empty()
        || c.password.len() > 1024
        || c.password.contains('\0')
        || !mailbox(&c.from)
        || !mailbox(&c.to)
    {
        return Err(Error::bad("smtp"));
    }
    Ok(())
}

struct Smtp<S>(BufReader<S>);
impl<S: AsyncRead + AsyncWrite + Unpin> Smtp<S> {
    async fn expect(&mut self, codes: &[u16], err: &'static str) -> Outcome<String> {
        let mut lines = String::new();
        for _ in 0..64 {
            let mut line = String::new();
            (&mut self.0)
                .take(2048)
                .read_line(&mut line)
                .await
                .map_err(|_| err)?;
            if !line.ends_with('\n')
                || !line
                    .get(..3)
                    .and_then(|s| s.parse().ok())
                    .is_some_and(|n| codes.contains(&n))
            {
                return Err(err);
            }
            lines.push_str(line.get(4..).unwrap_or_default());
            if line.as_bytes().get(3) != Some(&b'-') {
                return Ok(lines.to_ascii_uppercase());
            }
        }
        Err(err)
    }

    async fn command(&mut self, line: &str, codes: &[u16], err: &'static str) -> Outcome<String> {
        self.0
            .get_mut()
            .write_all(format!("{line}\r\n").as_bytes())
            .await
            .map_err(|_| err)?;
        self.0.get_mut().flush().await.map_err(|_| err)?;
        self.expect(codes, err).await
    }

    async fn deliver(&mut self, c: &Channel, event: &Event) -> Outcome {
        let ext = self
            .command("EHLO localhost", &[250], "smtp_connect")
            .await?;
        let methods = ext
            .lines()
            .find_map(|l| l.strip_prefix("AUTH "))
            .ok_or("smtp_auth")?;
        if methods.split_whitespace().any(|m| m == "PLAIN") {
            let auth = STANDARD.encode(format!("\0{}\0{}", c.user, c.password));
            self.command(&format!("AUTH PLAIN {auth}"), &[235], "smtp_auth")
                .await?;
        } else if methods.split_whitespace().any(|m| m == "LOGIN") {
            self.command("AUTH LOGIN", &[334], "smtp_auth").await?;
            self.command(&STANDARD.encode(&c.user), &[334], "smtp_auth")
                .await?;
            self.command(&STANDARD.encode(&c.password), &[235], "smtp_auth")
                .await?;
        } else {
            return Err("smtp_auth");
        }
        self.command(&format!("MAIL FROM:<{}>", c.from), &[250], "smtp_address")
            .await?;
        self.command(&format!("RCPT TO:<{}>", c.to), &[250, 251], "smtp_address")
            .await?;
        self.command("DATA", &[354], "smtp_data").await?;
        self.command(&mime(c, event), &[250], "smtp_data").await?;
        // Once the server accepts DATA a lost QUIT must not cause a duplicate.
        let _ = self.0.get_mut().write_all(b"QUIT\r\n").await;
        Ok(())
    }
}

fn mime(c: &Channel, event: &Event) -> String {
    let (subject, text) = event.message(&c.language);
    let date = chrono::DateTime::from_timestamp_millis(now())
        .unwrap()
        .to_rfc2822();
    let mut words = vec![];
    let mut part = String::new();
    for ch in subject.chars() {
        if part.len() + ch.len_utf8() > 42 {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&part)));
            part.clear()
        }
        part.push(ch);
    }
    words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(part)));
    let mut msg = format!(
        "From: {}\r\nTo: {}\r\nDate: {date}\r\nSubject: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",
        c.from,
        c.to,
        words.join("\r\n ")
    );
    for line in STANDARD.encode(text).as_bytes().chunks(76) {
        msg.push_str(std::str::from_utf8(line).unwrap());
        msg.push_str("\r\n")
    }
    msg.push('.');
    msg
}

// Match reqwest's ring backend on all six release targets.
#[expect(
    deprecated,
    reason = "rustls 0.23 flags ring for its lack of post-quantum suites"
)]
pub(crate) fn tls_provider() -> Arc<tokio_rustls::rustls::crypto::CryptoProvider> {
    Arc::new(tokio_rustls::rustls::crypto::ring::default_provider())
}

pub async fn send(c: &Channel, event: &Event) -> Outcome {
    validate(c).map_err(|_| "smtp_address")?;
    let addrs = providers::resolve(&c.host, c.port).await?;
    let stream = timeout(Duration::from_secs(6), TcpStream::connect(addrs.as_slice()))
        .await
        .map_err(|_| "timeout")?
        .map_err(|_| "network")?;
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = ClientConfig::builder_with_provider(tls_provider())
        .with_safe_default_protocol_versions()
        .map_err(|_| "smtp_tls")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    submit(stream, c, event, tls).await
}

async fn submit(stream: TcpStream, c: &Channel, event: &Event, tls: ClientConfig) -> Outcome {
    let stream = if c.tls == "starttls" {
        let mut plain = Smtp(BufReader::new(stream));
        plain.expect(&[220], "smtp_connect").await?;
        let caps = plain.command("EHLO localhost", &[250], "smtp_tls").await?;
        if !caps.split_whitespace().any(|k| k == "STARTTLS") {
            return Err("smtp_tls");
        }
        plain.command("STARTTLS", &[220], "smtp_tls").await?;
        if !plain.0.buffer().is_empty() {
            return Err("smtp_tls");
        }
        plain.0.into_inner()
    } else {
        stream
    };
    let name = ServerName::try_from(c.host.clone()).map_err(|_| "smtp_tls")?;
    let wire = TlsConnector::from(Arc::new(tls))
        .connect(name, stream)
        .await
        .map_err(|_| "smtp_tls")?;
    let mut client = Smtp(BufReader::new(wire));
    if c.tls == "tls" {
        client.expect(&[220], "smtp_connect").await?;
    }
    client.deliver(c, event).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn line<S: AsyncRead + Unpin>(reader: &mut BufReader<S>) -> String {
        let mut line = String::new();
        assert_ne!(reader.read_line(&mut line).await.unwrap(), 0);
        line.trim_end().into()
    }

    async fn reply<S: AsyncRead + AsyncWrite + Unpin>(wire: &mut BufReader<S>, msg: &str) {
        wire.get_mut().write_all(msg.as_bytes()).await.unwrap();
        wire.get_mut().flush().await.unwrap();
    }

    async fn exercise(mode: &'static str, auth: &'static str) {
        let (acceptor, cert) = crate::tests::tls_fixture();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let stream = if mode == "starttls" {
                let mut plain = BufReader::new(stream);
                reply(&mut plain, "220 localhost ready\r\n").await;
                assert_eq!(line(&mut plain).await, "EHLO localhost");
                if auth == "refuse" {
                    reply(&mut plain, "250 AUTH PLAIN LOGIN\r\n").await;
                    let mut remaining = Vec::new();
                    plain.read_to_end(&mut remaining).await.unwrap();
                    assert!(remaining.is_empty(), "Credentials sent without TLS");
                    return;
                }
                reply(&mut plain, "250-localhost\r\n250 STARTTLS\r\n").await;
                assert_eq!(line(&mut plain).await, "STARTTLS");
                reply(&mut plain, "220 proceed\r\n").await;
                plain.into_inner()
            } else {
                stream
            };
            let mut tls = BufReader::new(acceptor.accept(stream).await.unwrap());
            if mode == "tls" {
                reply(&mut tls, "220 localhost ready\r\n").await;
            }
            assert_eq!(line(&mut tls).await, "EHLO localhost");
            reply(&mut tls, &format!("250-localhost\r\n250 AUTH {auth}\r\n")).await;
            if auth == "PLAIN" {
                assert_eq!(
                    line(&mut tls).await,
                    format!("AUTH PLAIN {}", STANDARD.encode(b"\0tester\0example"))
                );
            } else {
                assert_eq!(line(&mut tls).await, "AUTH LOGIN");
                for input in ["tester", "example"] {
                    reply(&mut tls, "334 continue\r\n").await;
                    assert_eq!(line(&mut tls).await, STANDARD.encode(input));
                }
            }
            reply(&mut tls, "235 accepted\r\n").await;
            for cmd in [
                "MAIL FROM:<sender@example.invalid>",
                "RCPT TO:<to@example.invalid>",
            ] {
                assert_eq!(line(&mut tls).await, cmd);
                reply(&mut tls, "250 accepted\r\n").await;
            }
            assert_eq!(line(&mut tls).await, "DATA");
            reply(&mut tls, "354 input\r\n").await;
            let mut mime = String::new();
            loop {
                let text = line(&mut tls).await;
                if text == "." {
                    break;
                }
                mime.push_str(&text);
                mime.push('\n');
            }
            assert!(mime.contains("Subject: =?UTF-8?B?"));
            let (_, body) = mime.split_once("\n\n").unwrap();
            let bytes = STANDARD.decode(body.replace('\n', "")).unwrap();
            assert!(String::from_utf8(bytes).unwrap().contains("测试通知"));
            reply(&mut tls, "250 queued\r\n").await;
        });
        let mut roots = RootCertStore::empty();
        roots.add(cert).unwrap();
        let config = ClientConfig::builder_with_provider(tls_provider())
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        let c = Channel {
            host: "localhost".into(),
            tls: mode.into(),
            user: "tester".into(),
            password: "example".into(),
            from: "sender@example.invalid".into(),
            to: "to@example.invalid".into(),
            ..Default::default()
        };
        let event = Event {
            event: "notification.test".into(),
            ..Default::default()
        };
        let stream = TcpStream::connect(addr).await.unwrap();
        let sent = submit(stream, &c, &event, config).await;
        server.await.unwrap();
        assert_eq!(
            sent,
            if auth == "refuse" {
                Err("smtp_tls")
            } else {
                Ok(())
            }
        );
    }

    #[tokio::test]
    async fn smtp_tls_and_starttls_with_both_auth_methods() {
        for (mode, auth) in [
            ("tls", "PLAIN"),
            ("starttls", "LOGIN"),
            ("starttls", "refuse"),
        ] {
            timeout(Duration::from_secs(5), exercise(mode, auth))
                .await
                .unwrap();
        }
    }
}
