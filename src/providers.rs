use crate::{Value, channels::Channel, delivery::Event, json, mail, now};
use base64::{Engine, engine::general_purpose::STANDARD};
use hmac::{Hmac, Mac};
use reqwest::{Client, RequestBuilder, redirect::Policy};
use sha2::Sha256;
use std::{
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use tokio::time::timeout;
use url::Url;

pub fn public_ip(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_multicast()
                || v.is_documentation()
                || a == 0
                || a >= 240
                || a == 100 && (64..=127).contains(&b)
                || a == 192 && matches!((b, c), (0, 0) | (88, 99))
                || a == 198 && matches!(b, 18 | 19))
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !(a == 0x2001 && (b < 0x200 || b == 0xdb8)
                    || a == 0x2002
                    || a == 0x3fff && b <= 0xfff)
        }
    }
}

// Pin the connection to a checked DNS result, preserving the TLS server name.
pub async fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, &'static str> {
    let addresses: Vec<_> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| "network")?
        .collect();
    if addresses.is_empty() {
        return Err("network");
    }
    if addresses.iter().any(|a| !public_ip(a.ip())) {
        return Err("blocked");
    }
    Ok(addresses)
}

impl Event {
    pub fn message(&self, language: &str) -> (String, String) {
        let zh = language != "en";
        let (cn, en) = match self.event.as_str() {
            "feedback.created" => ("收到新反馈", "New feedback"),
            "feedback.followup" => ("用户追加了反馈", "New follow-up"),
            "feedback.high" => ("已标记为高优先级", "High priority"),
            "feedback.daily" => ("反馈日报", "Daily digest"),
            _ => ("测试通知", "Test notification"),
        };
        let mut title = format!("[OpenFeedback] {}", if zh { cn } else { en });
        if !self.project.is_empty() {
            title.push_str(" · ");
            title.push_str(&self.project)
        }
        if let Some(id) = self.id {
            title.push_str(&format!(" #{id}"))
        }
        let mut text = title.clone();
        if self.event == "notification.test" {
            text.push_str(if zh {
                "\n通知渠道已连通。这是一条测试消息。"
            } else {
                "\nYour notification channel is connected. This is a test."
            })
        }
        if let Some(summary) = &self.summary {
            let date = summary["date"].as_str().unwrap_or_default();
            let (created, waiting) = (&summary["created"], &summary["waiting"]);
            text.push_str(&if zh {
                format!("\n{date} 新增 {created} 条，当前未解决 {waiting} 条")
            } else {
                format!("\n{date} · {created} new · {waiting} currently open")
            })
        }
        if !self.preview.is_empty() {
            text.push('\n');
            text.push_str(
                &self
                    .preview
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .replace('<', "＜")
                    .replace('>', "＞")
                    .replace('@', "＠"),
            )
        }
        if !self.link.is_empty() {
            text.push('\n');
            text.push_str(&self.link)
        }
        (title, text)
    }
}

fn sign(key: &str, bytes: &[u8]) -> [u8; 32] {
    let mut h = Hmac::<Sha256>::new_from_slice(key.as_bytes()).expect("HMAC key");
    h.update(bytes);
    h.finalize().into_bytes().into()
}

fn signed(mut req: RequestBuilder, delivery: &str, key: &str, bytes: &[u8]) -> RequestBuilder {
    req = req.header("X-OpenFeedback-Delivery", delivery);
    if !key.is_empty() {
        let hex = data_encoding::HEXLOWER.encode(&sign(key, bytes));
        req = req.header("X-OpenFeedback-Signature", format!("sha256={hex}"));
    }
    req
}

fn request(c: &Channel, e: &Event, at: i64) -> Result<(Url, Value), &'static str> {
    let (_, text) = e.message(&c.language);
    let dest = if c.kind == "telegram" {
        format!("https://api.telegram.org/bot{}/sendMessage", c.token)
    } else {
        c.url.clone()
    };
    let mut url = Url::parse(&dest).map_err(|_| "endpoint")?;
    let body = match c.kind.as_str() {
        "feishu" => {
            let mut body = json!({"msg_type":"text","content":{"text":text}});
            if !c.secret.is_empty() {
                let stamp = (at / 1000).to_string();
                let key = format!("{stamp}\n{}", c.secret);
                body["timestamp"] = stamp.into();
                body["sign"] = STANDARD.encode(sign(&key, b"")).into();
            }
            body
        }
        "dingtalk" | "wecom" => {
            if c.kind == "dingtalk" && !c.secret.is_empty() {
                let payload = format!("{at}\n{}", c.secret);
                let signature = STANDARD.encode(sign(&c.secret, payload.as_bytes()));
                let pairs = url
                    .query_pairs()
                    .into_owned()
                    .filter(|(k, _)| k != "timestamp" && k != "sign")
                    .collect::<Vec<_>>();
                url.query_pairs_mut()
                    .clear()
                    .extend_pairs(pairs)
                    .append_pair("timestamp", &at.to_string())
                    .append_pair("sign", &signature);
            }
            json!({"msgtype":"text","text":{"content":text}})
        }
        "telegram" => {
            json!({"chat_id":c.chat,"text":text,"link_preview_options":{"is_disabled":true}})
        }
        "discord" => json!({"content":text,"allowed_mentions":{"parse":[]},"flags":4}),
        "slack" => json!({"text":text,"unfurl_links":false,"unfurl_media":false,"mrkdwn":false}),
        "webhook" => json!(e),
        _ => return Err("endpoint"),
    };
    Ok((url, body))
}

