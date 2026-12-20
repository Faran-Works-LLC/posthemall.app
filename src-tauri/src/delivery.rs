//! A delivery stays here until an explicit review or acknowledgement.
//! No post text, image data, URLs or credentials are persisted.
use super::{Brand, Platform, Result, read, write};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    time::SystemTime,
};
use uuid::Uuid;

const FILES: [&str; 2] = ["pending.json", "pending.backup.json"];

const CONFIRMED_BY_USER: &str = "Confirmed by you";

pub(crate) fn valid_confirmation(platform: Platform, id: &str) -> bool {
    id == CONFIRMED_BY_USER || crate::api::valid_post_id(platform, id)
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub brand: String,
    pub platform: Platform,
    pub account: String,
    pub started: u64,
    pub post_id: Option<String>,
    #[serde(default)]
    pub batch_id: String,
    #[serde(default)]
    pub preparing: bool,
    #[serde(default)]
    attempt: String,
}
impl Record {
    pub(crate) fn account_label(profile: &super::Profile) -> String {
        format!("{} ({})", profile.name, profile.id)
    }

    fn new(brand: &Brand, platform: Platform) -> Self {
        let profile = &brand.profiles[&platform];
        let started = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Self::unconfirmed(brand.id.clone(), platform, profile, started, String::new())
    }

    pub(crate) fn unconfirmed(
        brand: String,
        platform: Platform,
        profile: &super::Profile,
        started: u64,
        batch_id: String,
    ) -> Self {
        Self {
            brand,
            platform,
            account: Self::account_label(profile),
            started,
            post_id: None,
            batch_id,
            attempt: Uuid::new_v4().to_string(),
            preparing: false,
        }
    }
}
// Removing a receipt and recording its outcome in SQLite are separate
// writes. Keep only the attempt identity and a fixed reason until SQLite
// commits. Never copy captions, credentials or provider errors here.
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub(crate) enum FailureReason {
    Interrupted,
    Missing,
    NotSent,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct PendingFailure {
    pub batch: String,
    pub platform: Platform,
    pub reason: FailureReason,
}

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
struct Snapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    failures: Vec<PendingFailure>,
    revision: u64,
    records: BTreeMap<String, Record>,
    legacy: BTreeSet<String>,
}
impl Snapshot {
    fn release(&mut self, key: &str, reason: FailureReason) {
        if let Some(record) = self.records.remove(key)
            && !record.batch_id.is_empty()
        {
            self.failures.push(PendingFailure {
                batch: record.batch_id,
                platform: record.platform,
                reason,
            });
        }
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        if let Ok(legacy) = serde_json::from_slice::<BTreeSet<String>>(bytes) {
            return Some(Self {
                legacy,
                ..Self::default()
            });
        }
        // RC-01 / NF-03. A newer but corrupt copy must never replace a
        // valid backup or be replayed as proof that a post was published.
        let snapshot: Self = serde_json::from_slice(bytes).ok()?;
        if snapshot.records.values().any(|r| {
            r.post_id
                .as_deref()
                .is_some_and(|id| r.preparing || !valid_confirmation(r.platform, id))
        }) {
            return None;
        }
        Some(snapshot)
    }
}
#[derive(Clone)]
pub struct Journal {
    dir: PathBuf,
    data: Snapshot,
    unmirrored: bool,
    blocked: bool,
    warning: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct Status {
    pub records: BTreeMap<String, Record>,
    pub blocked: bool,
    pub warning: Option<String>,
}
impl Journal {
    pub fn load(dir: &Path, established: bool, imported: BTreeSet<String>) -> Result<Self> {
        Self::load_inner(dir, established, imported, false)
    }

