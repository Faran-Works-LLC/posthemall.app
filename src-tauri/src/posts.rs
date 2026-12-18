//! Local post content is independent of the small delivery-safety journal.
//! SQLite operations run on blocking workers. The desktop service serializes writes.
use crate::{
    publish::{Draft, Outcome, Photo},
    store::{
        Brand, Platform, Profile, Result,
        delivery::{FailureReason, PendingFailure, Record},
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, time::SystemTime};

const FILE: &str = "posts.sqlite3";
const UNAVAILABLE: &str =
    "Cannot access post history. Check the app data folder and available disk space.";
const MISSING: &str = "This post is no longer available for this brand.";
const CHANGED: &str =
    "The post or a destination changed. Open Post history and check the accounts before retrying.";
fn sql(_: rusqlite::Error) -> String {
    UNAVAILABLE.into()
}
fn timestamp() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn connect(dir: &Path) -> Result<Connection> {
    let path = dir.join(FILE);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| UNAVAILABLE)?;
    }
    let db = Connection::open(path).map_err(sql)?;
    db.execute_batch(
        "
        PRAGMA foreign_keys=ON;
        PRAGMA secure_delete=ON;
        CREATE TABLE IF NOT EXISTS posts (
          id TEXT PRIMARY KEY, brand TEXT NOT NULL, created INTEGER NOT NULL,
          body TEXT NOT NULL, search TEXT NOT NULL, media BLOB, mime TEXT, remote TEXT
        );
        CREATE INDEX IF NOT EXISTS brand_created ON posts(brand,created DESC);
        CREATE TABLE IF NOT EXISTS channels (
          post TEXT NOT NULL REFERENCES posts(id) ON DELETE CASCADE,
          platform TEXT NOT NULL, account TEXT NOT NULL, identity TEXT NOT NULL,
          batch TEXT NOT NULL, updated INTEGER NOT NULL, status TEXT NOT NULL,
          detail TEXT, permalink TEXT,
          PRIMARY KEY(post,platform), UNIQUE(batch,platform)
        );
    ",
    )
    .map_err(sql)?;
    Ok(db)
}

