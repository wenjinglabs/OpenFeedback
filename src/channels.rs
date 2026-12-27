use crate::{
    ApiResult, App, Deserialize, Error, Input, Json, Path, Serialize, State,
    delivery::{self, Event},
    inbox::Revision,
    json, now, providers, token,
};

use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, Payload},
};

use axum::extract::Query;
use rand::{RngCore, rngs::OsRng};
use rusqlite::{OptionalExtension, params};
use url::Url;

// The v0.2 wire and storage format uses camelCase, including clearSecret.
// Do not serialize transient controls into the encrypted configuration.
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct Channel {
    pub id: i64,
    pub revision: i64,
    pub kind: String,
    pub name: String,
    pub enabled: bool,
    pub project: String,
    pub events: Vec<String>,
    pub offset: i32,
    pub preview: bool,
    pub language: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub secret: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub token: String,
    pub chat: String,
    pub host: String,
    pub port: u16,
    pub tls: String,
    pub user: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub password: String,
    pub from: String,
    pub to: String,
    #[serde(skip_serializing)]
    pub saved: bool,
    #[serde(skip_serializing)]
    pub clear_secret: bool,
}

impl Channel {
    pub fn seal(&self, key: &[u8; 32]) -> ApiResult<Vec<u8>> {
        // Keep the v0.2 layout of nonce || ciphertext || 16-byte tag.
        let cipher = Aes256Gcm::new(key.into());
        let mut nonce = [0u8; 12];
        OsRng.fill_bytes(&mut nonce);
        let plain = serde_json::to_vec(self).map_err(|_| Error::storage())?;
        let encrypted = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &plain,
                    aad: self.kind.as_bytes(),
                },
            )
            .map_err(|_| Error::storage())?;
        let mut data = nonce.to_vec();
        data.extend(encrypted);
        Ok(data)
    }

    pub fn open(kind: &str, raw: &[u8], key: &[u8; 32]) -> ApiResult<Self> {
        let locked = || Error::conflict("locked");
        if raw.len() < 28 {
            return Err(locked());
        }
        let cipher = Aes256Gcm::new(key.into());
        let plain = cipher
            .decrypt(
                Nonce::from_slice(&raw[..12]),
                Payload {
                    msg: &raw[12..],
                    aad: kind.as_bytes(),
                },
            )
            .map_err(|_| locked())?;
        let c: Self = serde_json::from_slice(&plain).map_err(|_| locked())?;
        if c.kind != kind {
            return Err(locked());
        }
        Ok(c)
    }

    fn merge(&mut self, old: &Self) -> ApiResult<()> {
        if self.kind != old.kind {
            return Err(Error::bad("channel"));
        }
        if self.url.is_empty() {
            self.url.clone_from(&old.url)
        }
        if self.token.is_empty() {
            self.token.clone_from(&old.token)
        }
        if self.secret.is_empty() && !self.clear_secret {
            self.secret.clone_from(&old.secret)
        }
        if self.kind == "smtp" && self.password.is_empty() {
            if self.host != old.host
                || self.port != old.port
                || self.tls != old.tls
                || self.user != old.user
            {
                return Err(Error::bad("password"));
            }
            self.password.clone_from(&old.password)
        }
        Ok(())
    }

    fn destination_changed(&self, c: &Self) -> bool {
        self.url != c.url
            || self.token != c.token
            || self.chat != c.chat
            || self.to != c.to
            || self.host != c.host
            || self.from != c.from
            || self.user != c.user
            || self.project != c.project
    }

    fn validate(&mut self) -> ApiResult<()> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() {
            self.name.clone_from(&self.kind)
        }
        if self.name.chars().count() > 48
            || !(-840..=840).contains(&self.offset)
            || !matches!(self.language.as_str(), "" | "zh" | "en")
            || self.secret.len() > 512
        {
            return Err(Error::bad("channel"));
        }
        if self.events.is_empty()
            || self.events.len() > 4
            || self.events.iter().enumerate().any(|(i, e)| {
                !matches!(
                    e.as_str(),
                    "feedback.created" | "feedback.followup" | "feedback.high" | "feedback.daily"
                ) || self.events[..i].contains(e)
            })
        {
            return Err(Error::bad("events"));
        }
        match self.kind.as_str() {
            "telegram" => {
                fn digits(s: &str, max: usize) -> bool {
                    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit())
                }
                let chat = self.chat.strip_prefix('@').is_some_and(|s| {
                    (3..=64).contains(&s.len())
                        && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                }) || digits(self.chat.strip_prefix('-').unwrap_or(&self.chat), 20);
                if !chat
                    || !self.token.split_once(':').is_some_and(|(id, s)| {
                        digits(id, 24)
                            && (12..=128).contains(&s.len())
                            && s.bytes()
                                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
                    })
                {
                    return Err(Error::bad("telegram"));
                }
            }
            "smtp" => crate::mail::validate(self)?,
            "feishu" | "wecom" | "dingtalk" | "slack" | "discord" | "webhook" => {
                self.validate_url()?
            }
            _ => return Err(Error::bad("channel")),
        }
        Ok(())
    }

    fn validate_url(&self) -> ApiResult<()> {
        let bad = || Error::bad("endpoint");
        let u = Url::parse(&self.url).map_err(|_| bad())?;
        if self.url.len() > 2048
            || u.scheme() != "https"
            || !u.username().is_empty()
            || u.password().is_some()
            || u.fragment().is_some()
            || self.url.contains(['\n', '\r'])
            || self.kind != "webhook" && u.port().is_some()
        {
            return Err(bad());
        }
        let host = u.host_str().ok_or_else(bad)?;
        if host
            .trim_matches(['[', ']'])
            .parse()
            .is_ok_and(|ip| !providers::public_ip(ip))
        {
            return Err(Error::bad("blocked"));
        }
        let path = u.path();
        let has = |key: &str| u.query_pairs().any(|(k, v)| k == key && !v.is_empty());
        let valid = match self.kind.as_str() {
            "feishu" => {
                matches!(host, "open.feishu.cn" | "open.larksuite.com")
                    && path.starts_with("/open-apis/bot/v2/hook/")
                    && !path.ends_with('/')
            }
            "wecom" => {
                host == "qyapi.weixin.qq.com" && path == "/cgi-bin/webhook/send" && has("key")
            }
            "dingtalk" => {
                host == "oapi.dingtalk.com" && path == "/robot/send" && has("access_token")
            }
            "slack" => host == "hooks.slack.com" && path.starts_with("/services/"),
            "discord" => {
                matches!(host, "discord.com" | "discordapp.com")
                    && path.starts_with("/api/webhooks/")
            }
            "webhook" => true,
            _ => false,
        };
        if !valid {
            return Err(bad());
        }
        Ok(())
    }
}

