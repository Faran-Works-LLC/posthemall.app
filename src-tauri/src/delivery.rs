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
    fn new(brand: &Brand, platform: Platform) -> Self {
        let profile = &brand.profiles[&platform];
        Self {
            brand: brand.id.clone(),
            platform,
            account: format!("{} ({})", profile.name, profile.id),
            started: SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
            post_id: None,
            batch_id: String::new(),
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
        serde_json::from_slice(bytes).ok()
    }
}
#[derive(Clone)]
pub struct Journal {
    dir: PathBuf,
    data: Snapshot,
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
            blocked,
            warning: None,
        };
        let interrupted = book.data.records.values().any(|r| r.preparing);
        if !blocked && (repair || interrupted) {
            let mut next = book.data.clone();
            for (key, record) in &book.data.records {
                if record.preparing {
                    next.release(key, FailureReason::Interrupted);
                }
            }
            next.revision += 1;
            let count = book.persist(&next);
            if count == 0 {
                return Err("Could not initialize delivery history.".into());
            }
            book.data = next;
            if count == 2 && (recovered || mismatch) {
                book.warning = Some(
                    "Recovered delivery history from a saved copy. Review outstanding deliveries before posting.".into()
                );
            }
        }
        if !blocked && let Err(reason) = book.sync_history(true) {
            book.warning = Some(reason);
        }
        Ok(book)
    }

    // Only run between operations. A crash after the SQL commit can replay
    // these entries safely because updates are scoped to unresolved attempts.
    fn sync_history(&mut self, startup: bool) -> Result<()> {
        crate::posts::recover(
            &self.dir,
            self.data.records.values(),
            &self.data.failures,
            startup,
        )?;
        self.data.failures.clear();
        Ok(())
    }

    pub fn flush_failures(&mut self) -> Result<()> {
        if !self.data.failures.is_empty() {
            self.sync_history(false)?;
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
    fn persist(&mut self, data: &Snapshot) -> usize {
        let copies = FILES
            .iter()
            .filter(|name| write(&self.dir.join(name), data).is_ok())
            .count();
        self.warning = match copies {
            2 => None,
            1 => Some("Only one copy of delivery history was saved. Check local storage and keep your post IDs."),
            _ => Some("Delivery history could not be saved. Keep your post IDs and check local storage before quitting."),
        }.map(str::to_owned);
        copies
    }
    fn commit(&mut self, mut next: Snapshot) -> Result<()> {
        next.revision = self.data.revision + 1;
        if self.persist(&next) != 2 {
            // Roll back a partially written reservation or acknowledgement.
            let mut prior = self.data.clone();
            prior.revision = next.revision + 1;
            self.persist(&prior);
            self.data = prior;
            return Err("Both copies of delivery history must be writable. Check local storage and try again.".into());
        }
        self.data = next;
        Ok(())
    }

    pub fn restore_after_review(&mut self) -> Result<()> {
        if !self.blocked {
            return Err("Delivery history is already available.".into());
        }
        // Prefer a restored file if the user supplied one while the app was open.
        let restored = Self::load(&self.dir, true, BTreeSet::new())?;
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
        self.commit(self.data.clone())?;
        self.blocked = false;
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
        let mut next = self.data.clone();
        if let Some(id) = post_id {
            if let Some(record) = next.records.get_mut(key) {
                record.post_id = Some(id);
            }
        } else {
            next.release(key, FailureReason::NotSent);
        }
        next.revision += 1;
        self.persist(&next);
        self.data = next;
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
        if found {
            record.post_id = Some("Confirmed by you".into());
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