pub struct Attempt<'a> {
    pub batch: &'a str,
    pub retry: Option<&'a str>,
}
pub struct Archive {
    db: Connection,
    pub post: String,
    batch: String,
}
impl Archive {
    pub fn begin(
        dir: &Path,
        brand: &Brand,
        draft: &Draft,
        photo: Option<&Photo>,
        targets: &BTreeSet<Platform>,
        attempt: &Attempt<'_>,
    ) -> Result<Self> {
        let mut db = connect(dir)?;
        let tx = db.transaction().map_err(sql)?;
        let time = timestamp();
        let post = attempt.retry.unwrap_or(attempt.batch);
        let media = photo.map(|img| img.bytes.as_slice());
        if attempt.retry.is_some() {
            let exists: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM posts
                     WHERE id=? AND brand=? AND body=? AND media IS ? AND remote IS ?)",
                    params![post, brand.id, draft.text, media, draft.remote],
                    |r| r.get(0),
                )
                .map_err(sql)?;
            if !exists {
                return Err(CHANGED.into());
            }
        } else {
            tx.execute(
                "INSERT INTO posts(id,brand,created,body,search,media,mime,remote)
                 VALUES(?,?,?,?,?,?,?,?)",
                params![
                    post,
                    brand.id,
                    time,
                    draft.text,
                    draft.text.to_lowercase(),
                    media,
                    photo.map(|v| v.mime),
                    draft.remote
                ],
            )
            .map_err(sql)?;
        }
        for &p in targets {
            let profile = brand.profiles.get(&p).ok_or(CHANGED)?;
            if attempt.retry.is_some() {
                let changed = tx
                    .execute(
                        "UPDATE channels SET batch=?, updated=?, status='checking',
                        detail=NULL, permalink=NULL
                    WHERE post=? AND platform=? AND identity=? AND status='failed'",
                        params![attempt.batch, time, post, p.name(), profile.identity()],
                    )
                    .map_err(sql)?;
                if changed != 1 {
                    return Err(CHANGED.into());
                }
            } else {
                tx.execute(
                    "INSERT INTO channels(post,platform,account,identity,batch,updated,status)
                     VALUES(?,?,?,?,?,?,'checking')",
                    params![
                        post,
                        p.name(),
                        serde_json::to_string(profile).map_err(|_| CHANGED)?,
                        profile.identity(),
                        attempt.batch,
                        time
                    ],
                )
                .map_err(sql)?;
            }
        }
        tx.commit().map_err(sql)?;
        Ok(Self {
            db,
            post: post.into(),
            batch: attempt.batch.into(),
        })
    }
    // Until both journals have the reservations, a crash is provably
    // pre-dispatch, even if no matching receipt exists.
    pub fn reserved(&self, count: usize) -> Result<()> {
        let changed = self
            .db
            .execute(
                "UPDATE channels SET status='pending' WHERE batch=? AND status='checking'",
                [&self.batch],
            )
            .map_err(sql)?;
        if changed != count {
            return Err(CHANGED.into());
        }
        Ok(())
    }

    pub fn failed(&self, reason: &str) -> Result<()> {
        self.db
            .execute(
                "UPDATE channels SET status='failed',detail=?,updated=?
             WHERE batch=? AND status IN ('checking','pending')",
                params![reason, timestamp(), self.batch],
            )
            .map_err(sql)?;
        Ok(())
    }
    pub fn result(&self, p: Platform, outcome: &Outcome) -> Result<()> {
        let (status, detail) = match outcome {
            Outcome::Sent(id) => ("sent", Some(id.as_str())),
            Outcome::Failed(reason) => ("failed", Some(reason.as_str())),
            _ => ("unknown", None),
        };
        self.db
            .execute(
                "UPDATE channels SET status=?,detail=?,updated=? WHERE batch=? AND platform=?",
                params![status, detail, timestamp(), self.batch, p.name()],
            )
            .map_err(sql)?;
        Ok(())
    }
    pub fn instagram_link(&self, url: &str) -> Result<()> {
        if instagram_url(url) {
            self.db
                .execute(
                    "UPDATE channels SET permalink=?
                 WHERE batch=? AND platform='Instagram' AND status='sent'",
                    params![url, self.batch],
                )
                .map_err(sql)?;
        }
        Ok(())
    }
}