fn result(kind: &str, raw: &[u8]) -> String {
    if kind == "slack" {
        return if raw.trim_ascii() == b"ok" {
            "ok"
        } else {
            "rejected"
        }
        .into();
    }
    let Ok(data) = serde_json::from_slice::<Value>(raw) else {
        return "response".into();
    };
    let code = match kind {
        "feishu" => data.get("code").or_else(|| data.get("StatusCode")),
        "telegram" => {
            if data["ok"] == true {
                return "ok".into();
            }
            if data["error_code"].as_i64().unwrap_or(0) == 0 {
                return "rejected".into();
            }
            data.get("error_code")
        }
        _ => data.get("errcode"),
    };
    match code.and_then(Value::as_i64) {
        Some(0) => "ok".into(),
        Some(n) => format!("provider_{n}"),
        None => "response".into(),
    }
}

async fn post(c: &Channel, e: &Event, delivery: &str) -> Result<String, &'static str> {
    let (url, body) = request(c, e, now())?;
    let host = url.host_str().ok_or("endpoint")?.trim_matches(['[', ']']);
    let addresses = resolve(host, url.port_or_known_default().ok_or("endpoint")?).await?;
    let client = Client::builder()
        .redirect(Policy::none())
        .no_proxy()
        .https_only(true)
        .connect_timeout(Duration::from_secs(6))
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(|_| "network")?;
    transmit(client, c, url, body, delivery).await
}

async fn transmit(
    client: Client,
    c: &Channel,
    url: Url,
    body: Value,
    delivery: &str,
) -> Result<String, &'static str> {
    let bytes = body.to_string().into_bytes();
    let mut req = client.post(url).header("content-type", "application/json");
    if c.kind == "webhook" {
        req = signed(req, delivery, &c.secret, &bytes)
    }
    let mut res = req
        .body(bytes)
        .send()
        .await
        .map_err(|e| if e.is_timeout() { "timeout" } else { "network" })?;
    if !res.status().is_success() {
        return Ok(format!("http_{}", res.status().as_u16()));
    }
    if matches!(c.kind.as_str(), "webhook" | "discord") {
        return Ok("ok".into());
    }
    let mut raw = vec![];
    while let Some(chunk) = res.chunk().await.map_err(|_| "network")? {
        if raw.len() + chunk.len() > 65536 {
            return Err("response");
        }
        raw.extend_from_slice(&chunk);
    }
    Ok(result(&c.kind, &raw))
}

pub async fn send(c: &Channel, e: &Event, delivery: &str) -> String {
    let task = async {
        if c.kind == "smtp" {
            mail::send(c, e).await.map(|()| "ok".to_owned())
        } else {
            post(c, e, delivery).await
        }
    };
    match timeout(Duration::from_secs(12), task).await {
        Ok(Ok(v)) => v,
        Ok(Err(code)) => code.into(),
        Err(_) => "timeout".into(),
    }
}

