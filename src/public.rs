use crate::{
    ApiResult, App, Error, HeaderMap, Input, Json, Path, State, StatusCode, Value, delivery,
    digest, hdr, json, now, token,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{params, types::Value as SqlValue};
use serde::Deserialize;
use std::io::Cursor;

pub async fn project(State(app): State<App>, Path(slug): Path<String>) -> ApiResult {
    app.db(move |db| {
        Ok(Json(json!(db.query_row(
            "SELECT slug,name,color,prompt,paused FROM projects WHERE slug=?",
            [slug],
            crate::inbox::project_row
        )?)))
    })
    .await
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Submission {
    title: String,
    text: String,
    kind: String,
    version: String,
    platform: String,
    contact: String,
    files: Vec<Upload>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Upload {
    name: String,
    data: String,
}

fn validate(name: &str, data: &[u8]) -> ApiResult<&'static str> {
    let bad = || Error::bad("file");
    if data.is_empty()
        || name.is_empty()
        || name.chars().count() > 120
        || name.contains(['/', '\\'])
        || name.chars().any(char::is_control)
    {
        return Err(bad());
    }
    let ext = name
        .rsplit_once('.')
        .ok_or_else(bad)?
        .1
        .to_ascii_lowercase();
    match ext.as_str() {
        "txt" | "log" if !data.contains(&0) && std::str::from_utf8(data).is_ok() => {
            Ok("text/plain")
        }
        "jpg" | "jpeg" | "png" => {
            let reader = image::ImageReader::new(Cursor::new(data))
                .with_guessed_format()
                .map_err(|_| bad())?;
            let mime = match reader.format() {
                Some(image::ImageFormat::Png) => "image/png",
                Some(image::ImageFormat::Jpeg) => "image/jpeg",
                _ => return Err(bad()),
            };
            let (w, h) = reader.into_dimensions().map_err(|_| bad())?;
            if w == 0 || h == 0 || w > 12000 || h > 12000 || w * h > 32_000_000 {
                return Err(bad());
            }
            Ok(mime)
        }
        _ => Err(bad()),
    }
}

pub async fn submit(
    State(app): State<App>,
    Path(slug): Path<String>,
    Input(mut s): Input<Submission, 6291456>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    s.text = s.text.trim().into();
    s.title = s.title.trim().into();
    if s.kind.is_empty() {
        s.kind = "other".into()
    }
    if s.text.is_empty()
        || s.text.chars().count() > 5000
        || s.title.chars().count() > 120
        || !matches!(s.kind.as_str(), "bug" | "idea" | "other")
        || s.contact.chars().count() > 200
        || s.version.chars().count() > 80
        || s.platform.chars().count() > 120
    {
        return Err(Error::bad("fields"));
    }
    if s.title.is_empty() {
        let first = s.text.lines().next().unwrap_or_default();
        s.title = if first.chars().count() > 72 {
            first.chars().take(71).chain(['…']).collect()
        } else {
            first.into()
        };
    }
    if s.files.len() > 3 {
        return Err(Error::bad("size"));
    }
    let mut files = vec![];
    let mut total = 0i64;
    for file in s.files {
        let data = STANDARD.decode(file.data).map_err(|_| Error::bad("file"))?;
        total += data.len() as i64;
        if total > 4 * 1024 * 1024 {
            return Err(Error(StatusCode::PAYLOAD_TOO_LARGE, "size"));
        }
        let mime = validate(&file.name, &data)?;
        files.push((file.name, mime, data));
    }
    let code = token::<16>();
    let hash = digest(code.as_bytes());
    let budget = app.config.budget;
    let legacy = !app.config.hook.is_empty();
    app.db(move |db| {
        let tx = db.transaction()?;
        let paused: bool = tx.query_row("SELECT paused FROM projects WHERE slug=?", [&slug], |r| r.get(0))?;
        if paused {
            return Err(Error::conflict("paused"));
        }
        if total > 0 {
            let used: i64 = tx.query_row("SELECT coalesce(sum(length(data)),0) FROM files", [], |r| r.get(0))?;
            if used + total > budget {
                return Err(Error(StatusCode::INSUFFICIENT_STORAGE, "quota"));
            }
        }
        let at = now();
        tx.execute(
            "INSERT INTO tickets(project,digest,kind,title,contact,version,platform,created,updated) VALUES(?,?,?,?,?,?,?,?,?)",
            params![slug, hash, s.kind, s.title, s.contact.trim(), s.version.trim(), s.platform.trim(), at, at],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO messages(ticket,role,text,created) VALUES(?,'user',?,?)",
            params![id, s.text, at],
        )?;
        for (name, mime, data) in files {
            tx.execute("INSERT INTO files(ticket,name,mime,data) VALUES(?,?,?,?)", params![id, name, mime, data])?;
        }
        delivery::enqueue(&tx, id, &slug, "feedback.created", at, legacy)?;
        tx.commit()?;
        Ok((StatusCode::CREATED, Json(json!({"id":id,"code":code}))))
    })
    .await
}

fn receipt(headers: &HeaderMap) -> [u8; 32] {
    let input = hdr(headers, "authorization");
    let code = input
        .strip_prefix("Bearer ")
        .unwrap_or(input)
        .trim()
        .to_ascii_uppercase();
    digest(code.as_bytes())
}

pub async fn thread(State(app): State<App>, headers: HeaderMap) -> ApiResult {
    read(app, SqlValue::Blob(receipt(&headers).to_vec()), false).await
}

pub async fn detail(State(app): State<App>, Path(id): Path<i64>) -> ApiResult {
    read(app, SqlValue::Integer(id), true).await
}

async fn read(app: App, arg: SqlValue, admin: bool) -> ApiResult {
    app.db(move |db| {
        let key = if admin { "t.id" } else { "digest" };
        let sql = format!(
            "SELECT t.id,project,title,status,kind,priority,contact,version,platform,created,revision,p.name
             FROM tickets t JOIN projects p ON p.slug=t.project WHERE {key}=?"
        );
        let (id, mut result) = db.query_row(&sql, [arg], |r| {
            let id = r.get::<_, i64>(0)?;
            let mut data = json!({
                "id": id,
                "project": r.get::<_, String>(1)?,
                "title": r.get::<_, String>(2)?,
                "status": r.get::<_, String>(3)?,
                "kind": r.get::<_, String>(4)?,
                "created": r.get::<_, i64>(9)?,
                "name": r.get::<_, String>(11)?
            });
            if admin {
                for (i, key) in ["priority", "contact", "version", "platform"].iter().enumerate() {
                    data[*key] = Value::String(r.get(i + 5)?);
                }
                data["revision"] = Value::from(r.get::<_, i64>(10)?);
            }
            Ok((id, data))
        })?;
        if admin {
            let mut stmt = db.prepare("SELECT id,name,mime,length(data) FROM files WHERE ticket=? ORDER BY id")?;
            let files = stmt
                .query_map([id], |r| Ok(json!({
                    "id": r.get::<_, i64>(0)?,
                    "name": r.get::<_, String>(1)?,
                    "type": r.get::<_, String>(2)?,
                    "size": r.get::<_, i64>(3)?
                })))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            result["files"] = Value::Array(files);
        }
        let mut stmt = db.prepare("SELECT role,text,created FROM messages WHERE ticket=? AND (? OR role!='note') ORDER BY id")?;
        let messages = stmt
            .query_map(params![id, admin], |r| Ok(json!({"role":r.get::<_,String>(0)?,"text":r.get::<_,String>(1)?,"created":r.get::<_,i64>(2)?})))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        result["messages"] = Value::Array(messages);
        Ok(Json(result))
    })
    .await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Follow {
    text: String,
}

pub async fn followup(
    State(app): State<App>,
    headers: HeaderMap,
    Input(body): Input<Follow>,
) -> ApiResult {
    let hash = receipt(&headers);
    let text = body.text.trim().to_owned();
    if text.is_empty() || text.chars().count() > 5000 {
        return Err(Error::bad("fields"));
    }
    let legacy = !app.config.hook.is_empty();
    app.db(move |db| {
        let tx = db.transaction()?;
        let (id, slug, status): (i64, String, String) = tx.query_row(
            "SELECT id,project,status FROM tickets WHERE digest=?",
            [hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if status == "closed" {
            return Err(Error::conflict("closed"));
        }
        let n: i64 = tx.query_row(
            "SELECT count(*) FROM messages WHERE ticket=? AND role='user'",
            [id],
            |r| r.get(0),
        )?;
        if n >= 100 {
            return Err(Error::conflict("full"));
        }
        let at = now();
        tx.execute(
            "INSERT INTO messages(ticket,role,text,created) VALUES(?,'user',?,?)",
            params![id, text, at],
        )?;
        tx.execute(
            "UPDATE tickets SET status='new',updated=?,revision=revision+1 WHERE id=?",
            params![at, id],
        )?;
        delivery::enqueue(&tx, id, &slug, "feedback.followup", at, legacy)?;
        tx.commit()?;
        Ok(Json(json!({"ok":true})))
    })
    .await
}
