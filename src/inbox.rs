use crate::{
    ApiResult, App, Deserialize, Error, HeaderMap, Input, IntoResponse, Json, Path, Response,
    Serialize, State, delivery, hdr, header, json, now,
};

use axum::extract::Query;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use rusqlite::{Row, params, params_from_iter};
use std::{collections::HashMap, io::Cursor};

#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    slug: String,
    name: String,
    color: String,
    prompt: String,
    paused: bool,
}

pub fn project_row(r: &Row) -> rusqlite::Result<Project> {
    Ok(Project {
        slug: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        prompt: r.get(3)?,
        paused: r.get(4)?,
    })
}

fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && !s.starts_with('-')
        && s.bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

pub async fn projects(State(app): State<App>) -> ApiResult {
    let (list, failed, channels) = app
        .db(|db| {
            let list = db
                .prepare("SELECT slug,name,color,prompt,paused FROM projects ORDER BY rowid")?
                .query_map([], project_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let failed =
                db.query_row("SELECT count(*) FROM outbox WHERE attempts>=6", [], |r| {
                    r.get::<_, i64>(0)
                })?;
            let channels = db.query_row(
                "SELECT count(*) FROM deliveries WHERE attempts>=6",
                [],
                |r| r.get::<_, i64>(0),
            )?;
            Ok((list, failed, channels))
        })
        .await?;
    Ok(Json(
        json!({"projects":list,"origin":app.config.origin,"webhook":!app.config.hook.is_empty(),"failed":failed,"failedChannels":channels}),
    ))
}

pub async fn create_project(State(app): State<App>, Input(p): Input<Project, 8192>) -> ApiResult {
    save(app, p, true).await
}

pub async fn edit_project(
    State(app): State<App>,
    Path(slug): Path<String>,
    Input(p): Input<Project, 8192>,
) -> ApiResult {
    if slug != p.slug {
        return Err(Error::bad("project"));
    }
    save(app, p, false).await
}

async fn save(app: App, mut p: Project, create: bool) -> ApiResult {
    p.name = p.name.trim().into();
    p.prompt = p.prompt.trim().into();
    if p.color.is_empty() {
        p.color = "iris".into()
    }
    if !valid_slug(&p.slug)
        || p.name.is_empty()
        || p.name.chars().count() > 48
        || p.prompt.chars().count() > 180
        || !matches!(
            p.color.as_str(),
            "iris" | "blue" | "mint" | "rose" | "amber" | "ink"
        )
    {
        return Err(Error::bad("project"));
    }
    app.db(move |db| {
        let n = db.execute(
            if create {
                "INSERT INTO projects(name,color,prompt,paused,slug) VALUES(?,?,?,?,?) ON CONFLICT(slug) DO NOTHING"
            } else {
                "UPDATE projects SET name=?,color=?,prompt=?,paused=? WHERE slug=?"
            },
            params![p.name, p.color, p.prompt, p.paused, p.slug],
        )?;
        if n == 0 {
            return Err(if create {
                Error::conflict("taken")
            } else {
                Error::missing()
            });
        }
        Ok(Json(json!(p)))
    })
    .await
}

pub async fn qr(
    State(app): State<App>,
    Path(slug): Path<String>,
    headers: HeaderMap,
) -> ApiResult<Response> {
    if !valid_slug(&slug) {
        return Err(Error::bad("project"));
    }
    let origin = if app.config.origin.is_empty() {
        format!("http://{}", hdr(&headers, "host"))
    } else {
        app.config.origin.clone()
    };
    let data = tokio::task::spawn_blocking(move || {
        let code =
            qrcode::QrCode::new(format!("{origin}/p/{slug}")).map_err(|_| Error::bad("project"))?;
        let image = code
            .render::<image::Luma<u8>>()
            .min_dimensions(320, 320)
            .build();
        let mut png = Cursor::new(Vec::new());
        image
            .write_to(&mut png, image::ImageFormat::Png)
            .map_err(|_| Error::storage())?;
        Ok::<_, Error>(png.into_inner())
    })
    .await
    .map_err(|_| Error::storage())??;
    Ok(([(header::CONTENT_TYPE, "image/png")], data).into_response())
}

pub async fn file(State(app): State<App>, Path(id): Path<i64>) -> ApiResult<Response> {
    let (name, mime, data): (String, String, Vec<u8>) = app
        .db(move |db| {
            Ok(
                db.query_row("SELECT name,mime,data FROM files WHERE id=?", [id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })?,
            )
        })
        .await?;
    let value = format!(
        "attachment; filename*=UTF-8''{}",
        utf8_percent_encode(&name, NON_ALPHANUMERIC)
    );
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CONTENT_DISPOSITION, value),
        ],
        data,
    )
        .into_response())
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Filters {
    project: String,
    status: String,
    priority: String,
    kind: String,
    q: String,
    sort: String,
    page: u32,
}