pub async fn legacy(url: &str, key: &str, id: i64, bytes: Vec<u8>) -> bool {
    // The original operator-supplied endpoint may be internal.
    let Ok(client) = Client::builder()
        .https_only(true)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(8))
        .build()
    else {
        return false;
    };
    let req = client.post(url).header("content-type", "application/json");
    signed(req, &id.to_string(), key, &bytes)
        .body(bytes)
        .send()
        .await
        .is_ok_and(|r| r.status().is_success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
        net::TcpListener,
    };

    fn example(kind: &str) -> Channel {
        Channel {
            kind: kind.into(),
            url: "https://receiver.example.invalid/hook?access_token=example".into(),
            secret: "example".into(),
            language: "en".into(),
            chat: "-100".into(),
            token: "1:example".into(),
            ..Default::default()
        }
    }

    #[test]
    fn bot_payloads_and_signatures() {
        let e = Event {
            event: "notification.test".into(),
            ..Default::default()
        };
        let at = 1_700_000_000_123;
        let (_, body) = request(&example("feishu"), &e, at).unwrap();
        assert_eq!(body["timestamp"], "1700000000");
        assert_eq!(body["sign"], "IDYtqgwsyU5irwQ/8nvd4ncBjc/KPCpVGkxbLfWDsyg=");
        assert_eq!(body["msg_type"], "text");
        assert!(
            body["content"]["text"]
                .as_str()
                .unwrap()
                .contains("Test notification")
        );
        let (url, body) = request(&example("dingtalk"), &e, at).unwrap();
        let query: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!(query["access_token"], "example");
        assert_eq!(query["timestamp"], "1700000000123");
        assert_eq!(
            query["sign"],
            "3YM4jfFnq3vpSQ23u1AARl3sCM0FP5+LG8v1/4IntDw="
        );
        assert_eq!(body["msgtype"], "text");
        assert_eq!(request(&example("wecom"), &e, at).unwrap().1, body);
        let (url, bot) = request(&example("telegram"), &e, at).unwrap();
        assert_eq!(url.host_str(), Some("api.telegram.org"));
        assert!(url.path().ends_with("/sendMessage"));
        assert_eq!(bot["chat_id"], "-100");
        assert_eq!(bot["link_preview_options"]["is_disabled"], true);
        let preview = Event {
            preview: "<@everyone>\r\nhello".into(),
            ..e
        };
        let slack = request(&example("slack"), &preview, at).unwrap().1;
        assert_eq!(slack["mrkdwn"], false);
        assert!(!slack["text"].as_str().unwrap().contains("@everyone"));
        let discord = request(&example("discord"), &preview, at).unwrap().1;
        assert_eq!(discord["allowed_mentions"]["parse"], json!([]));
        assert_eq!(discord["flags"], 4);
        assert_eq!(
            request(&example("webhook"), &preview, at).unwrap().1,
            json!(preview)
        );
    }

    #[test]
    fn provider_errors_are_redacted_even_on_http_success() {
        assert_eq!(
            result("wecom", br#"{"errcode":93000,"errmsg":"private"}"#),
            "provider_93000"
        );
        assert_eq!(result("dingtalk", br#"{"errcode":0}"#), "ok");
        assert_eq!(result("feishu", br#"{"StatusCode":0}"#), "ok");
        assert_eq!(
            result("feishu", br#"{"code":1,"msg":"private"}"#),
            "provider_1"
        );
        assert_eq!(
            result("telegram", br#"{"ok":false,"error_code":403}"#),
            "provider_403"
        );
        assert_eq!(result("telegram", br#"{"ok":true}"#), "ok");
        assert_eq!(result("slack", b"ok\n"), "ok");
        assert_eq!(result("slack", b"bad"), "rejected");
        assert_eq!(result("wecom", b"<html>"), "response");
        assert_eq!(result("dingtalk", b"{}"), "response");
    }

    #[tokio::test]
    async fn rejects_non_public_destinations() {
        for addr in [
            "127.0.0.1",
            "10.0.1.1",
            "169.254.1.1",
            "::1",
            "::ffff:192.168.0.2",
            "fc00::1",
            "100.64.0.1",
            "0.0.0.0",
            "::",
            "fe80::1",
            "192.0.2.1",
            "198.18.0.1",
        ] {
            assert!(
                !public_ip(addr.parse().unwrap()),
                "Unexpected public address {addr}"
            );
        }
        assert!(public_ip("1.1.1.1".parse().unwrap()));
        assert_eq!(resolve("127.0.0.1", 443).await.unwrap_err(), "blocked");
        let mut c = example("webhook");
        c.url = "https://127.0.0.1/".into();
        assert_eq!(send(&c, &Event::default(), "test").await, "blocked");
    }

    #[tokio::test]
    async fn signed_https_delivery_and_status_codes() {
        let (acceptor, cert) = crate::tests::tls_fixture();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(5))
            .https_only(true)
            .resolve("localhost", addr)
            .add_root_certificate(reqwest::Certificate::from_der(&cert).unwrap())
            .build()
            .unwrap();
        let server = tokio::spawn(async move {
            for status in ["503 Busy", "204 No Content"] {
                let (stream, _) = listener.accept().await.unwrap();
                let mut wire = BufReader::new(acceptor.accept(stream).await.unwrap());
                let mut headers = String::new();
                loop {
                    assert!(wire.read_line(&mut headers).await.unwrap() > 0);
                    if headers.ends_with("\r\n\r\n") {
                        break;
                    }
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.starts_with("post /hook "));
                assert!(headers.contains("content-type: application/json"));
                assert!(headers.contains("x-openfeedback-delivery: channel-1-2"));
                let length: usize = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap()
                    .parse()
                    .unwrap();
                let mut raw = vec![0; length];
                wire.read_exact(&mut raw).await.unwrap();
                let signature = data_encoding::HEXLOWER.encode(&sign("example", &raw));
                assert!(headers.contains(&format!("x-openfeedback-signature: sha256={signature}")));
                let data: Value = serde_json::from_slice(&raw).unwrap();
                assert_eq!(data["event"], "notification.test");
                assert!(data.get("id").is_none());
                wire.get_mut()
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                wire.get_mut().shutdown().await.unwrap();
            }
        });
        let mut c = example("webhook");
        c.url = format!("https://localhost:{}/hook", addr.port());
        let e = Event {
            event: "notification.test".into(),
            ..Default::default()
        };
        for outcome in ["http_503", "ok"] {
            let (url, body) = request(&c, &e, now()).unwrap();
            assert_eq!(
                transmit(client.clone(), &c, url, body, "channel-1-2")
                    .await
                    .unwrap(),
                outcome
            );
        }
        server.await.unwrap();
    }
}