pub async fn list(State(app): State<App>) -> ApiResult {
    let key = app.cipher_key;
    let items = app
        .db(move |db| {
            let mut stmt = db.prepare(
                "SELECT id,kind,revision,config,last_at,last_result,
 (SELECT count(*) FROM deliveries WHERE channel=channels.id AND attempts<6),
 (SELECT count(*) FROM deliveries WHERE channel=channels.id AND attempts>=6) FROM channels ORDER BY id",
            )?;
            let mut items = vec![];
            let mut rows = stmt.query([])?;
            while let Some(r) = rows.next()? {
                let kind: String = r.get(1)?;
                let mut status: String = r.get(5)?;
                let mut c = Channel::open(&kind, &r.get::<_, Vec<u8>>(3)?, &key).unwrap_or_else(|_| {
                    status = "locked".into();
                    Channel {
                        kind: kind.clone(),
                        name: kind,
                        ..Default::default()
                    }
                });
                c.id = r.get(0)?;
                c.revision = r.get(2)?;
                let signed = !c.secret.is_empty();
                c.secret.clear();
                c.url.clear();
                c.password.clear();
                c.token.clear();
                items.push(json!({
                    "config": c, "signed": signed, "result": status,
                    "at": r.get::<_, i64>(4)?,
                    "pending": r.get::<_, i64>(6)?,
                    "failed": r.get::<_, i64>(7)?
                }));
            }
            Ok(items)
        })
        .await?;
    Ok(Json(
        json!({"channels":items,"paused":app.config.pause,"linked":!app.config.origin.is_empty(),"legacy":!app.config.hook.is_empty()}),
    ))
}

