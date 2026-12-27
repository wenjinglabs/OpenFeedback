use super::*;
use axum::body::{Body, to_bytes};
use base64::{Engine, engine::general_purpose::STANDARD};
use tempfile::TempDir;
use tower::ServiceExt;

pub(crate) const SUBMIT: &str = "/api/projects/notes/feedback";
pub(crate) const TICKET: &str = "/api/admin/tickets/1";
pub(crate) const CHANNELS: &str = "/api/admin/channels";

pub(crate) struct Fixture {
    pub app: App,
    service: Router,
    cookie: String,
    code: String,
    _dir: TempDir,
}

impl Fixture {
    pub async fn new() -> Self {
        Self::configured(|_| {}).await
    }

    async fn configured(modify: impl FnOnce(&mut Config)) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let key = token::<32>();
        let mut config = Config {
            dir: dir.path().to_owned(),
            admin: digest(key.as_bytes()),
            origin: "https://feedback.example.invalid".into(),
            budget: 1024,
            ..Config::default()
        };
        modify(&mut config);
        let app = App::open(config).unwrap();
        let mut f = Self {
            service: router(app.clone()),
            app,
            cookie: String::new(),
            code: String::new(),
            _dir: dir,
        };
        f.get("/api/admin/tickets", 401).await;
        let login = f
            .raw("POST", "/api/admin/login", json!({"token":key}))
            .await;
        assert_eq!(login.status(), 200);
        let cookie = hdr(login.headers(), "set-cookie");
        for flag in ["HttpOnly", "SameSite=Strict", "Secure", "Path=/api/admin/"] {
            assert!(cookie.contains(flag));
        }
        f.cookie = cookie.split(';').next().unwrap().into();
        f.call(
            "POST",
            "/api/admin/projects",
            json!({"name":"Notes","slug":"notes"}),
            200,
        )
        .await;
        f
    }

    async fn raw(&self, method: &str, path: &str, data: Value) -> Response {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json");
        if path.starts_with("/api/admin/") {
            req = req
                .header("x-openfeedback", "1")
                .header("cookie", &self.cookie);
        }
        if !self.code.is_empty() {
            req = req.header("authorization", format!("Bearer {}", self.code));
        }
        self.service
            .clone()
            .oneshot(req.body(Body::from(data.to_string())).unwrap())
            .await
            .unwrap()
    }

    pub async fn call(&self, method: &str, path: &str, data: Value, expected: u16) -> Value {
        let res = self.raw(method, path, data).await;
        let status = res.status();
        let bytes = to_bytes(res.into_body(), 1024 * 1024).await.unwrap();
        assert_eq!(
            status,
            expected,
            "{method} {path}: {}",
            String::from_utf8_lossy(&bytes)
        );
        serde_json::from_slice(&bytes).unwrap()
    }

    pub async fn get(&self, path: &str, expected: u16) -> Value {
        self.call("GET", path, Value::Null, expected).await
    }

    pub async fn create(&mut self) {
        let data = json!({
            "text":"Sync issue\nDetails","kind":"bug","version":"3.6","contact":"private-contact",
            "files":[{"name":"test.log","data":STANDARD.encode("sample log")}]
        });
        let res = self.call("POST", SUBMIT, data, 201).await;
        assert_eq!(res["id"], 1);
        self.code = res["code"].as_str().unwrap().into();
        assert_eq!(self.code.len(), 26);
    }
}

