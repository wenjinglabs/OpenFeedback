use crate::{ApiResult, App, Serialize, Value, channels::Channel, json, now, providers};
use chrono::{DateTime, Timelike, Utc};
use rusqlite::{Connection, OptionalExtension, params};
use std::{collections::HashMap, time::Duration};
use tokio::time::interval;

#[derive(Default, Serialize)]
pub struct Event {
    pub event: String,
    pub project: String,
    pub time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub link: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<Value>,
}

pub fn enqueue(
    db: &Connection,
    ticket: i64,
    project: &str,
    event: &str,
    at: i64,
    legacy: bool,
) -> ApiResult<()> {
    db.execute(
        "INSERT INTO deliveries(channel,ticket,message,event,created,due)
 SELECT id,?1,(SELECT max(id) FROM messages WHERE ticket=?1 AND role='user'),?2,?3,?3
 FROM channels WHERE enabled=1 AND (project='' OR project=?4) AND ?2 IN (SELECT value FROM json_each(events))",
        params![ticket, event, at, project],
    )?;
    if legacy {
        let payload = json!({"event":event,"project":project,"id":ticket,"time":at})
            .to_string()
            .into_bytes();
        db.execute(
            "INSERT INTO outbox(ticket,payload,due) VALUES(?,?,?)",
            params![ticket, payload, at],
        )?;
    }
    Ok(())
}

pub fn local_time(at: i64, offset: i32) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(at + i64::from(offset) * 60000).unwrap_or_default()
}

