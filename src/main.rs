mod channels;
mod delivery;
mod inbox;
mod mail;
mod providers;
mod public;
mod state;

use axum::{
    Json, Router,
    extract::{ConnectInfo, FromRequest, Path, Request, State},
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use state::{App, Config, digest, now, token};
use std::{net::SocketAddr, time::Duration};
use subtle::ConstantTimeEq;

type ApiResult<T = Json<Value>> = Result<T, Error>;
#[derive(Debug)]
struct Error(StatusCode, &'static str);
impl Error {
    fn bad(code: &'static str) -> Self {
        Self(StatusCode::BAD_REQUEST, code)
    }

    fn conflict(code: &'static str) -> Self {
        Self(StatusCode::CONFLICT, code)
    }

    fn missing() -> Self {
        Self(StatusCode::NOT_FOUND, "missing")
    }

    fn storage() -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, "storage")
    }

    fn limit() -> Self {
        Self(StatusCode::TOO_MANY_REQUESTS, "limit")
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::QueryReturnedNoRows => Self::missing(),
            _ => Self::storage(),
        }
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        let mut response = (self.0, Json(json!({"error":self.1}))).into_response();
        if self.0 == StatusCode::TOO_MANY_REQUESTS {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, "60".parse().unwrap());
        }
        response
    }
}

struct Input<T, const MAX: usize = 32768>(T);
impl<T: DeserializeOwned + Send, const MAX: usize> FromRequest<App> for Input<T, MAX> {
    type Rejection = Error;
    async fn from_request(req: Request, _: &App) -> ApiResult<Self> {
        if !hdr(req.headers(), "content-type")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("application/json")
        {
            return Err(Error(StatusCode::UNSUPPORTED_MEDIA_TYPE, "json"));
        }
        let data = axum::body::to_bytes(req.into_body(), MAX)
            .await
            .map_err(|_| Error(StatusCode::PAYLOAD_TOO_LARGE, "size"))?;
        serde_json::from_slice(&data)
            .map(Self)
            .map_err(|_| Error::bad("json"))
    }
}

fn hdr<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