#[tokio::test]
async fn thread_privacy_and_lifecycle() {
    let mut f = Fixture::new().await;
    f.create().await;
    f.call(
        "PATCH",
        TICKET,
        json!({"revision":1,"note":true,"text":"private note","priority":"high"}),
        200,
    )
    .await;
    f.call("PATCH", TICKET, json!({"revision":1,"text":"stale"}), 409)
        .await;
    f.call(
        "PATCH",
        TICKET,
        json!({"revision":2,"text":"public answer","status":"done"}),
        200,
    )
    .await;
    f.code.make_ascii_lowercase();
    let public = f.get("/api/thread", 200).await;
    assert_eq!(public["messages"][1]["text"], "public answer");
    for private in [
        "private note",
        "private-contact",
        "test.log",
        "priority",
        "revision",
        "stale",
        &f.code,
    ] {
        assert!(!public.to_string().contains(private));
    }
    let private = f.get(TICKET, 200).await;
    assert_eq!(private["messages"][1]["text"], "private note");
    assert_eq!(private["contact"], "private-contact");
    assert_eq!(private["revision"], 3);
    assert!(private.get("code").is_none());
    let list = f
        .get(
            "/api/admin/tickets?project=notes&kind=bug&q=3.6&priority=high",
            200,
        )
        .await;
    assert_eq!(list["items"][0]["title"], "Sync issue");
    assert_eq!(list["items"][0]["attachment"], true);
    assert_eq!(f.get("/api/admin/tickets?q=%231", 200).await["total"], 1);
    assert_eq!(
        f.get("/api/admin/tickets?project=another", 200).await["total"],
        0
    );
    let workspace = f.get("/api/admin/workspace?offset=480", 200).await;
    assert_eq!(workspace["used"], 10);
    assert_eq!(workspace["resolved"], 1);
    assert_eq!(workspace["days"][6], 1);
    f.call("POST", "/api/thread", json!({"text":"one more thing"}), 200)
        .await;
    assert_eq!(f.get("/api/thread", 200).await["status"], "new");
    f.call(
        "PATCH",
        TICKET,
        json!({"revision":4,"status":"closed"}),
        200,
    )
    .await;
    f.call("POST", "/api/thread", json!({"text":"too late"}), 409)
        .await;
    let code = std::mem::take(&mut f.code);
    f.get("/api/thread", 404).await;
    f.call(
        "POST",
        "/api/thread",
        json!({"text":"invalid receipt"}),
        404,
    )
    .await;
    f.code = code;
    let file = f.raw("GET", "/api/admin/files/1", Value::Null).await;
    assert!(hdr(file.headers(), "content-disposition").starts_with("attachment"));
    assert_eq!(to_bytes(file.into_body(), 100).await.unwrap(), "sample log");
    f.call("DELETE", &format!("{TICKET}?revision=4"), Value::Null, 409)
        .await;
    f.call("DELETE", &format!("{TICKET}?revision=5"), Value::Null, 200)
        .await;
    f.get("/api/thread", 404).await;
    f.get("/api/admin/files/1", 404).await;
    f.call("POST", "/api/admin/logout", Value::Null, 200).await;
    f.get("/api/admin/projects", 401).await;
}

#[tokio::test]
async fn concurrent_edits_only_commit_once() {
    let mut f = Fixture::new().await;
    f.create().await;
    let edit = || f.raw("PATCH", TICKET, json!({"revision":1,"text":"updated"}));
    let (a, b) = tokio::join!(edit(), edit());
    let mut status = [a.status().as_u16(), b.status().as_u16()];
    status.sort();
    assert_eq!(status, [200, 409]);
    assert_eq!(
        f.get(TICKET, 200).await["messages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn access_boundaries_assets_and_qr() {
    let f = Fixture::new().await;
    for path in [
        "/",
        "/p/notes",
        "/track",
        "/widget.js",
        "/app.js",
        "/notifications.js",
        "/common.js",
        "/projects.js",
        "/form.js",
        "/style.css",
        "/logo.svg",
        "/healthz",
    ] {
        let res = f.raw("GET", path, Value::Null).await;
        assert_eq!(res.status(), 200);
        assert_eq!(hdr(res.headers(), "referrer-policy"), "no-referrer");
        let csp = hdr(res.headers(), "content-security-policy");
        assert!(csp.contains("frame-ancestors"));
        assert_eq!(
            csp.ends_with('*'),
            path == "/track" || path.starts_with("/p/")
        );
    }
    for path in [
        "/data/admin-token",
        "/data/feedback.db",
        "/notify-key",
        "/Cargo.toml",
        "/web/index.html",
    ] {
        assert_eq!(f.raw("GET", path, Value::Null).await.status(), 404);
    }
    let res = f.raw("OPTIONS", SUBMIT, Value::Null).await;
    assert_eq!(res.status(), 204);
    assert_eq!(hdr(res.headers(), "access-control-allow-origin"), "*");
    let qr = f
        .raw("GET", "/api/admin/projects/notes/qr", Value::Null)
        .await;
    let bytes = to_bytes(qr.into_body(), 1024 * 1024).await.unwrap();
    assert!(image::load_from_memory(&bytes).unwrap().width() >= 320);
    for (header, site) in [("", ""), ("1", "cross-site")] {
        let req = Request::builder()
            .uri(CHANNELS)
            .header("cookie", &f.cookie)
            .header("x-openfeedback", header)
            .header("sec-fetch-site", site)
            .body(Body::empty())
            .unwrap();
        let res = f.service.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), 403);
        assert!(!res.headers().contains_key("access-control-allow-origin"));
    }
}