pub fn daily(db: &mut Connection, at: i64) -> ApiResult<()> {
    let tx = db.transaction()?;
    let records = tx
        .prepare(
            "SELECT id,project,offset,last_day FROM channels WHERE enabled=1 AND 'feedback.daily' IN (SELECT value FROM json_each(events))",
        )?
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i32>(2)?, r.get::<_, String>(3)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, slug, offset, last_day) in records {
        let local = local_time(at, offset);
        let day = local.date_naive().to_string();
        if local.hour() < 9 || day <= last_day {
            continue;
        }
        let midnight = local
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
            - i64::from(offset) * 60000;
        let start = midnight - 86_400_000;
        let (created, waiting): (i64, i64) = tx.query_row(
            "SELECT count(*) FILTER(WHERE created>=?1 AND created<?2),count(*) FILTER(WHERE status IN ('new','active')) FROM tickets WHERE ?3='' OR project=?3",
            params![start, midnight, slug],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let summary = json!({"created":created,"waiting":waiting,"date":local_time(start,offset).date_naive().to_string()});
        tx.execute(
            "INSERT INTO deliveries(channel,event,created,due,digest) VALUES(?,'feedback.daily',?,?,?)",
            params![id, at, at, summary.to_string()],
        )?;
        tx.execute(
            "UPDATE channels SET last_day=? WHERE id=?",
            params![day, id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

const MAX_IN_FLIGHT: usize = 8;

async fn due_channels(app: &App) -> ApiResult<Vec<i64>> {
    app.db(|db| {
        let mut stmt = db.prepare(
            "SELECT d.channel FROM deliveries d JOIN channels c ON c.id=d.channel
             WHERE c.enabled=1 AND d.due<=? AND d.attempts<6
             GROUP BY d.channel ORDER BY min(d.due)",
        )?;
        let ids = stmt
            .query_map([now()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(ids)
    })
    .await
}

// At most one delivery is active per channel. Slow destinations cannot stall the rest.
pub async fn run(app: App, mut stop: tokio::sync::watch::Receiver<()>) {
    let legacy = (!app.config.hook.is_empty())
        .then(|| tokio::spawn(legacy_worker(app.clone(), stop.clone())));
    let mut jobs = HashMap::<i64, tokio::task::JoinHandle<()>>::new();
    let mut tick = interval(Duration::from_secs(1));
    let mut digest = interval(Duration::from_secs(60));
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = digest.tick() => {
                if app.db(|db| daily(db, now())).await.is_err() {
                    eprintln!("Unable to schedule daily notifications");
                }
                continue;
            }
            _ = tick.tick() => {}
        }
        jobs.retain(|_, task| !task.is_finished());
        if jobs.len() >= MAX_IN_FLIGHT {
            continue;
        }
        let Ok(ids) = due_channels(&app).await else {
            eprintln!("Unable to read notification queue");
            continue;
        };
        for id in ids {
            if jobs.len() >= MAX_IN_FLIGHT {
                break;
            }
            jobs.entry(id).or_insert_with(|| {
                let app = app.clone();
                tokio::spawn(async move {
                    if send_next(&app, id).await.is_err() {
                        eprintln!("Could not process channel {id}");
                    }
                })
            });
        }
    }
    // Finish recording in-flight sends so a graceful restart won't replay them.
    for task in jobs.into_values().chain(legacy) {
        let _ = task.await;
    }
}

struct Job {
    channel: i64,
    id: i64,
    attempt: u32,
    revision: i64,
    config: ApiResult<Channel>,
    event: Event,
}

fn next_job(db: &Connection, channel: i64, key: &[u8; 32], origin: &str) -> ApiResult<Option<Job>> {
    let job = db
        .query_row(
            "SELECT d.id,c.kind,c.config,c.revision,d.event,d.created,d.ticket,d.digest,d.attempts,
 coalesce(substr(m.text,1,180),''),coalesce(t.project,c.project)
 FROM deliveries d JOIN channels c ON c.id=d.channel LEFT JOIN tickets t ON t.id=d.ticket
 LEFT JOIN messages m ON m.id=d.message AND m.role='user' AND m.ticket=d.ticket
 WHERE c.id=? AND c.enabled=1 AND d.attempts<6 AND d.due<=? ORDER BY d.due,d.id LIMIT 1",
            params![channel, now()],
            |r| {
                let config = Channel::open(&r.get::<_, String>(1)?, &r.get::<_, Vec<u8>>(2)?, key);
                let mut event = Event {
                    event: r.get(4)?,
                    time: r.get(5)?,
                    id: r.get(6)?,
                    project: r.get(10)?,
                    link: origin.into(),
                    ..Default::default()
                };
                if let Some(id) = event.id {
                    if !origin.is_empty() {
                        event.link = format!("{origin}/?ticket={id}")
                    }
                    if config.as_ref().is_ok_and(|c| c.preview) {
                        event.preview = r.get(9)?
                    }
                } else {
                    event.summary = serde_json::from_str(&r.get::<_, String>(7)?).ok()
                }
                Ok(Job {
                    channel,
                    id: r.get(0)?,
                    attempt: r.get(8)?,
                    revision: r.get(3)?,
                    config,
                    event,
                })
            },
        )
        .optional()?;
    Ok(job)
}

fn record(db: &mut Connection, job: Job, status: &str) -> ApiResult<()> {
    let tx = db.transaction()?;
    let at = now();
    let changed = tx.execute(
        "UPDATE channels SET last_at=?,last_result=? WHERE id=? AND revision=?",
        params![at, status, job.channel, job.revision],
    )?;
    if status == "ok" {
        tx.execute("DELETE FROM deliveries WHERE id=?", [job.id])?;
    } else if changed == 1 {
        tx.execute(
            "UPDATE deliveries SET attempts=attempts+1,due=? WHERE id=?",
            params![at + (10_000i64 << job.attempt), job.id],
        )?;
    }
    tx.commit()?;
    Ok(())
}

async fn send_next(app: &App, channel: i64) -> ApiResult<()> {
    let origin = app.config.origin.clone();
    let key = app.cipher_key;
    let Some(job) = app
        .db(move |db| next_job(db, channel, &key, &origin))
        .await?
    else {
        return Ok(());
    };
    let status = match &job.config {
        Ok(c) => providers::send(c, &job.event, &format!("channel-{channel}-{}", job.id)).await,
        Err(_) => "locked".to_owned(),
    };
    app.db(move |db| record(db, job, &status)).await
}

async fn legacy_worker(app: App, mut stop: tokio::sync::watch::Receiver<()>) {
    let mut tick = interval(Duration::from_secs(2));
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = tick.tick() => {}
        }
        let job = app
            .db(|db| {
                Ok(db
                    .query_row(
                        "SELECT id,payload,attempts FROM outbox WHERE due<=? AND attempts<6 ORDER BY due,id LIMIT 1",
                        [now()],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?, r.get::<_, u32>(2)?)),
                    )
                    .optional()?)
            })
            .await;
        let Ok(Some((id, data, attempt))) = job else {
            continue;
        };
        let ok = providers::legacy(&app.config.hook, &app.config.secret, id, data).await;
        let _ = app
            .db(move |db| {
                if ok {
                    db.execute("DELETE FROM outbox WHERE id=?", [id])?;
                } else {
                    db.execute(
                        "UPDATE outbox SET attempts=attempts+1,due=? WHERE id=?",
                        params![now() + (10_000i64 << attempt), id],
                    )?;
                }
                Ok(())
            })
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{CHANNELS, Fixture, TICKET, webhook};

    #[tokio::test]
    async fn queues_are_isolated_and_retry_only_failed_deliveries() {
        let mut f = Fixture::new().await;
        f.call("POST", CHANNELS, webhook(), 200).await;
        let mut other = webhook();
        other["events"] = json!(["feedback.followup", "feedback.high"]);
        other["preview"] = true.into();
        f.call("POST", CHANNELS, other, 200).await;
        f.call(
            "POST",
            "/api/admin/projects",
            json!({"slug":"another","name":"Another"}),
            200,
        )
        .await;
        f.create().await;
        f.call(
            "POST",
            "/api/projects/another/feedback",
            json!({"text":"unrelated"}),
            201,
        )
        .await;
        f.call("POST", "/api/thread", json!({"text":"user update"}), 200)
            .await;
        f.call(
            "PATCH",
            TICKET,
            json!({"revision":2,"priority":"high","note":true,"text":"never send"}),
            200,
        )
        .await;
        f.call(
            "PATCH",
            TICKET,
            json!({"revision":3,"priority":"high"}),
            200,
        )
        .await;
        let key = f.app.cipher_key;
        f.app
            .db(move |db| {
                assert_eq!(
                    db.query_row("SELECT count(*) FROM deliveries", [], |r| r
                        .get::<_, i64>(0))?,
                    5
                );
                for attempt in 0..6 {
                    db.execute(
                        "UPDATE deliveries SET due=0 WHERE channel=1 AND event='feedback.created'",
                        [],
                    )?;
                    let job = next_job(db, 1, &key, "https://feedback.example.invalid")?.unwrap();
                    assert_eq!(job.attempt, attempt);
                    assert_eq!(job.event.event, "feedback.created");
                    assert_eq!(job.event.link, "https://feedback.example.invalid/?ticket=1");
                    assert!(job.event.preview.is_empty());
                    let start = now();
                    record(db, job, "provider_93000")?;
                    let due: i64 = db.query_row(
                        "SELECT due FROM deliveries WHERE channel=1 AND event='feedback.created'",
                        [],
                        |r| r.get(0),
                    )?;
                    assert!(due >= start + (10_000 << attempt));
                }
                for event in ["feedback.followup", "feedback.high"] {
                    let job = next_job(db, 2, &key, "")?.unwrap();
                    assert_eq!(job.event.event, event);
                    assert_eq!(job.event.preview, "user update");
                    assert!(!json!(job.event).to_string().contains("never send"));
                    record(db, job, "ok")?;
                }
                assert!(next_job(db, 2, &key, "")?.is_none());
                Ok(())
            })
            .await
            .unwrap();
        let list = f.get(CHANNELS, 200).await;
        assert_eq!(list["channels"][0]["failed"], 1);
        assert_eq!(list["channels"][0]["pending"], 2);
        assert_eq!(list["channels"][1]["result"], "ok");
        assert_eq!(
            f.call("POST", "/api/admin/channels/1/retry", json!({}), 200)
                .await["queued"],
            1
        );
        let mut first = list["channels"][0]["config"].clone();
        first["enabled"] = false.into();
        f.call("POST", CHANNELS, first, 200).await;
        assert_eq!(f.get(CHANNELS, 200).await["channels"][0]["pending"], 0);
    }

    #[tokio::test]
    async fn digest_once_per_local_day_at_nine() {
        let mut f = Fixture::new().await;
        let mut c = webhook();
        c["events"] = json!(["feedback.daily"]);
        c["offset"] = 480.into();
        f.call("POST", CHANNELS, c, 200).await;
        f.create().await;
        let key = f.app.cipher_key;
        f.app
            .db(move |db| {
                let at = DateTime::parse_from_rfc3339("2026-03-02T09:00:00+08:00")
                    .unwrap()
                    .timestamp_millis();
                db.execute("UPDATE channels SET last_day='2026-03-01'", [])?;
                db.execute("UPDATE tickets SET created=?", [at - 86_400_000])?;
                daily(db, at - 1)?;
                assert!(next_job(db, 1, &key, "")?.is_none());
                daily(db, at)?;
                daily(db, at + 3600000)?;
                db.execute("UPDATE deliveries SET due=0", [])?;
                let job = next_job(db, 1, &key, "")?.unwrap();
                assert_eq!(
                    job.event.summary,
                    Some(json!({"date":"2026-03-01","created":1,"waiting":1}))
                );
                assert!(job.event.id.is_none());
                record(db, job, "ok")?;
                assert!(next_job(db, 1, &key, "")?.is_none());
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn worker_records_unreadable_configuration_and_stops_cleanly() {
        let mut f = Fixture::new().await;
        f.call("POST", CHANNELS, webhook(), 200).await;
        f.create().await;
        f.app
            .db(|db| {
                db.execute("UPDATE channels SET config=x'00'", [])?;
                Ok(())
            })
            .await
            .unwrap();
        let (stop, rx) = tokio::sync::watch::channel(());
        let worker = tokio::spawn(run(f.app.clone(), rx));
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let attempts = f
                    .app
                    .db(|db| {
                        Ok(db.query_row("SELECT attempts FROM deliveries", [], |r| {
                            r.get::<_, i64>(0)
                        })?)
                    })
                    .await
                    .unwrap();
                if attempts == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        drop(stop);
        worker.await.unwrap();
        assert_eq!(
            f.get(CHANNELS, 200).await["channels"][0]["result"],
            "locked"
        );
    }
}