// A missing receipt alone never makes an interrupted request retryable.
// Match the attempt, not just the history entry, so replay cannot change a
// later retry, revive deleted history or overwrite an already saved result.
pub(crate) fn recover<'a>(
    dir: &Path,
    records: impl Iterator<Item = &'a Record>,
    failures: &[PendingFailure],
    startup: bool,
) -> Result<()> {
    let mut records = records.filter(|r| !r.batch_id.is_empty()).peekable();
    if !dir.join(FILE).try_exists().map_err(|_| UNAVAILABLE)? {
        // Fresh installs and legacy receipts have no associated history.
        // If the whole database disappeared, keep evidence for its return.
        if records.peek().is_some() || !failures.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        return Ok(());
    }
    let mut db = connect(dir)?;
    let tx = db.transaction().map_err(sql)?;
    let now = timestamp();
    for record in records {
        if let Some(id) = &record.post_id {
            tx.execute(
                "UPDATE channels SET status='sent',detail=?,updated=?
                 WHERE batch=? AND platform=? AND status IN ('checking','pending','unknown')",
                params![id, now, record.batch_id, record.platform.name()],
            )
            .map_err(sql)?;
        }
    }
    for failure in failures {
        let detail = match failure.reason {
            FailureReason::Interrupted => "Interrupted before sending.",
            FailureReason::Missing => "You confirmed this post is missing.",
            FailureReason::NotSent => "The post was not sent. Check the account before retrying.",
        };
        tx.execute(
            "UPDATE channels SET status='failed',detail=?,updated=?
             WHERE batch=? AND platform=? AND status IN ('checking','pending','unknown')",
            params![detail, now, failure.batch, failure.platform.name()],
        )
        .map_err(sql)?;
    }
    if startup {
        tx.execute(
            "UPDATE channels SET status='failed',detail='Interrupted before sending.',updated=? WHERE status='checking'",
            [now],
        ).map_err(sql)?;
        tx.execute(
            "UPDATE channels SET status='unknown' WHERE status='pending'",
            [],
        )
        .map_err(sql)?;
    }
    tx.commit().map_err(sql)
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Filters {
    pub query: String,
    pub platform: Option<Platform>,
    pub status: Option<String>,
    pub from: Option<i64>,
    pub until: Option<i64>,
    pub offset: u32,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Post {
    pub id: String,
    pub created: i64,
    pub text: String,
    pub has_image: bool,
    pub image: Option<String>,
    pub remote: Option<String>,
    pub channels: Vec<Channel>,
}
#[derive(Serialize)]
pub struct Channel {
    pub platform: Platform,
    pub profile: Profile,
    pub updated: i64,
    pub state: String,
    pub detail: Option<String>,
    pub link: Option<String>,
}
#[derive(Serialize)]
pub struct Page {
    pub posts: Vec<Post>,
    pub more: bool,
}

fn instagram_url(url: &str) -> bool {
    crate::api::secure_url(url).is_ok_and(|u| {
        matches!(u.host_str(), Some("www.instagram.com" | "instagram.com"))
            && u.port().is_none()
            && ["/p/", "/reel/", "/tv/"]
                .iter()
                .any(|prefix| u.path().starts_with(prefix))
    })
}
fn link(p: Platform, id: &str, permalink: Option<String>) -> Option<String> {
    use Platform::*;
    if !crate::api::valid_post_id(p, id) {
        return None;
    }
    match p {
        X => Some(format!("https://x.com/i/web/status/{id}")),
        Facebook => Some(match id.split_once('_') {
            Some((page, post)) => format!("https://www.facebook.com/{page}/posts/{post}"),
            None => format!("https://www.facebook.com/{id}"),
        }),
        LinkedIn => Some(format!("https://www.linkedin.com/feed/update/{id}/")),
        Instagram => permalink.filter(|v| instagram_url(v)),
    }
}
fn channels(db: &Connection, post: &str) -> Result<Vec<Channel>> {
    let mut stmt = db
        .prepare(
            "SELECT platform,account,updated,status,detail,permalink
         FROM channels WHERE post=? ORDER BY rowid",
        )
        .map_err(sql)?;
    let mut rows = stmt.query([post]).map_err(sql)?;
    let mut items = Vec::new();
    while let Some(r) = rows.next().map_err(sql)? {
        let platform = serde_json::from_value(serde_json::Value::String(r.get(0).map_err(sql)?))
            .map_err(|_| UNAVAILABLE)?;
        let profile =
            serde_json::from_str(&r.get::<_, String>(1).map_err(sql)?).map_err(|_| UNAVAILABLE)?;
        let mut state: String = r.get(3).map_err(sql)?;
        if state == "checking" {
            state = "pending".into();
        }
        let detail: Option<String> = r.get(4).map_err(sql)?;
        let link = if state == "sent" {
            link(
                platform,
                detail.as_deref().unwrap_or_default(),
                r.get(5).map_err(sql)?,
            )
        } else {
            None
        };
        items.push(Channel {
            platform,
            profile,
            updated: r.get(2).map_err(sql)?,
            state,
            detail,
            link,
        });
    }
    Ok(items)
}

pub fn list(dir: &Path, brand: &str, f: Filters) -> Result<Page> {
    const SIZE: usize = 20;
    let db = connect(dir)?;
    let mut stmt = db
        .prepare(
            "SELECT id,created,substr(body,1,180),media IS NOT NULL FROM posts
        WHERE brand=?1 AND instr(search,?2)>0
        AND (?3 IS NULL OR created>=?3) AND (?4 IS NULL OR created<?4)
        AND EXISTS(SELECT 1 FROM channels c WHERE c.post=posts.id
            AND (?5 IS NULL OR c.platform=?5) AND (?6 IS NULL OR c.status=?6))
        ORDER BY created DESC,rowid DESC LIMIT ?7 OFFSET ?8",
        )
        .map_err(sql)?;
    let mut rows = stmt
        .query(params![
            brand,
            f.query.trim().to_lowercase(),
            f.from,
            f.until,
            f.platform.map(Platform::name),
            f.status,
            SIZE as i64 + 1,
            f.offset
        ])
        .map_err(sql)?;
    let mut posts = Vec::new();
    while let Some(r) = rows.next().map_err(sql)? {
        if posts.len() == SIZE {
            return Ok(Page { posts, more: true });
        }
        let id: String = r.get(0).map_err(sql)?;
        posts.push(Post {
            channels: channels(&db, &id)?,
            id,
            created: r.get(1).map_err(sql)?,
            text: r.get(2).map_err(sql)?,
            has_image: r.get(3).map_err(sql)?,
            image: None,
            remote: None,
        });
    }
    Ok(Page { posts, more: false })
}
pub fn detail(dir: &Path, brand: &str, post: &str) -> Result<Post> {
    let db = connect(dir)?;
    let mut entry = db
        .query_row(
            "SELECT created,body,media,mime,remote FROM posts WHERE brand=? AND id=?",
            params![brand, post],
            |r| {
                let data: Option<Vec<u8>> = r.get(2)?;
                let mime: Option<String> = r.get(3)?;
                if data.is_some() && !matches!(mime.as_deref(), Some("image/jpeg" | "image/png")) {
                    return Err(rusqlite::Error::InvalidQuery);
                }
                Ok(Post {
                    id: post.into(),
                    created: r.get(0)?,
                    text: r.get(1)?,
                    has_image: data.is_some(),
                    image: data
                        .zip(mime)
                        .map(|(bytes, m)| format!("data:{m};base64,{}", STANDARD.encode(bytes))),
                    remote: r.get(4)?,
                    channels: vec![],
                })
            },
        )
        .optional()
        .map_err(sql)?
        .ok_or(MISSING)?;
    entry.channels = channels(&db, post)?;
    Ok(entry)
}
pub fn delete(dir: &Path, brand: &str, post: &str) -> Result<()> {
    let count = connect(dir)?
        .execute(
            "DELETE FROM posts WHERE brand=? AND id=?",
            params![brand, post],
        )
        .map_err(sql)?;
    if count == 0 {
        return Err(MISSING.into());
    }
    Ok(())
}
pub fn purge_brand(dir: &Path, brand: &str) -> Result<()> {
    if dir.join(FILE).exists() {
        connect(dir)?
            .execute("DELETE FROM posts WHERE brand=?", [brand])
            .map_err(sql)?;
    }
    Ok(())
}

pub fn failed_attempt(dir: &Path, brand: &str, batch: &str) -> Option<String> {
    if !dir.join(FILE).exists() {
        return None;
    }
    connect(dir)
        .ok()?
        .query_row(
            "SELECT p.id FROM posts p JOIN channels c ON p.id=c.post
         WHERE p.brand=? AND c.batch=? GROUP BY p.id
         HAVING count(*)=sum(c.status='failed')",
            params![brand, batch],
            |r| r.get(0),
        )
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{Platform::*, link};

    #[test]
    fn only_recognized_public_post_links_are_opened() {
        assert_eq!(
            link(Facebook, "12_34", None).as_deref(),
            Some("https://www.facebook.com/12/posts/34")
        );
        assert!(link(LinkedIn, "urn:li:share:123", None).is_some());
        assert!(link(X, "123?next=456", None).is_none());
        assert!(link(LinkedIn, "urn:li:share:1/other", None).is_none());
        for candidate in [
            "https://instagram.com.example.com/p/foo",
            "http://instagram.com/p/foo",
            "https://instagram.com/settings",
            "https://user@instagram.com/p/foo",
        ] {
            assert!(link(Instagram, "123", Some(candidate.into())).is_none());
        }
    }
}
