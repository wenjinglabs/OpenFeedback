use crate::{ApiResult, Error};
use anyhow::{Context, ensure};
use rand::{RngCore, rngs::OsRng};
use rusqlite::Connection;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    io::Write,
    net::IpAddr,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use tokio::sync::{Mutex as AsyncMutex, Semaphore};
use url::Url;

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

pub fn token<const N: usize>() -> String {
    let mut raw = [0; N];
    OsRng.fill_bytes(&mut raw);
    data_encoding::BASE32_NOPAD.encode(&raw)
}

fn secret_file(path: &Path, new: impl FnOnce() -> Vec<u8>) -> anyhow::Result<Vec<u8>> {
    match fs::read(path) {
        Ok(data) => Ok(data),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let data = new();
            let mut opt = fs::OpenOptions::new();
            opt.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opt.mode(0o600);
            }
            let mut f = opt.open(path)?;
            f.write_all(&data)?;
            f.sync_all()?;
            Ok(data)
        }
        Err(e) => Err(e.into()),
    }
}

#[derive(Default)]
pub struct Config {
    pub addr: String,
    pub dir: PathBuf,
    pub origin: String,
    pub proxy: Option<ipnet::IpNet>,
    pub budget: i64,
    pub admin: [u8; 32],
    pub hook: String,
    pub secret: String,
    pub pause: bool,
}

fn setting(name: &str, default: &str) -> String {
    env::var(format!("OF_{name}"))
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

impl Config {
    pub fn load() -> anyhow::Result<Self> {
        let dir = PathBuf::from(setting("DATA", "data"));
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        let mut admin = setting("ADMIN_TOKEN", "");
        if admin.trim().is_empty() {
            let path = dir.join("admin-token");
            admin = String::from_utf8(secret_file(&path, || {
                format!("{}\n", token::<32>()).into_bytes()
            })?)?;
            eprintln!("Admin token file • {}", path.display());
        }
        ensure!(
            admin.trim().len() >= 24,
            "Use at least 24 random characters for OF_ADMIN_TOKEN"
        );
        let mut origin = setting("PUBLIC_URL", "").trim_end_matches('/').to_owned();
        if !origin.is_empty() {
            let u = Url::parse(&origin).context("Invalid OF_PUBLIC_URL")?;
            ensure!(
                matches!(u.scheme(), "http" | "https")
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.path() == "/"
                    && u.query().is_none()
                    && u.fragment().is_none(),
                "OF_PUBLIC_URL must be an HTTP(S) origin"
            );
            origin = u.origin().ascii_serialization();
        }
        let hook = setting("WEBHOOK_URL", "");
        if !hook.is_empty() {
            let u = Url::parse(&hook).context("Invalid OF_WEBHOOK_URL")?;
            ensure!(
                u.scheme() == "https"
                    && u.has_host()
                    && u.username().is_empty()
                    && u.password().is_none(),
                "OF_WEBHOOK_URL must be HTTPS"
            );
        }
        let budget = setting("UPLOAD_BUDGET_MB", "1024")
            .parse::<u32>()
            .context("Invalid OF_UPLOAD_BUDGET_MB")? as i64
            * 1_048_576;
        let proxy = Some(setting("TRUSTED_PROXY", ""))
            .filter(|p| !p.is_empty())
            .map(|p| p.parse())
            .transpose()
            .context("Invalid OF_TRUSTED_PROXY")?;
        // Earlier releases also accepted a bare ":port" for all interfaces.
        let mut addr = setting("ADDR", "127.0.0.1:8787");
        if addr
            .strip_prefix(':')
            .is_some_and(|port| port.parse::<u16>().is_ok())
        {
            addr.insert_str(0, "0.0.0.0");
        }
        Ok(Self {
            dir,
            admin: digest(admin.trim().as_bytes()),
            addr,
            origin,
            proxy,
            budget,
            hook,
            secret: setting("WEBHOOK_SECRET", ""),
            pause: setting("PAUSE_NOTIFICATIONS", "") == "1",
        })
    }
}

type RateLimits = HashMap<(&'static str, IpAddr), (i64, u32)>;
pub struct Shared {
    pub config: Config,
    pub cipher_key: [u8; 32],
    db: Arc<AsyncMutex<Connection>>,
    pub sessions: Mutex<HashMap<[u8; 32], i64>>,
    pub uploads: Semaphore,
    limits: Mutex<RateLimits>,
}

#[derive(Clone)]
pub struct App(Arc<Shared>);
impl Deref for App {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.0
    }
}

impl App {
    pub fn open(config: Config) -> anyhow::Result<Self> {
        let db = Connection::open(config.dir.join("feedback.db"))?;
        let version = db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?;
        ensure!(version <= 2, "Database needs a newer OpenFeedback version");
        db.execute_batch(include_str!("schema.sql"))?;
        let path = config.dir.join("notify-key");
        let key = secret_file(&path, || {
            let mut k = vec![0; 32];
            OsRng.fill_bytes(&mut k);
            k
        })?;
        let cipher_key = key
            .try_into()
            .map_err(|_| anyhow::anyhow!("Invalid notify-key file. Restore from backup."))?;
        let app = Self(Arc::new(Shared {
            config,
            cipher_key,
            db: Arc::new(AsyncMutex::new(db)),
            sessions: Mutex::default(),
            limits: Mutex::default(),
            uploads: Semaphore::new(4),
        }));
        let weak = Arc::downgrade(&app.0);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                let Some(s) = weak.upgrade() else { break };
                let now = now();
                s.sessions
                    .lock()
                    .unwrap()
                    .retain(|_, expires| *expires > now);
                s.limits
                    .lock()
                    .unwrap()
                    .retain(|_, (expires, _)| *expires > now);
            }
        });
        Ok(app)
    }
    // Wait asynchronously for SQLite. A blocking task owns the connection
    // only while executing SQL, never during network I/O.
    pub async fn db<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Connection) -> ApiResult<T> + Send + 'static,
    ) -> ApiResult<T> {
        let mut conn = self.db.clone().lock_owned().await;
        tokio::task::spawn_blocking(move || f(&mut conn))
            .await
            .map_err(|_| Error::storage())?
    }

    pub fn allow(&self, scope: &'static str, ip: IpAddr, limit: u32) -> ApiResult<()> {
        let mut entries = self.limits.lock().unwrap();
        let now = now();
        if entries.len() >= 16384 && !entries.contains_key(&(scope, ip)) {
            return Err(Error::limit());
        }
        let entry = entries.entry((scope, ip)).or_insert((now + 60000, 0));
        if entry.0 <= now {
            *entry = (now + 60000, 0)
        }
        if entry.1 >= limit {
            return Err(Error::limit());
        }
        entry.1 += 1;
        Ok(())
    }
}