    fn load_inner(
        dir: &Path,
        established: bool,
        imported: BTreeSet<String>,
        require_sync: bool,
    ) -> Result<Self> {
        let files = FILES.map(|name| dir.join(name));
        let mut copies = Vec::new();
        let mut damaged = false;
        for path in &files {
            match read(path) {
                Ok(None) => (),
                Ok(Some(buf)) => match Snapshot::decode(&buf) {
                    Some(value) => copies.push(value),
                    None => damaged = true,
                },
                Err(_) => damaged = true,
            }
        }
        copies.sort_by_key(|v| v.revision);
        let mismatch = copies.len() == 2 && copies[0] != copies[1];
        let blocked = (copies.is_empty() && (established || damaged))
            || (mismatch && copies[0].revision == copies[1].revision);
        let repair = copies.len() < 2 || mismatch || !imported.is_empty();
        let recovered =
            copies.len() == 1 && (!files[0].is_file() || damaged || copies[0].revision > 0);
        let mut data = copies.pop().unwrap_or_default();
        data.legacy.extend(imported);
        let mut book = Self {
            dir: dir.into(),
            data,
            unmirrored: false,
            blocked,
            warning: None,
        };
        if blocked {
            return Ok(book);
        }
        // RC-01 / RC-03. SQLite may have been the only successful write
        // after dispatch. Repair receipts before exposing any review action.
        let restored = crate::posts::restore_confirmations(dir, book.data.records.values_mut());
        let interrupted: Vec<_> = book
            .data
            .records
            .iter()
            .filter(|(_, record)| record.preparing)
            .map(|(key, _)| key.clone())
            .collect();
        if repair || !interrupted.is_empty() || matches!(restored, Ok(true)) {
            for key in interrupted {
                book.data.release(&key, FailureReason::Interrupted);
            }
            let count = book.persist();
            if count == 0 {
                return Err("Could not initialize delivery history.".into());
            }
            if count == 2 && (recovered || mismatch) {
                book.warning = Some(
                    "Recovered delivery history from a saved copy. Review outstanding deliveries before posting.".into()
                );
            }
        }
        if let Err(reason) = book.sync_history(true).and(restored) {
            // A normal startup can show the warning and allow repairs. An
            // explicit resume must keep the pause until recovery succeeds.
            if require_sync {
                return Err(reason);
            }
            book.warning = Some(reason);
        }
        Ok(book)
    }

    // Only run between operations. A crash after the SQL commit can replay
    // these entries safely because updates are scoped to unresolved attempts.
    fn sync_history(&mut self, startup: bool) -> Result<()> {
        let rebuilt = crate::posts::recover(
            &self.dir,
            self.data.records.values(),
            &self.data.failures,
            startup,
        )?;
        self.data.failures.clear();
        // NF-03 / RC-03. Preserve a preexisting receipt and its review
        // ticket. Rebuild only missing fingerprints, never dismissed posts.
        if !rebuilt.is_empty() {
            for (key, record) in rebuilt {
                self.data.legacy.remove(&key);
                self.data.records.entry(key).or_insert(record);
            }
            if !self.blocked && self.persist() == 0 {
                return Err(
                    "Recovered deliveries are available in memory only. Check local storage before quitting.".into(),
                );
            }
        }
        Ok(())
    }

    pub fn prepare_archive(&mut self) -> Result<()> {
        if !self.data.failures.is_empty() {
            self.sync_history(false)?;
        } else if self.data.records.values().any(|r| !r.batch_id.is_empty()) {
            // An unrelated publish must not create a blank replacement while
            // a pending receipt might have its only confirmation in SQLite.
            crate::posts::require_existing_archive(&self.dir)?;
        }
        Ok(())
    }

    pub fn failure_saved(&mut self, batch: &str, platform: Platform) {
        self.data
            .failures
            .retain(|f| f.batch != batch || f.platform != platform);
    }

    pub fn status(&self) -> Status {
        Status {
            records: self
                .data
                .records
                .iter()
                .map(|(k, v)| (self.ticket(k), v.clone()))
                .collect(),
            blocked: self.blocked,
            warning: self.warning.clone(),
        }
    }
    pub fn ensure_available(&self) -> Result<()> {
        if self.blocked {
            Err("Publishing is paused. Review your delivery history first.".into())
        } else {
            Ok(())
        }
    }