async fn prepare(app: &App, mut c: Channel, testing: bool) -> ApiResult<(Channel, Channel)> {
    let key = app.cipher_key;
    app.db(move |db| {
        let mut old = Channel::default();
        if c.id != 0 {
            let (kind, raw, revision): (String, Vec<u8>, i64) = db.query_row(
                "SELECT kind,config,revision FROM channels WHERE id=?",
                [c.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if c.revision != revision {
                return Err(Error::conflict("conflict"));
            }
            old = Channel::open(&kind, &raw, &key)?;
            old.id = c.id;
            old.revision = revision;
            if testing && c.saved {
                c = old.clone();
            } else {
                c.merge(&old)?;
            }
        }
        c.validate()?;
        if !c.project.is_empty()
            && db
                .query_row("SELECT 1 FROM projects WHERE slug=?", [&c.project], |_| {
                    Ok(())
                })
                .optional()?
                .is_none()
        {
            return Err(Error::bad("project"));
        }
        Ok((c, old))
    })
    .await
}

pub async fn test(State(app): State<App>, Input(c): Input<Channel, 16384>) -> ApiResult {
    if app.config.pause {
        return Err(Error::conflict("notifications_paused"));
    }
    let saved = c.saved;
    let (c, _) = prepare(&app, c, true).await?;
    let at = now();
    let event = Event {
        event: "notification.test".into(),
        project: c.project.clone(),
        time: at,
        link: app.config.origin.clone(),
        ..Default::default()
    };
    let result = providers::send(&c, &event, &format!("test-{}", token::<16>())).await;
    if saved && c.id != 0 {
        let status = result.clone();
        app.db(move |db| {
            db.execute(
                "UPDATE channels SET last_at=?,last_result=? WHERE id=? AND revision=?",
                params![at, status, c.id, c.revision],
            )?;
            Ok(())
        })
        .await?;
    }
    Ok(Json(json!({"ok":result=="ok","result":result})))
}

pub async fn save(State(app): State<App>, Input(c): Input<Channel, 16384>) -> ApiResult {
    let (mut c, old) = prepare(&app, c, false).await?;
    c.revision = old.revision + 1;
    let raw = c.seal(&app.cipher_key)?;
    let events = json!(c.events).to_string();
    app.db(move |db| {
        let tx = db.transaction()?;
        if c.id == 0 {
            if tx.query_row("SELECT count(*) FROM channels", [], |r| r.get::<_, i64>(0))? >= 64 {
                return Err(Error::conflict("capacity"));
            }
            tx.execute(
                "INSERT INTO channels(kind,revision,config,enabled,project,events,offset) VALUES(?,1,?,?,?,?,?)",
                params![c.kind, raw, c.enabled, c.project, events, c.offset],
            )?;
            c.id = tx.last_insert_rowid();
        } else {
            let reset = c.destination_changed(&old) || !c.enabled;
            if tx.execute(
                "UPDATE channels SET revision=?,config=?,enabled=?,project=?,events=?,offset=?,last_result='',last_at=0 WHERE id=? AND revision=?",
                params![c.revision, raw, c.enabled, c.project, events, c.offset, c.id, old.revision],
            )? != 1
            {
                return Err(Error::conflict("conflict"));
            }
            tx.execute(
                "DELETE FROM deliveries WHERE channel=? AND (? OR event NOT IN (SELECT value FROM json_each(?)))",
                params![c.id, reset, events],
            )?;
            if !old.preview && c.preview {
                tx.execute("UPDATE deliveries SET message=NULL WHERE channel=?", [c.id])?;
            }
        }
        let daily = |v: &Channel| v.enabled && v.events.iter().any(|e| e == "feedback.daily");
        if daily(&c) && (!daily(&old) || c.project != old.project) {
            let local = delivery::local_time(now(), c.offset);
            if chrono::Timelike::hour(&local) >= 9 {
                tx.execute("UPDATE channels SET last_day=? WHERE id=?", params![local.date_naive().to_string(), c.id])?;
            }
        }
        tx.commit()?;
        Ok(Json(json!({"id":c.id,"revision":c.revision})))
    })
    .await
}

pub async fn remove(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(q): Query<Revision>,
) -> ApiResult {
    app.db(move |db| {
        if db.execute(
            "DELETE FROM channels WHERE id=? AND revision=?",
            [id, q.revision],
        )? != 1
        {
            return Err(Error::conflict("conflict"));
        }
        Ok(Json(json!({"ok":true})))
    })
    .await
}

pub async fn retry(State(app): State<App>, Path(id): Path<i64>) -> ApiResult {
    app.db(move |db| {
        let n = db.execute(
            "UPDATE deliveries SET attempts=0,due=0 WHERE attempts>=6 AND channel=?",
            [id],
        )?;
        Ok(Json(json!({"queued":n})))
    })
    .await
}