pub async fn list(State(app): State<App>, Query(f): Query<Filters>) -> ApiResult {
    const SIZE: i64 = 40;
    let page = if (1..=1_000_000).contains(&f.page) {
        i64::from(f.page)
    } else {
        1
    };
    if f.q.chars().count() > 150 {
        return Err(Error::bad("fields"));
    }
    app.db(move |db| {
        let mut counts: HashMap<String, i64> = ["new", "active", "done", "closed", "all"]
            .into_iter().map(|s| (s.to_owned(), 0)).collect();
        let mut projects = HashMap::new();
        let mut stmt = db.prepare("SELECT project,status,count(*) FROM tickets GROUP BY project,status")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let (p, status, n): (String, String, i64) = (r.get(0)?, r.get(1)?, r.get(2)?);
            if f.project.is_empty() || f.project == p {
                *counts.entry(status.clone()).or_default() += n;
                *counts.get_mut("all").unwrap() += n;
            }
            if status == "new" {
                projects.insert(p, n);
            }
        }
        let mut filter = String::from(" WHERE 1=1");
        let mut args: Vec<String> = Vec::new();
        for (key, val) in [("project", f.project), ("status", f.status), ("kind", f.kind), ("priority", f.priority)] {
            if !val.is_empty() {
                filter.push_str(&format!(" AND {key}=?"));
                args.push(val);
            }
        }
        let term = f.q.trim();
        if let Some(id) = term.strip_prefix('#').and_then(|v| v.parse::<i64>().ok()).filter(|n| *n > 0) {
            filter.push_str(" AND id=?");
            args.push(id.to_string());
        } else if !term.is_empty() {
            filter.push_str(
                " AND (cast(id as text)=? OR instr(lower(title),lower(?))
                    OR instr(lower(contact),lower(?)) OR instr(lower(version),lower(?))
                    OR EXISTS(SELECT 1 FROM messages WHERE ticket=tickets.id
                              AND instr(lower(text),lower(?))))"
            );
            args.extend(std::iter::repeat_n(term.to_owned(), 5));
        }
        let total: i64 = db.query_row(&format!("SELECT count(*) FROM tickets{filter}"), params_from_iter(&args), |r| r.get(0))?;
        let order = match f.sort.as_str() {
            "oldest" => "updated,id",
            "priority" => "CASE priority WHEN 'high' THEN 0 WHEN 'normal' THEN 1 ELSE 2 END,updated DESC,id DESC",
            _ => "updated DESC,id DESC",
        };
        let sql = format!(
            "SELECT id,project,title,kind,status,priority,created,updated,version,
 (SELECT substr(text,1,140) FROM messages WHERE ticket=tickets.id AND role!='note' ORDER BY id DESC LIMIT 1),
 EXISTS(SELECT 1 FROM files WHERE ticket=tickets.id) FROM tickets{filter} ORDER BY {order} LIMIT {SIZE} OFFSET {}",
            (page - 1) * SIZE
        );
        let items = db
            .prepare(&sql)?
            .query_map(params_from_iter(&args), |r| {
                Ok(json!({
                "id":r.get::<_,i64>(0)?,"project":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"kind":r.get::<_,String>(3)?,
                "status":r.get::<_,String>(4)?,"priority":r.get::<_,String>(5)?,"created":r.get::<_,i64>(6)?,"updated":r.get::<_,i64>(7)?,
                "version":r.get::<_,String>(8)?,"excerpt":r.get::<_,String>(9)?,"attachment":r.get::<_,bool>(10)?
                }))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Json(json!({"items":items,"counts":counts,"projects":projects,"total":total,"pageSize":SIZE})))
    })
    .await
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Edit {
    revision: i64,
    status: String,
    priority: String,
    text: String,
    note: bool,
}

