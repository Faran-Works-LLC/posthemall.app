//! Local post content is independent of the small delivery-safety journal.
//! SQLite operations run on blocking workers. The desktop service serializes writes.
use crate::{
    publish::{Draft, Outcome, Photo},
    store::{
        Brand, Platform, Profile, Result,
        delivery::{FailureReason, PendingFailure, Record, valid_confirmation},
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags, OptionalExtension, Row, params};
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

// Only a new publish may initialize the archive. A read, retry or recovery
// must never turn an offline archive into an apparently healthy empty one.
fn read_only(dir: &Path) -> Result<Connection> {
    Connection::open_with_flags(dir.join(FILE), OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(sql)
}

pub(crate) fn require_existing_archive(dir: &Path) -> Result<()> {
    if dir.join(FILE).try_exists().map_err(|_| UNAVAILABLE)? {
        Ok(())
    } else {
        Err(UNAVAILABLE.into())
    }
}

fn writer(dir: &Path, create: bool) -> Result<Connection> {
    let path = dir.join(FILE);
    #[cfg(unix)]
    if create {
        use std::os::unix::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(&path)
            .map_err(|_| UNAVAILABLE)?;
    }
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let db = Connection::open_with_flags(path, flags).map_err(sql)?;
    db.execute_batch("PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")
        .map_err(sql)?;
    if !create {
        return Ok(db);
    }
    db.execute_batch(
        "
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
        let mut db = writer(dir, attempt.retry.is_none())?;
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

// RC-01 / RC-03. Only restore an existing receipt for this exact attempt.
// Acknowledged receipts stay dismissed, even if the post remains in history.
// Opening read-only avoids silently replacing a missing database with an empty one.
pub(crate) fn restore_confirmations<'a>(
    dir: &Path,
    records: impl Iterator<Item = &'a mut Record>,
) -> Result<bool> {
    let mut pending = records
        .filter(|r| !r.batch_id.is_empty() && r.post_id.is_none())
        .peekable();
    if pending.peek().is_none() {
        return Ok(false);
    }
    let db = read_only(dir)?;
    let mut statement = db
        .prepare(
            "SELECT c.account,c.identity,coalesce(c.detail,'') FROM channels c JOIN posts p ON p.id=c.post
         WHERE c.batch=? AND c.platform=? AND p.brand=? AND c.status='sent'",
        )
        .map_err(sql)?;
    let mut restored = false;
    for record in pending {
        let row = statement
            .query_row(
                params![record.batch_id, record.platform.name(), record.brand],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(sql)?;
        if let Some((account, identity, id)) = row {
            let profile: Profile = serde_json::from_str(&account).map_err(|_| UNAVAILABLE)?;
            if profile.identity() != identity || Record::account_label(&profile) != record.account {
                return Err("Post history and Deliveries disagree about this account. Check your saved data before retrying.".into());
            }
            if valid_confirmation(record.platform, &id) {
                record.post_id = Some(id);
                record.preparing = false;
                restored = true;
            }
        }
    }
    Ok(restored)
}

// A missing receipt alone never makes an interrupted request retryable.
// Match the attempt, not just the history entry, so replay cannot change a
// later retry, revive deleted history or overwrite an already saved result.
pub(crate) fn recover<'a>(
    dir: &Path,
    records: impl Iterator<Item = &'a Record>,
    failures: &[PendingFailure],
    startup: bool,
) -> Result<Vec<(String, Record)>> {
    let mut records = records.filter(|r| !r.batch_id.is_empty()).peekable();
    if !dir.join(FILE).try_exists().map_err(|_| UNAVAILABLE)? {
        // Fresh installs and legacy receipts have no associated history.
        // If the whole database disappeared, keep evidence for its return.
        if records.peek().is_some() || !failures.is_empty() {
            return Err(UNAVAILABLE.into());
        }
        return Ok(Vec::new());
    }
    let mut db = writer(dir, false)?;
    let tx = db.transaction().map_err(sql)?;
    let now = timestamp();
    let mut tracked = BTreeSet::new();
    for record in records {
        // An older build may already have replayed a malformed ID. Reset
        // only that exact attempt so filters and later reviews agree with
        // the receipt. A valid backup can then restore the real ID below.
        if startup {
            tracked.insert((record.batch_id.as_str(), record.platform));
            let saved: Option<String> = tx
                .prepare_cached(
                    "SELECT coalesce(c.detail,'') FROM channels c JOIN posts p ON p.id=c.post
                 WHERE c.batch=? AND c.platform=? AND p.brand=? AND c.status='sent'",
                )
                .map_err(sql)?
                .query_row(
                    params![record.batch_id, record.platform.name(), record.brand],
                    |r| r.get(0),
                )
                .optional()
                .map_err(sql)?;
            if saved.is_some_and(|id| !valid_confirmation(record.platform, &id)) {
                tx.execute(
                    "UPDATE channels SET status='unknown',detail=NULL,permalink=NULL
                     WHERE batch=? AND platform=?",
                    params![record.batch_id, record.platform.name()],
                )
                .map_err(sql)?;
            }
        }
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
    let mut rebuilt = Vec::new();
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
        // NF-03 / RC-03 / HI-01. Reuse the exact account and content from
        // the attempt, never the brand's current connection. Hash one photo
        // at a time. Captions, images and URLs stay out of the journal.
        // Sort only channel metadata. Fetch the (potentially multi-MB)
        // image only for a missing receipt, never for tracked deliveries.
        let mut stmt = tx
            .prepare(
                "SELECT batch,platform,account,identity,updated,post
             FROM channels WHERE status='unknown' ORDER BY updated DESC",
            )
            .map_err(sql)?;
        let mut content = tx
            .prepare("SELECT brand,body,media,remote FROM posts WHERE id=?")
            .map_err(sql)?;
        let mut rows = stmt.query([]).map_err(sql)?;
        while let Some(row) = rows.next().map_err(sql)? {
            let batch: String = row.get(0).map_err(sql)?;
            let platform: Platform =
                serde_json::from_value(serde_json::Value::String(row.get(1).map_err(sql)?))
                    .map_err(|_| UNAVAILABLE)?;
            if tracked.contains(&(batch.as_str(), platform)) {
                continue;
            }
            let profile: Profile = serde_json::from_str(&row.get::<_, String>(2).map_err(sql)?)
                .map_err(|_| UNAVAILABLE)?;
            if batch.is_empty() || profile.identity() != row.get::<_, String>(3).map_err(sql)? {
                return Err("Cannot verify the account for a lost delivery. Restore a trusted history backup.".into());
            }
            let updated =
                u64::try_from(row.get::<_, i64>(4).map_err(sql)?).map_err(|_| UNAVAILABLE)?;
            let post: String = row.get(5).map_err(sql)?;
            let mut content_rows = content.query([post]).map_err(sql)?;
            let saved = content_rows.next().map_err(sql)?.ok_or(UNAVAILABLE)?;
            let brand: String = saved.get(0).map_err(sql)?;
            let text: String = saved.get(1).map_err(sql)?;
            let photo: Option<Vec<u8>> = saved.get(2).map_err(sql)?;
            let remote: Option<String> = saved.get(3).map_err(sql)?;
            let key = crate::store::fingerprint(
                platform,
                &profile,
                &text,
                photo.as_deref().unwrap_or_default(),
                remote.as_deref().unwrap_or_default(),
            );
            rebuilt.push((
                key,
                Record::unconfirmed(brand, platform, &profile, updated / 1000, batch),
            ));
        }
    }
    tx.commit().map_err(sql)?;
    Ok(rebuilt)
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
fn read_channel(r: &Row<'_>) -> Result<Channel> {
    let platform = serde_json::from_value(serde_json::Value::String(r.get(0).map_err(sql)?))
        .map_err(|_| UNAVAILABLE)?;
    let profile =
        serde_json::from_str(&r.get::<_, String>(1).map_err(sql)?).map_err(|_| UNAVAILABLE)?;
    let mut state: String = r.get(3).map_err(sql)?;
    if state == "checking" {
        state = "pending".into();
    }
    let mut detail: Option<String> = r.get(4).map_err(sql)?;
    // RC-03. Old versions could have copied a corrupt receipt into
    // history. Never display it as proof, even while recovery is paused.
    if state == "sent"
        && !detail
            .as_deref()
            .is_some_and(|id| valid_confirmation(platform, id))
    {
        state = "unknown".into();
        detail = None;
    }
    let link = if state == "sent" {
        link(
            platform,
            detail.as_deref().unwrap_or_default(),
            r.get(5).map_err(sql)?,
        )
    } else {
        None
    };
    Ok(Channel {
        platform,
        profile,
        updated: r.get(2).map_err(sql)?,
        state,
        detail,
        link,
    })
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
        items.push(read_channel(r)?);
    }
    Ok(items)
}

pub fn list(dir: &Path, brand: &str, f: Filters) -> Result<Page> {
    const SIZE: usize = 20;
    if !dir.join(FILE).try_exists().map_err(|_| UNAVAILABLE)? {
        return Ok(Page {
            posts: Vec::new(),
            more: false,
        });
    }
    let db = read_only(dir)?;
    // HI-01 / HI-02. Page posts first, then return every channel on those
    // posts in one consistent read, including channels outside the filter.
    let mut stmt = db
        .prepare(
            "WITH page AS (
                SELECT id,created,rowid AS position,substr(body,1,180) AS excerpt,
                       media IS NOT NULL AS has_image
                FROM posts
                WHERE brand=?1 AND (?2='' OR instr(search,?2)>0)
                  AND (?3 IS NULL OR created>=?3) AND (?4 IS NULL OR created<?4)
                  AND EXISTS(SELECT 1 FROM channels c WHERE c.post=posts.id
                      AND (?5 IS NULL OR c.platform=?5)
                      AND (?6 IS NULL OR c.status=?6 OR (?6='pending' AND c.status='checking')))
                ORDER BY created DESC,rowid DESC LIMIT ?7 OFFSET ?8
             )
             SELECT c.platform,c.account,c.updated,c.status,c.detail,c.permalink,
                    p.id,p.created,p.excerpt,p.has_image
             FROM page p JOIN channels c ON c.post=p.id
             ORDER BY p.created DESC,p.position DESC,c.rowid",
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
    let mut posts: Vec<Post> = Vec::new();
    while let Some(r) = rows.next().map_err(sql)? {
        let id: String = r.get(6).map_err(sql)?;
        if let Some(post) = posts.last_mut().filter(|post| post.id == id) {
            post.channels.push(read_channel(r)?);
            continue;
        }
        if posts.len() == SIZE {
            return Ok(Page { posts, more: true });
        }
        posts.push(Post {
            channels: vec![read_channel(r)?],
            id,
            created: r.get(7).map_err(sql)?,
            text: r.get(8).map_err(sql)?,
            has_image: r.get(9).map_err(sql)?,
            image: None,
            remote: None,
        });
    }
    Ok(Page { posts, more: false })
}
pub fn detail(dir: &Path, brand: &str, post: &str) -> Result<Post> {
    let mut db = read_only(dir)?;
    let tx = db.transaction().map_err(sql)?;
    let mut entry = tx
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
    entry.channels = channels(&tx, post)?;
    tx.commit().map_err(sql)?;
    Ok(entry)
}

pub fn post_link(dir: &Path, brand: &str, post: &str, platform: Platform) -> Result<String> {
    let db = read_only(dir)?;
    let saved: Option<(String, Option<String>)> = db
        .query_row(
            "SELECT c.detail,c.permalink FROM channels c JOIN posts p ON p.id=c.post
         WHERE p.brand=? AND p.id=? AND c.platform=? AND c.status='sent' AND c.detail IS NOT NULL",
            params![brand, post, platform.name()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(sql)?;
    saved
        .and_then(|(id, permalink)| link(platform, &id, permalink))
        .ok_or_else(|| "This post has no available link.".into())
}

pub fn delete(dir: &Path, brand: &str, post: &str) -> Result<()> {
    let count = writer(dir, false)?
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
    if dir.join(FILE).try_exists().map_err(|_| UNAVAILABLE)? {
        writer(dir, false)?
            .execute("DELETE FROM posts WHERE brand=?", [brand])
            .map_err(sql)?;
    }
    Ok(())
}

pub fn failed_attempt(dir: &Path, brand: &str, batch: &str) -> Option<String> {
    read_only(dir)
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