fn router(app: App) -> Router {
    let admin = Router::new()
        .route("/api/admin/login", post(login))
        .route("/api/admin/logout", post(logout))
        .route(
            "/api/admin/projects",
            get(inbox::projects).post(inbox::create_project),
        )
        .route(
            "/api/admin/projects/{slug}",
            axum::routing::put(inbox::edit_project),
        )
        .route("/api/admin/projects/{slug}/qr", get(inbox::qr))
        .route("/api/admin/workspace", get(inbox::workspace))
        .route("/api/admin/retry", post(inbox::retry))
        .route(
            "/api/admin/channels",
            get(channels::list).post(channels::save),
        )
        .route("/api/admin/channels/test", post(channels::test))
        .route("/api/admin/channels/{id}", delete(channels::remove))
        .route("/api/admin/channels/{id}/retry", post(channels::retry))
        .route("/api/admin/tickets", get(inbox::list))
        .route(
            "/api/admin/tickets/{id}",
            get(public::detail)
                .patch(inbox::update)
                .delete(inbox::remove),
        )
        .route("/api/admin/files/{id}", get(inbox::file))
        .route_layer(middleware::from_fn_with_state(app.clone(), authorize));
    Router::new()
        .merge(admin)
        .route("/", get(page))
        .route("/p/{slug}", get(page))
        .route("/track", get(page))
        .route("/{asset}", get(asset))
        .route("/healthz", get(health))
        .route("/api/projects/{slug}", get(public::project))
        .route(
            "/api/projects/{slug}/feedback",
            post(public::submit).options(|| async { StatusCode::NO_CONTENT }),
        )
        .route("/api/thread", get(public::thread).post(public::followup))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

async fn page() -> impl IntoResponse {
    axum::response::Html(include_str!("../web/index.html"))
}

async fn asset(Path(name): Path<String>) -> Response {
    let (mime, data) = match name.as_str() {
        "app.js" => ("text/javascript", include_str!("../web/app.js")),
        "common.js" => ("text/javascript", include_str!("../web/common.js")),
        "projects.js" => ("text/javascript", include_str!("../web/projects.js")),
        "notifications.js" => ("text/javascript", include_str!("../web/notifications.js")),
        "form.js" => ("text/javascript", include_str!("../web/form.js")),
        "widget.js" => ("text/javascript", include_str!("../web/widget.js")),
        "style.css" => ("text/css", include_str!("../web/style.css")),
        "logo.svg" => ("image/svg+xml", include_str!("../web/logo.svg")),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    ([(header::CONTENT_TYPE, mime)], data).into_response()
}

async fn health(State(app): State<App>) -> ApiResult {
    app.db(|db| {
        db.execute_batch("SELECT 1")?;
        Ok(())
    })
    .await
    .map_err(|_| Error(StatusCode::SERVICE_UNAVAILABLE, "unavailable"))?;
    Ok(Json(json!({"ok":true})))
}

async fn guard(State(app): State<App>, req: Request, next: Next) -> Response {
    let p = req.uri().path();
    let frame = if p.starts_with("/p/") || p == "/track" {
        "*"
    } else {
        "'none'"
    };
    let submit = p.starts_with("/api/projects/") && p.ends_with("/feedback");
    let mut response = match dispatch(app, req, next, submit).await {
        Ok(r) => r,
        Err(e) => e.into_response(),
    };
    let h = response.headers_mut();
    h.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(
        "permissions-policy",
        "camera=(), microphone=(), geolocation=()".parse().unwrap(),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        format!("default-src 'self'; img-src 'self' blob: data:; style-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors {frame}")
            .parse()
            .unwrap(),
    );
    if submit {
        for (k, v) in [
            ("access-control-allow-origin", "*"),
            ("access-control-allow-methods", "POST"),
            ("access-control-allow-headers", "Content-Type"),
            ("access-control-max-age", "600"),
        ] {
            h.insert(k, v.parse().unwrap());
        }
    }
    response
}

async fn dispatch(app: App, req: Request, next: Next, submit: bool) -> ApiResult<Response> {
    let rule = match (req.method().as_str(), req.uri().path()) {
        ("POST", "/api/admin/login") => Some(("login", 10)),
        ("POST", "/api/admin/channels/test") => Some(("test", 20)),
        ("POST", "/api/thread") => Some(("follow", 20)),
        ("GET" | "HEAD", "/api/thread") => Some(("read", 90)),
        ("POST", _) if submit => Some(("create", 12)),
        _ => None,
    };
    let mut _permit = None;
    if let Some((scope, limit)) = rule {
        let peer = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip().to_canonical())
            .unwrap_or(std::net::Ipv4Addr::LOCALHOST.into());
        let ip = if app.config.proxy.is_some_and(|p| p.contains(&peer)) {
            hdr(req.headers(), "x-real-ip").parse().unwrap_or(peer)
        } else {
            peer
        };
        app.allow(scope, ip, limit)?;
        if submit {
            _permit = Some(app.uploads.try_acquire().map_err(|_| Error::limit())?);
        }
    }
    tokio::time::timeout(Duration::from_secs(45), next.run(req))
        .await
        .map_err(|_| Error(StatusCode::REQUEST_TIMEOUT, "timeout"))
}

fn session_id(h: &HeaderMap) -> [u8; 32] {
    let cookie = hdr(h, "cookie")
        .split(';')
        .find_map(|c| c.trim().strip_prefix("of_session="))
        .unwrap_or_default();
    digest(cookie.as_bytes())
}

async fn authorize(State(app): State<App>, req: Request, next: Next) -> ApiResult<Response> {
    let h = req.headers();
    if hdr(h, "x-openfeedback") != "1" || !matches!(hdr(h, "sec-fetch-site"), "" | "same-origin") {
        return Err(Error(StatusCode::FORBIDDEN, "forbidden"));
    }
    if req.uri().path() != "/api/admin/login"
        && app
            .sessions
            .lock()
            .unwrap()
            .get(&session_id(h))
            .copied()
            .unwrap_or(0)
            <= now()
    {
        return Err(Error(StatusCode::UNAUTHORIZED, "auth"));
    }
    Ok(next.run(req).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Login {
    #[serde(default)]
    token: String,
}

async fn login(
    State(app): State<App>,
    headers: HeaderMap,
    Input(body): Input<Login, 4096>,
) -> ApiResult<Response> {
    if !bool::from(app.config.admin.ct_eq(&digest(body.token.as_bytes()))) {
        return Err(Error(StatusCode::UNAUTHORIZED, "wrong"));
    }
    let key = token::<32>();
    let mut sessions = app.sessions.lock().unwrap();
    sessions.remove(&session_id(&headers));
    sessions.insert(digest(key.as_bytes()), now() + 43_200_000);
    Ok(cookie(&app, &key, 43200))
}

async fn logout(State(app): State<App>, headers: HeaderMap) -> Response {
    app.sessions.lock().unwrap().remove(&session_id(&headers));
    cookie(&app, "", 0)
}

fn cookie(app: &App, key: &str, age: u32) -> Response {
    let secure = if app.config.origin.starts_with("https://") {
        "; Secure"
    } else {
        ""
    };
    (
        [(
            header::SET_COOKIE,
            format!("of_session={key}; Path=/api/admin/; Max-Age={age}; HttpOnly; SameSite=Strict{secure}"),
        )],
        Json(json!({"ok":true})),
    )
        .into_response()
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // These commands must not open a database or create local secret files.
    match std::env::args_os()
        .nth(1)
        .as_deref()
        .and_then(|arg| arg.to_str())
    {
        Some("--version" | "-V") => {
            println!(
                "OpenFeedback {} (SQLite {})",
                env!("CARGO_PKG_VERSION"),
                rusqlite::version()
            );
            return Ok(());
        }
        Some("--help" | "-h") => {
            println!(
                "OpenFeedback {}\nRun openfeedback to start the server.\nDefaults: OF_ADDR=127.0.0.1:8787 OF_DATA=data\nSetup: https://github.com/wenjinglabs/OpenFeedback",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(());
        }
        Some(_) => anyhow::bail!("Unknown option. Use --help for usage."),
        None => {}
    }
    let config = Config::load()?;
    let addr = config.addr.clone();
    let app = App::open(config)?;
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    eprintln!(
        "OpenFeedback {} • {}",
        env!("CARGO_PKG_VERSION"),
        if app.config.origin.is_empty() {
            format!("http://{addr}")
        } else {
            app.config.origin.clone()
        }
    );
    let (stop, rx) = tokio::sync::watch::channel(());
    let worker = (!app.config.pause).then(|| tokio::spawn(delivery::run(app.clone(), rx)));
    let result = axum::serve(
        listener,
        router(app).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown())
    .await;
    drop(stop);
    if let Some(task) = worker {
        task.await?;
    }
    result?;
    Ok(())
}

async fn shutdown() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM");
        tokio::select! {
            _ = term.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests;