pub async fn update(
    State(app): State<App>,
    Path(id): Path<i64>,
    Input(mut body): Input<Edit>,
) -> ApiResult {
    body.text = body.text.trim().into();
    if !matches!(
        body.status.as_str(),
        "" | "new" | "active" | "done" | "closed"
    ) || !matches!(body.priority.as_str(), "" | "normal" | "low" | "high")
        || body.text.chars().count() > 5000
        || body.status.is_empty() && body.priority.is_empty() && body.text.is_empty()
    {
        return Err(Error::bad("fields"));
    }
    app.db(move |db| {
        let tx = db.transaction()?;
        let (prior, project): (String, String) = tx.query_row("SELECT priority,project FROM tickets WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let at = now();
        if tx.execute(
            "UPDATE tickets SET status=coalesce(nullif(?,''),status),priority=coalesce(nullif(?,''),priority),updated=?,revision=revision+1 WHERE id=? AND revision=?",
            params![body.status, body.priority, at, id, body.revision],
        )? != 1
        {
            return Err(Error::conflict("conflict"));
        }
        if !body.text.is_empty() {
            tx.execute(
                "INSERT INTO messages(ticket,role,text,created) VALUES(?,?,?,?)",
                params![id, if body.note { "note" } else { "admin" }, body.text, at],
            )?;
        }
        if body.priority == "high" && prior != "high" {
            delivery::enqueue(&tx, id, &project, "feedback.high", at, false)?
        }
        tx.commit()?;
        Ok(Json(json!({"ok":true})))
    })
    .await
}

#[derive(Deserialize)]
pub struct Revision {
    pub revision: i64,
}

pub async fn remove(
    State(app): State<App>,
    Path(id): Path<i64>,
    Query(q): Query<Revision>,
) -> ApiResult {
    app.db(move |db| {
        if db.execute(
            "DELETE FROM tickets WHERE id=? AND revision=?",
            [id, q.revision],
        )? != 1
        {
            return Err(Error::conflict("conflict"));
        }
        Ok(Json(json!({"ok":true})))
    })
    .await
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Offset {
    offset: i32,
}

pub async fn workspace(State(app): State<App>, Query(q): Query<Offset>) -> ApiResult {
    let offset = if (-840..=840).contains(&q.offset) {
        i64::from(q.offset) * 60000
    } else {
        0
    };
    let start = (now() + offset).div_euclid(86_400_000) * 86_400_000 - offset - 6 * 86_400_000;
    let budget = app.config.budget;
    let hook = !app.config.hook.is_empty();
    app.db(move |db| {
        let (total, waiting, resolved): (i64, i64, i64) = db.query_row(
            "SELECT count(*),count(*) FILTER(WHERE status IN ('new','active')),count(*) FILTER(WHERE status='done') FROM tickets",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let used: i64 = db.query_row("SELECT coalesce(sum(length(data)),0) FROM files", [], |r| r.get(0))?;
        let failed: i64 = db.query_row("SELECT count(*) FROM outbox WHERE attempts>=6", [], |r| r.get(0))?;
        let mut days = [0i64; 7];
        let mut stmt = db.prepare("SELECT (created-?1)/86400000,count(*) FROM tickets WHERE created>=?1 GROUP BY 1")?;
        let mut rows = stmt.query([start])?;
        while let Some(row) = rows.next()? {
            if let Some(n) = days.get_mut(row.get::<_, u32>(0)? as usize) {
                *n = row.get(1)?;
            }
        }
        Ok(Json(
            json!({"total":total,"waiting":waiting,"resolved":resolved,"days":days,"used":used,"budget":budget,"failed":failed,"webhook":hook}),
        ))
    })
    .await
}

pub async fn retry(State(app): State<App>) -> ApiResult {
    if app.config.hook.is_empty() {
        return Err(Error::conflict("disabled"));
    }
    app.db(|db| {
        let n = db.execute("UPDATE outbox SET attempts=0,due=0 WHERE attempts>=6", [])?;
        Ok(Json(json!({"queued":n})))
    })
    .await
}