    // Both copies must contain the reservation before any provider write.
    // After dispatch retain the provider's answer even if local storage fails.
    fn persist(&mut self) -> usize {
        self.data.revision += 1;
        let copies = FILES
            .iter()
            .filter(|name| write(&self.dir.join(name), &self.data).is_ok())
            .count();
        self.unmirrored = copies != 2;
        self.warning = match copies {
            2 => None,
            1 => Some("Only one copy of delivery history was saved. Check local storage and keep your post IDs."),
            _ => Some("Delivery history could not be saved. Keep your post IDs and check local storage before quitting."),
        }.map(str::to_owned);
        copies
    }
    fn commit(&mut self, next: Snapshot) -> Result<()> {
        let mut prior = std::mem::replace(&mut self.data, next);
        self.data.revision = prior.revision;
        if self.persist() != 2 {
            // A rollback must outrank either partially written mirror.
            prior.revision = self.data.revision;
            self.data = prior;
            self.persist();
            return Err("Both copies of delivery history must be writable. Check local storage and try again.".into());
        }
        Ok(())
    }

    pub fn restore_after_review(&mut self) -> Result<()> {
        if !self.blocked {
            return Err("Delivery history is already available.".into());
        }
        // Prefer a restored file if the user supplied one while the app was open.
        let mut restored = Self::load_inner(&self.dir, true, BTreeSet::new(), true)?;
        if !restored.blocked {
            *self = restored;
            return Ok(());
        }
        for name in FILES {
            let path = self.dir.join(name);
            if path.exists() {
                std::fs::copy(
                    &path,
                    self.dir
                        .join(format!("damaged-history-{}.json", Uuid::new_v4())),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        // Never publish an empty replacement journal before SQLite recovery.
        // On error the old files and the pause remain available for retry.
        restored.data = Snapshot {
            revision: restored.data.revision,
            legacy: self.data.legacy.clone(),
            ..Snapshot::default()
        };
        restored.sync_history(true)?;
        if restored.persist() != 2 {
            return Err(
                "Could not save both recovered delivery files. Check storage and retry.".into(),
            );
        }
        restored.blocked = false;
        *self = restored;
        Ok(())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.data.legacy.contains(key) || self.data.records.contains_key(key)
    }
    pub fn record(&self, key: &str) -> Option<&Record> {
        self.data.records.get(key)
    }

    pub fn identify_deliveries(
        &mut self,
        brand: &Brand,
        keys: &BTreeMap<Platform, String>,
        brands: &[Brand],
    ) -> Result<()> {
        let mut next = self.data.clone();
        for (&p, key) in keys {
            // Fingerprints include the platform, account ID and content.
            // Keep duplicate protection if that exact account is reconnected
            // after its previous owner was deleted.
            if let Some(record) = next.records.get_mut(key)
                && record.platform == p
                && !brands.iter().any(|b| b.id == record.brand)
            {
                record.brand = brand.id.clone();
                record.attempt = Uuid::new_v4().to_string();
            }
            if next.legacy.remove(key) {
                let mut record = Record::new(brand, p);
                record.started = 0;
                next.records.insert(key.clone(), record);
            }
        }
        if self.data != next {
            self.commit(next)?;
        }
        Ok(())
    }
    pub fn ticket(&self, key: &str) -> String {
        self.record(key)
            .filter(|r| !r.attempt.is_empty())
            .map_or_else(|| key.to_owned(), |r| format!("{key}:{}", r.attempt))
    }
    fn resolve(&self, ticket: &str) -> Result<String> {
        let key = ticket.split(':').next().unwrap_or_default();
        if self.ticket(key) != ticket {
            return Err("This delivery has changed. Reopen history.".into());
        }
        Ok(key.to_owned())
    }
    pub fn dispatch(&mut self, key: &str) -> Result<()> {
        let mut next = self.data.clone();
        next.records
            .get_mut(key)
            .filter(|r| r.preparing)
            .ok_or("Missing preparation record.")?
            .preparing = false;
        self.commit(next)
    }
    pub fn reserve(
        &mut self,
        brand: &Brand,
        keys: &BTreeMap<Platform, String>,
        batch: &str,
    ) -> Result<()> {
        self.ensure_available()?;
        let mut next = self.data.clone();
        for (&p, key) in keys {
            if self.contains(key) {
                return Err("Delivery already tracked.".into());
            }
            next.records.insert(
                key.clone(),
                Record {
                    preparing: true,
                    batch_id: batch.into(),
                    ..Record::new(brand, p)
                },
            );
        }
        self.commit(next)
    }
    pub fn complete(&mut self, key: &str, post_id: Option<String>) {
        // A dispatched outcome cannot be rolled back. Keep it in memory
        // even when writing both mirrors fails (RC-01).
        if let Some(id) = post_id {
            if let Some(record) = self.data.records.get_mut(key) {
                record.post_id = Some(id);
            }
        } else {
            self.data.release(key, FailureReason::NotSent);
        }
        self.persist();
    }
    pub fn review(&mut self, brand: &str, key: &str, found: bool) -> Result<()> {
        self.ensure_available()?;
        let mut next = self.data.clone();
        let fingerprint = self.resolve(key)?;
        let key = &fingerprint;
        let record = next
            .records
            .get_mut(key)
            .filter(|r| r.brand == brand && r.post_id.is_none())
            .ok_or(
                "This delivery is confirmed, belongs to another brand or was already reviewed.",
            )?;
        // A database unavailable at startup may have returned. Never
        // release this fingerprint if we cannot rule out an existing ID.
        if crate::posts::restore_confirmations(&self.dir, std::iter::once(&mut *record))? {
            self.complete(key, record.post_id.take());
            return Err(
                "Post history confirms this delivery. The saved post ID has been restored.".into(),
            );
        }
        if found {
            record.post_id = Some(CONFIRMED_BY_USER.into());
        } else {
            next.release(key, FailureReason::Missing);
        }
        self.commit(next)?;
        if self.sync_history(false).is_err() {
            self.warning = Some(
                "Delivery reviewed, but post history could not be updated. Check local storage."
                    .into(),
            );
        }
        Ok(())
    }
    // HI-05 / BR-06. Do not delete the only durable confirmation if
    // journal writes failed or history was offline when the app reopened.
    pub fn preserve_confirmations(&mut self, brand: &str) -> Result<()> {
        self.ensure_available()?;
        let mut next = self.data.clone();
        let restored = crate::posts::restore_confirmations(
            &self.dir,
            next.records.values_mut().filter(|r| r.brand == brand),
        )?;
        if restored
            || (self.unmirrored
                && next
                    .records
                    .values()
                    .any(|r| r.brand == brand && r.post_id.is_some()))
        {
            self.commit(next)?;
        }
        Ok(())
    }

    pub fn acknowledge(&mut self, brand: &str, keys: &[String]) -> Result<()> {
        self.ensure_available()?;
        let mut next = self.data.clone();
        for ticket in keys {
            let fingerprint = self.resolve(ticket)?;
            let key = &fingerprint;
            let record = next
                .records
                .get(key)
                .ok_or("This receipt is no longer available.")?;
            if record.brand != brand || record.post_id.is_none() {
                return Err("Only confirmed posts for the selected brand can be dismissed.".into());
            }
            next.records.remove(key);
        }
        // RC-01. Validate all tickets before touching history. If the write
        // fails, leave every confirmation in the original journal.
        self.sync_history(false)?;
        next.failures.clear();
        self.commit(next)
    }
}