#[tokio::test]
async fn validate_request_quota_and_pause() {
    let f = Fixture::configured(|c| c.budget = 3).await;
    f.call(
        "POST",
        "/api/admin/projects",
        json!({"name":"Again","slug":"notes"}),
        409,
    )
    .await;
    f.call(
        "POST",
        "/api/admin/projects",
        json!({"name":"Bad","slug":"bad slug"}),
        400,
    )
    .await;
    let invalid = [
        json!({"text":" "}),
        json!({"text":"test","unknown":"extra"}),
        json!({"text":"test","kind":"spam"}),
        json!({"text":"test","files":[{"name":"test.png","data":"ZmFrZQ=="}]}),
        json!({"text":"test","files":[{"name":"dir/test.log","data":"ZmFrZQ=="}]}),
    ];
    for item in invalid {
        f.call("POST", SUBMIT, item, 400).await;
    }
    let data = json!({"text":"test","files":[{"name":"test.txt","data":"YWJj"}]});
    f.call("POST", SUBMIT, data.clone(), 201).await;
    assert_eq!(f.call("POST", SUBMIT, data, 507).await["error"], "quota");
    f.call("POST", SUBMIT, json!({"text":"minimal"}), 201).await;
    f.call(
        "PUT",
        "/api/admin/projects/notes",
        json!({"slug":"notes","name":"Notes","paused":true}),
        200,
    )
    .await;
    f.call("POST", SUBMIT, json!({"text":"paused"}), 409).await;
    f.call(
        "POST",
        "/api/projects/missing/feedback",
        json!({"text":"missing"}),
        404,
    )
    .await;
    let req = Request::post(SUBMIT).body(Body::from("{}")).unwrap();
    assert_eq!(f.service.clone().oneshot(req).await.unwrap().status(), 415);
    let oversized = json!({"text":"a".repeat(6291456)});
    f.call("POST", SUBMIT, oversized, 413).await;
    assert_eq!(f.get("/api/admin/workspace", 200).await["total"], 2);
}

#[tokio::test]
async fn throttle_invalid_logins() {
    let f = Fixture::new().await;
    for _ in 0..9 {
        f.call("POST", "/api/admin/login", json!({"token":"wrong"}), 401)
            .await;
    }
    let res = f.raw("POST", "/api/admin/login", json!({})).await;
    assert_eq!(res.status(), 429);
    assert_eq!(hdr(res.headers(), "retry-after"), "60");
    f.get("/api/admin/projects", 200).await;
}

#[tokio::test]
async fn upgrade_from_v1_preserves_data_and_rejects_newer_schemas() {
    let dir = tempfile::tempdir().unwrap();
    let config = || Config {
        dir: dir.path().into(),
        ..Config::default()
    };
    let db = rusqlite::Connection::open(dir.path().join("feedback.db")).unwrap();
    db.execute_batch(include_str!("schema.sql")).unwrap();
    db.execute_batch(
        "INSERT INTO projects(slug,name,color,prompt) VALUES('demo','Demo','blue','');
        DROP TABLE deliveries; DROP TABLE channels; PRAGMA user_version=1;",
    )
    .unwrap();
    drop(db);
    let app = App::open(config()).unwrap();
    let key = app.cipher_key;
    app.db(|db| {
        let name: String = db.query_row("SELECT name FROM projects", [], |r| r.get(0))?;
        assert_eq!(name, "Demo");
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
            2
        );
        db.execute_batch("SELECT * FROM channels; SELECT * FROM deliveries;")?;
        Ok(())
    })
    .await
    .unwrap();
    drop(app);
    let app = App::open(config()).unwrap();
    assert_eq!(key, app.cipher_key);
    app.db(|db| {
        db.execute_batch("PRAGMA user_version=3;")?;
        Ok(())
    })
    .await
    .unwrap();
    drop(app);
    assert!(App::open(config()).is_err());
}

pub(crate) fn webhook() -> Value {
    json!({
        "kind":"webhook", "name":"Notes", "enabled":true, "project":"notes",
        "events":["feedback.created","feedback.followup","feedback.high"],
        "url":"https://receiver.example.invalid/feedback", "secret":token::<24>()
    })
}

#[tokio::test]
async fn channel_changes_are_encrypted_redacted_and_do_not_forward_old_jobs() {
    let mut f = Fixture::new().await;
    let original = webhook();
    f.call("POST", CHANNELS, original.clone(), 200).await;
    f.create().await;
    let list = f.get(CHANNELS, 200).await;
    let first = &list["channels"][0];
    assert_eq!(first["signed"], true);
    assert_eq!(first["pending"], 1);
    assert!(first["config"].get("url").is_none());
    assert!(first["config"].get("secret").is_none());
    let mut edit = first["config"].clone();
    edit["name"] = "Renamed".into();
    edit["preview"] = true.into();
    f.call("POST", CHANNELS, edit.clone(), 200).await;
    f.call("POST", CHANNELS, edit.clone(), 409).await;
    let key = f.app.cipher_key;
    f.app
        .db(move |db| {
            let raw: Vec<u8> = db.query_row("SELECT config FROM channels", [], |r| r.get(0))?;
            assert!(!String::from_utf8_lossy(&raw).contains("receiver.example"));
            let channel = channels::Channel::open("webhook", &raw, &key)?;
            assert_eq!(original["secret"], channel.secret);
            assert_eq!(original["url"], channel.url);
            assert!(channels::Channel::open("feishu", &raw, &key).is_err());
            assert!(channels::Channel::open("webhook", &raw, &[0; 32]).is_err());
            let msg: Option<i64> =
                db.query_row("SELECT message FROM deliveries", [], |r| r.get(0))?;
            assert!(msg.is_none(), "No retroactive text previews");
            Ok(())
        })
        .await
        .unwrap();
    edit["revision"] = 2.into();
    edit["url"] = "https://other.example.invalid/".into();
    edit["clearSecret"] = true.into();
    f.call("POST", CHANNELS, edit, 200).await;
    let list = f.get(CHANNELS, 200).await;
    assert_eq!(list["channels"][0]["pending"], 0);
    assert_eq!(list["channels"][0]["signed"], false);
    f.call(
        "DELETE",
        "/api/admin/channels/1?revision=3",
        Value::Null,
        200,
    )
    .await;
}

#[tokio::test]
async fn channel_validation_and_paused_tests() {
    let f = Fixture::configured(|c| c.pause = true).await;
    let test = "/api/admin/channels/test";
    assert_eq!(
        f.call("POST", test, webhook(), 409).await["error"],
        "notifications_paused"
    );
    assert_eq!(f.get(CHANNELS, 200).await["channels"], json!([]));
    let f = Fixture::new().await;
    for url in [
        "https://127.0.0.1/",
        "https://[::1]/",
        "https://10.0.1.1/",
        "http://example.invalid",
        "https://user@example.invalid",
    ] {
        let mut data = webhook();
        data["url"] = url.into();
        f.call("POST", test, data, 400).await;
    }
    let mut data = webhook();
    data["kind"] = "feishu".into();
    f.call("POST", CHANNELS, data, 400).await;
    let mut smtp = json!({
        "kind":"smtp", "host":"smtp.example.invalid", "port":465, "tls":"tls", "user":"test",
        "password":token::<16>(), "from":"test@example.invalid", "to":"team@example.invalid",
        "events":["feedback.created"]
    });
    f.call("POST", CHANNELS, smtp.clone(), 200).await;
    let list = f.get(CHANNELS, 200).await;
    assert!(list["channels"][0]["config"].get("password").is_none());
    smtp["to"] = "team@example.invalid\r\nBcc: test@example.invalid".into();
    f.call("POST", CHANNELS, smtp, 400).await;
    let mut edit = list["channels"][0]["config"].clone();
    edit["host"] = "other.example.invalid".into();
    assert_eq!(
        f.call("POST", CHANNELS, edit, 400).await["error"],
        "password"
    );
}

#[tokio::test]
async fn legacy_events_contain_only_public_identifiers() {
    let mut f = Fixture::configured(|c| c.hook = "https://receiver.example.invalid".into()).await;
    f.create().await;
    f.app
        .db(|db| {
            let raw: Vec<u8> = db.query_row("SELECT payload FROM outbox", [], |r| r.get(0))?;
            let body: Value = serde_json::from_slice(&raw).unwrap();
            assert_eq!(
                body,
                json!({"event":"feedback.created","id":1,"project":"notes","time":body["time"]})
            );
            db.execute("UPDATE outbox SET attempts=6", [])?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(
        f.call("POST", "/api/admin/retry", json!({}), 200).await["queued"],
        1
    );
    f.call(
        "DELETE",
        "/api/admin/tickets/1?revision=1",
        Value::Null,
        200,
    )
    .await;
    f.app
        .db(|db| {
            assert_eq!(
                db.query_row("SELECT count(*) FROM outbox", [], |r| r.get::<_, i64>(0))?,
                0
            );
            Ok(())
        })
        .await
        .unwrap();
}

pub(crate) fn tls_fixture() -> (
    tokio_rustls::TlsAcceptor,
    tokio_rustls::rustls::pki_types::CertificateDer<'static>,
) {
    use tokio_rustls::rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer};
    let fixture = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let cert = fixture.cert.der().clone();
    let key = PrivatePkcs8KeyDer::from(fixture.signing_key.serialize_der());
    let server = ServerConfig::builder_with_provider(mail::tls_provider())
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.clone()], key.into())
        .unwrap();
    (
        tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(server)),
        cert,
    )
}
