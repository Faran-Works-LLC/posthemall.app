use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[cfg(any(target_os = "macos", test))]
use serde_json::json;
#[path = "delivery.rs"]
pub mod delivery;
use delivery::Journal;
#[path = "catalog.rs"]
pub mod catalog;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

// Only the historical Swift and per-slot import formats used fixed slots.
const LEGACY_SLOTS: usize = 4;
pub const SERVICE: &str = "app.socialpost.desktop";
const ORIGINAL: &str = "9D3499C1-83AB-48F8-8652-CDBA303F33F1";
pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Platform {
    X,
    Facebook,
    Instagram,
    #[serde(rename = "LinkedIn")]
    LinkedIn,
}
use Platform::*;

impl Platform {
    pub fn name(self) -> &'static str {
        match self {
            X => "X",
            Facebook => "Facebook",
            Instagram => "Instagram",
            LinkedIn => "LinkedIn",
        }
    }
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub handle: Option<String>,
    #[serde(default)]
    pub organization: bool,
}
impl Profile {
    pub fn identity(&self) -> String {
        format!(
            "{}:{}",
            if self.organization {
                "organization"
            } else {
                "account"
            },
            self.id
        )
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Credential {
    pub token: String,
    #[serde(rename = "clientID")]
    pub client_id: Option<String>,
    pub refresh: Option<String>,
    // Keep the Swift Date epoch in Keychain for compatibility.
    pub expires: Option<f64>,
    pub identity: Option<String>,
}
pub fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        - 978307200.0
}

pub trait Vault: Send + Sync {
    fn read(&self, key: &str) -> Result<Credential>;
    fn optional(&self, key: &str) -> Result<Option<Credential>>;
    fn save(&self, key: &str, value: &Credential) -> Result<()>;
    fn remove(&self, key: &str) -> Result<()>;
}
pub struct NativeVault;
fn entry(key: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, key)
        .map_err(|_| "The system credential store is unavailable.".into())
}
impl Vault for NativeVault {
    fn read(&self, key: &str) -> Result<Credential> {
        self.optional(key)?
            .ok_or_else(|| "Reconnect this channel.".into())
    }
    fn optional(&self, key: &str) -> Result<Option<Credential>> {
        let bytes = match entry(key)?.get_secret() {
            Ok(bytes) => bytes,
            Err(keyring::Error::NoEntry) => return Ok(None),
            Err(_) => return Err("Unlock your system credential store and try again.".into()),
        };
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|_| "Unable to read the credential. Reconnect this channel.".into())
    }
    fn save(&self, key: &str, value: &Credential) -> Result<()> {
        let bytes = serde_json::to_vec(value).map_err(|_| "Invalid credential.")?;
        entry(key)?.set_secret(&bytes).map_err(|_| {
            "Cannot save the token. Unlock your system credential store and retry.".into()
        })
    }
    fn remove(&self, key: &str) -> Result<()> {
        match entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Could not remove the stored token.".into()),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Brand {
    pub id: String,
    pub name: String,
    pub profiles: BTreeMap<Platform, Profile>,
    // Unversioned entries belong to Swift or Tauri 0.5.0.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub generations: BTreeMap<Platform, String>,
}
impl Brand {
    fn new(name: String) -> Self {
        Self {
            id: Uuid::new_v4().to_string().to_uppercase(),
            name,
            profiles: BTreeMap::new(),
            generations: BTreeMap::new(),
        }
    }
    fn empty(index: usize) -> Self {
        let mut brand = Self::new(format!("Brand {}", index + 1));
        if index == 0 {
            brand.id = ORIGINAL.into();
        }
        brand
    }
    pub fn key(&self, p: Platform) -> String {
        if let Some(generation) = self.generations.get(&p) {
            return format!("{}/{}/{}", self.id, p.name(), generation);
        }
        self.unversioned_key(p)
    }
    fn unversioned_key(&self, p: Platform) -> String {
        if self.id == ORIGINAL {
            p.name().into()
        } else {
            format!("{}/{}", self.id, p.name())
        }
    }
    // BR-06 / AC-06. Older builds could drop the change journal before
    // removing the setup token staged before the first generation existed.
    fn staged_x_keys(&self) -> impl Iterator<Item = String> {
        let key = self.key(X);
        let original_setup = self
            .generations
            .contains_key(&X)
            .then(|| format!("{}/setup", self.unversioned_key(X)));
        [format!("{key}/setup"), format!("{key}/rotation")]
            .into_iter()
            .chain(original_setup)
    }
    pub fn shared(&self, p: Platform) -> bool {
        cfg!(target_os = "macos")
            && self.profiles.contains_key(&p)
            && !self.generations.contains_key(&p)
    }
    pub fn legacy(&self) -> bool {
        self.id == ORIGINAL
    }
    fn parse(mut value: Value, index: usize, existing: &[Brand]) -> Option<Self> {
        // Swift JSONEncoder writes enum-keyed dictionaries as alternating key/value arrays.
        if let Some(flat) = value["profiles"].as_array() {
            if flat.len() % 2 != 0 {
                return None;
            }
            let mut map = serde_json::Map::new();
            for pair in flat.as_chunks::<2>().0 {
                map.insert(pair[0].as_str()?.into(), pair[1].clone());
            }
            value["profiles"] = Value::Object(map)
        }
        let b: Brand = serde_json::from_value(value).ok()?;
        if (index == 0) != b.legacy() {
            return None;
        }
        b.validate(existing)?;
        Some(b)
    }
    fn validate(&self, existing: &[Brand]) -> Option<()> {
        let b = self;
        let canonical = Uuid::parse_str(&b.id).ok()?.to_string().to_uppercase();
        if b.id != canonical
            || b.generations
                .iter()
                .any(|(p, g)| !b.profiles.contains_key(p) || Uuid::parse_str(g).is_err())
        {
            return None;
        }
        if existing.iter().any(|x| x.id == b.id)
            || b.name.trim().is_empty()
            || b.profiles
                .values()
                .any(|p| p.id.is_empty() || p.name.is_empty())
        {
            return None;
        }
        Some(())
    }
}

#[derive(Serialize, Clone)]
pub struct Library {
    pub brands: Vec<Brand>,
    pub active: String,
    pub notice: Option<String>,
    pub conflicts: BTreeMap<String, BTreeSet<Platform>>,
    pub cleanup: Option<String>,
    pub repair: BTreeSet<usize>,
    pub shared: BTreeMap<String, BTreeSet<Platform>>,
    pub revision: u64,
}
impl Library {
    // Keep every mapping visible so the owner can choose which to disconnect.
    fn check_owners(&mut self) {
        self.conflicts.clear();
        self.shared.clear();
        let mut owners = BTreeMap::new();
        for brand in &self.brands {
            for (&p, profile) in &brand.profiles {
                if brand.shared(p) {
                    self.shared.entry(brand.id.clone()).or_default().insert(p);
                }
                if let Some(first) = owners.insert((p, profile.identity()), brand.id.clone()) {
                    for id in [first, brand.id.clone()] {
                        self.conflicts.entry(id).or_default().insert(p);
                    }
                }
            }
        }
    }
    pub fn conflicted(&self, id: &str, p: Platform) -> bool {
        self.conflicts.get(id).is_some_and(|set| set.contains(&p))
    }
}

// Only references are journaled. The atomic brands.json replacement determines
// which credential is live, even if the process stops between the two stores.
#[derive(Serialize, Deserialize)]
struct Change {
    before: Brand,
    after: Brand,
    platform: Platform,
}
#[derive(Clone)]
pub struct Repository {
    pub library: Library,
    pub(crate) dir: PathBuf,
    pub journal: Journal,
    retiring: Vec<Brand>,
}

fn write(path: &Path, data: &impl Serialize) -> Result<()> {
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let bytes = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
    file.write_all(&bytes)
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path).map_err(|e| e.to_string())?;
    Ok(())
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[derive(Default)]
struct Legacy {
    main: Option<Vec<u8>>,
    backups: Vec<Option<Vec<u8>>>,
    active: Option<String>,
    pending: BTreeSet<String>,
}
#[cfg(any(target_os = "macos", test))]
fn decode_legacy(bytes: &[u8]) -> Result<Legacy> {
    let prefs = plist::Value::from_reader(std::io::Cursor::new(bytes))
        .map_err(|_| "Cannot read existing Post Them all preferences.")?;
    let map = prefs.as_dictionary().ok_or("Invalid Mac preferences.")?;
    let data = |key: &str| map.get(key).and_then(|v| v.as_data()).map(Vec::from);
    let mut main = data("brands.v1");
    let backups: Vec<_> = (0..LEGACY_SLOTS)
        .map(|i| data(&format!("brands.backup.v1.{i}")))
        .collect();
    if main.is_none()
        && backups.iter().all(Option::is_none)
        && let Some(old) = data("profiles")
    {
        let mut slots: Vec<Value> = (0..LEGACY_SLOTS).map(|i| json!(Brand::empty(i))).collect();
        slots[0]["profiles"] =
            serde_json::from_slice(&old).map_err(|_| "Invalid original profiles.")?;
        main = Some(json!(slots).to_string().into_bytes());
    }
    Ok(Legacy {
        main,
        backups,
        active: map
            .get("activeBrand")
            .and_then(|v| v.as_string())
            .map(str::to_owned),
        pending: map
            .iter()
            .filter(|(k, v)| k.starts_with("pending.v1.") && v.as_boolean() == Some(true))
            .map(|(k, _)| k.clone())
            .collect(),
    })
}
fn system_legacy() -> Result<Legacy> {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("/usr/bin/defaults")
            .args(["export", SERVICE, "-"])
            .output()
            .map_err(|e| e.to_string())?;
        if output.status.success() {
            return decode_legacy(&output.stdout);
        }
        if let Some(home) = std::env::var_os("HOME")
            && PathBuf::from(home)
                .join("Library/Preferences")
                .join(format!("{SERVICE}.plist"))
                .exists()
        {
            return Err(
                "Could not import Post Them all settings. Quit the Swift app and reopen Post Them all."
                    .into(),
            );
        }
    }
    Ok(Legacy::default())
}

impl Repository {
    pub fn isolated(dir: PathBuf) -> Result<Self> {
        Self::load(dir, || Ok(Legacy::default()))
    }
    pub fn open(dir: PathBuf) -> Result<Self> {
        let mut repo = Self::load(dir, system_legacy)?;
        if let Err(error) = repo
            .finish_change(&NativeVault)
            .and_then(|_| repo.finish_deletion(&NativeVault))
        {
            repo.library.cleanup = Some(error);
        }
        Ok(repo)
    }

    fn load(dir: PathBuf, legacy: impl FnOnce() -> Result<Legacy>) -> Result<Self> {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let primary = dir.join("brands.json");
        let marker = dir.join("initialized.json");
        let raw = read(&primary)?;
        let mut notes = vec![];
        let mut imported = Legacy::default();
        let mut initial = false;
        let mut needs_save = false;
        let snapshot = match catalog::load(&dir, &mut notes)? {
            Some(v) => v,
            None => {
                if read(&marker)?.as_deref() == Some(b"2")
                    || raw.as_ref().is_some_and(|bytes| {
                        serde_json::from_slice::<Value>(bytes)
                            .is_ok_and(|v| v.get("snapshot").is_some())
                    })
                {
                    return Err(
                        "No complete brand snapshot could be opened. Restore a trusted snapshot."
                            .into(),
                    );
                }
                // Read the original per-slot format exactly once. Preserve the
                // complete original input, including broken individual copies.
                let local = (0..LEGACY_SLOTS)
                    .map(|i| read(&dir.join(format!("brand-{i}.json"))))
                    .collect::<Result<Vec<_>>>()?;
                let committed = marker.exists() || raw.is_some();
                let importing = !committed
                    && local.iter().enumerate().any(|(i, bytes)| {
                        bytes
                            .as_ref()
                            .and_then(|b| serde_json::from_slice(b).ok())
                            .and_then(|v| Brand::parse(v, i, &[]))
                            .is_none()
                    });
                if importing {
                    imported = legacy()?;
                }
                initial = !committed
                    && local.iter().all(Option::is_none)
                    && imported.main.is_none()
                    && imported.backups.iter().all(Option::is_none);
                if !initial {
                    catalog::archive(&dir, &raw, &local)?;
                }
                let decode = |bytes: &Option<Vec<u8>>| {
                    bytes
                        .as_ref()
                        .and_then(|b| serde_json::from_slice::<Vec<Value>>(b).ok())
                        .unwrap_or_default()
                };
                let slots = decode(&raw);
                let swift = decode(&imported.main);
                let mut brands = vec![];
                let mut repair = BTreeSet::new();
                let count = if initial { 1 } else { LEGACY_SLOTS };
                for (index, bytes) in local.iter().take(count).enumerate() {
                    let parse = |v| Brand::parse(v, index, &brands);
                    let backup = |b: &Vec<u8>| serde_json::from_slice(b).ok().and_then(parse);
                    let main = slots.get(index).cloned().and_then(parse);
                    let local_copy = bytes.as_ref().and_then(backup);
                    let original = swift.get(index).cloned().and_then(parse);
                    let original_copy = imported
                        .backups
                        .get(index)
                        .and_then(Option::as_ref)
                        .and_then(backup);
                    let options = [main, local_copy, original, original_copy];
                    let mut valid = options.into_iter().flatten();
                    let first = valid.next();
                    let conflict = first.as_ref().is_some_and(|b| {
                        valid.any(|v| {
                            v.id != b.id
                                || v.profiles != b.profiles
                                || v.generations != b.generations
                        })
                    });
                    let brand = match first {
                        Some(brand) if !conflict => brand,
                        _ => {
                            if !initial {
                                repair.insert(index);
                            }
                            if conflict {
                                notes.push(format!("Slot {} has conflicting account or brand IDs. Both originals were preserved.",index+1));
                            }
                            Brand::empty(index)
                        }
                    };
                    brands.push(brand);
                }
                if importing && !initial {
                    notes.push("Imported your Mac settings. Review your brands and move shared credentials before posting.".into());
                }
                needs_save = true;
                catalog::Snapshot {
                    generation: 0,
                    retiring: Vec::new(),
                    brands,
                    repair,
                }
            }
        };
        let active = read(&dir.join("active.json"))?
            .and_then(|b| serde_json::from_slice::<String>(&b).ok())
            .or(imported.active)
            .filter(|id| snapshot.brands.iter().any(|b| b.id == *id))
            .unwrap_or_else(|| {
                if initial {
                    snapshot.brands[0].id.clone()
                } else {
                    String::new()
                }
            });
        let journal = Journal::load(
            &dir,
            !initial && (marker.exists() || raw.is_some() || dir.join("brand-0.json").exists()),
            imported.pending,
        )?;
        let mut repo = Self {
            dir,
            retiring: snapshot.retiring,
            library: Library {
                brands: snapshot.brands,
                active,
                notice: None,
                conflicts: BTreeMap::new(),
                cleanup: None,
                shared: BTreeMap::new(),
                repair: snapshot.repair,
                revision: snapshot.generation,
            },
            journal,
        };
        repo.library.check_owners();
        if !repo.library.conflicts.is_empty() {
            notes.push("A channel belongs to multiple brands. Disconnect it from every brand except its owner.".into());
        }
        if !repo.library.repair.is_empty() {
            let slots = repo
                .library
                .repair
                .iter()
                .map(|i| (i + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ");
            notes.push(format!(
                "Repair required for brand slots {slots}. Original records are archived. \
                 Restore a trusted snapshot or explicitly reset each affected slot."
            ));
        }
        if !notes.is_empty() {
            repo.library.notice = Some(notes.join(" "));
        }
        if needs_save {
            if !repo.library.active.is_empty() {
                write(&repo.dir.join("active.json"), &repo.library.active)?;
            }
            repo.save(repo.library.brands.clone())?;
        }
        if read(&marker)?.as_deref() != Some(b"2") {
            write(&marker, &2)?;
        }
        Ok(repo)
    }
    fn save(&mut self, brands: Vec<Brand>) -> Result<()> {
        self.commit_catalog(brands, self.library.repair.clone(), self.retiring.clone())
            .map(|_| ())
    }
    fn commit_catalog(
        &mut self,
        brands: Vec<Brand>,
        repair: BTreeSet<usize>,
        retiring: Vec<Brand>,
    ) -> Result<bool> {
        let snap = catalog::Snapshot {
            generation: self
                .library
                .revision
                .checked_add(1)
                .ok_or("Invalid generation")?,
            brands,
            repair,
            retiring,
        };
        let mirrored = catalog::save(&self.dir, &snap)?;
        if !mirrored {
            self.library.notice=Some("Only the primary brand catalog was saved. Check storage and reopen before continuing.".into());
        }
        self.library.brands = snap.brands;
        self.library.repair = snap.repair;
        self.retiring = snap.retiring;
        self.library.revision = snap.generation;
        self.library.check_owners();
        Ok(mirrored)
    }
    pub fn reset_slot(&mut self, id: &str) -> Result<()> {
        let i = self.index(id)?;
        if self.library.active != id {
            return Err("Choose this brand before resetting it.".into());
        }
        if !self.library.repair.remove(&i) {
            return Err("This slot does not require repair.".into());
        }
        if let Err(e) = self.save(self.library.brands.clone()) {
            self.library.repair.insert(i);
            return Err(e);
        }
        self.library.notice = None;
        Ok(())
    }
    pub fn check_active(&self, id: &str) -> Result<&Brand> {
        if id.is_empty() || self.library.active != id {
            return Err("Choose the intended brand first.".into());
        }
        let i = self.index(id)?;
        if self.library.repair.contains(&i) {
            return Err("Repair this brand before making changes.".into());
        }
        Ok(&self.library.brands[i])
    }
    pub fn transfer(&mut self, vault: &dyn Vault, id: &str, p: Platform) -> Result<()> {
        let brand = self.check_active(id)?;
        if !brand.shared(p) {
            return Err("This channel is already independent.".into());
        }
        let profile = brand.profiles[&p].clone();
        let credential = vault.read(&brand.key(p))?;
        if credential
            .identity
            .as_ref()
            .is_some_and(|s| *s != profile.identity())
        {
            return Err("The original account changed. Reconnect the intended account.".into());
        }
        self.connect(vault, id, p, Some((profile, credential)))
    }
    pub fn index(&self, id: &str) -> Result<usize> {
        self.library
            .brands
            .iter()
            .position(|b| b.id == id)
            .ok_or_else(|| "Unknown brand.".into())
    }
    pub fn select(&mut self, id: String) -> Result<()> {
        self.index(&id)?;
        write(&self.dir.join("active.json"), &id)?;
        self.library.active = id;
        Ok(())
    }
    // BR-02. Fold only the comparison key. Keep the spelling and length
    // of the trimmed display name even when folding expands a character.
    fn name_key(name: &str) -> String {
        unicase::UniCase::new(name.trim()).to_folded_case()
    }
    fn checked_name(name: &str, seen: &mut BTreeSet<String>) -> Result<String> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 40
            || name
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err("Enter a brand name of 1–40 characters on one line.".into());
        }
        if !seen.insert(Self::name_key(name)) {
            return Err("A brand with that name already exists. Choose a different name.".into());
        }
        Ok(name.to_owned())
    }
    pub fn add_brand(&mut self, name: &str) -> Result<()> {
        let mut seen = self
            .library
            .brands
            .iter()
            .map(|b| Self::name_key(&b.name))
            .collect();
        let name = Self::checked_name(name, &mut seen)?;
        let mut brands = self.library.brands.clone();
        let brand = Brand::new(name);
        let id = brand.id.clone();
        brands.push(brand);
        self.save(brands)?;
        // The catalog is already committed. Do not invite the caller to
        // create the brand again if writing the separate selection failed.
        if self.select(id).is_err() {
            self.library.notice = Some(
                "The brand was created, but the selection could not be saved. \
                 Check local storage and select the new brand."
                    .into(),
            );
        }
        Ok(())
    }
    pub fn rename(&mut self, names: Vec<String>) -> Result<()> {
        if names.len() != self.library.brands.len() {
            return Err("The brand list changed. Reopen Manage brands and try again.".into());
        }
        let mut brands = self.library.brands.clone();
        let mut seen = BTreeSet::new();
        for (b, name) in brands.iter_mut().zip(names) {
            b.name = Self::checked_name(&name, &mut seen)?;
        }
        self.save(brands)
    }
    pub fn delete_brand(
        &mut self,
        vault: &dyn Vault,
        id: &str,
        revision: u64,
        confirmed: bool,
    ) -> Result<()> {
        if !confirmed {
            return Err("Confirm deletion before removing a brand.".into());
        }
        if self.library.revision != revision {
            return Err(
                "The brand or its channels changed. Reopen Manage brands to review them.".into(),
            );
        }
        let index = self.index(id)?;
        self.finish_change(vault)?;
        let mut brands = self.library.brands.clone();
        self.journal.preserve_confirmations(id)?;
        let removed = brands.remove(index);
        let repair = self
            .library
            .repair
            .iter()
            .copied()
            .filter(|i| *i != index)
            .map(|i| if i > index { i - 1 } else { i })
            .collect();
        // Save a recoverable cleanup job in the same atomic commit as the
        // removal. Never erase credentials while their brand is still live.
        let mut retiring = self.retiring.clone();
        retiring.push(removed);
        let mirrored = self.commit_catalog(brands, repair, retiring)?;
        self.library.notice = None;
        if self.library.active == id {
            self.library.active.clear();
            // A stale selection is also rejected by ID on the next launch.
            if write(&self.dir.join("active.json"), &"").is_err() {
                self.library.notice = Some(
                    "The saved brand selection could not be cleared. Check local storage.".into(),
                );
            }
        }
        if !mirrored {
            self.library.cleanup = Some(
                "The brand was removed. Check storage and reopen Post Them all to repair \
                 the backup and finish removing post history and credentials."
                    .into(),
            );
        } else if let Err(error) = self.finish_deletion(vault) {
            self.library.cleanup = Some(error);
        }
        Ok(())
    }
    fn finish_deletion(&mut self, vault: &dyn Vault) -> Result<()> {
        if self.retiring.is_empty() {
            return Ok(());
        }
        let mut pending = Vec::new();
        for retired in &self.retiring {
            // X can have a pending verification even without a connected profile.
            let connected = retired.profiles.keys().map(|p| retired.key(*p));
            let mut failed = crate::posts::purge_brand(&self.dir, &retired.id).is_err();
            for key in retired.staged_x_keys().chain(connected) {
                if vault.remove(&key).is_err() {
                    failed = true;
                }
            }
            if failed {
                pending.push(retired.clone())
            }
        }
        if pending.len() != self.retiring.len() {
            self.commit_catalog(
                self.library.brands.clone(),
                self.library.repair.clone(),
                pending,
            )
            .map_err(|_| "Check storage and reopen Post Them all to finish credential cleanup.")?;
        }
        if !self.retiring.is_empty() {
            return Err(
                "Post history or credentials from deleted brands are pending removal. \
                 Check local storage, unlock your credential store and reopen Post Them all to retry.".into(),
            );
        }
        self.library.cleanup = None;
        Ok(())
    }
    fn change_path(&self) -> PathBuf {
        self.dir.join("account-change.json")
    }

    fn finish_change(&mut self, vault: &dyn Vault) -> Result<()> {
        let path = self.change_path();
        let Some(bytes) = read(&path)? else {
            return Ok(());
        };
        let Change {
            before,
            after,
            platform: p,
        } = serde_json::from_slice(&bytes).map_err(
            |_| "The account change record is damaged. Restore it before changing accounts.",
        )?;
        let i = self.index(&before.id)?;
        let current = &self.library.brands[i];
        // Never use an arbitrary vault key from a journal.
        if before.id != after.id
            || [&before, &after]
                .iter()
                .any(|b| b.generations.values().any(|g| Uuid::parse_str(g).is_err()))
        {
            return Err("Invalid credential reference. Review account settings.".into());
        }
        let matches = |b: &Brand| {
            current.profiles.get(&p) == b.profiles.get(&p) && current.key(p) == b.key(p)
        };
        let committed = matches(&after);
        let retired = if committed {
            &before
        } else if matches(&before) {
            &after
        } else {
            return Err(
                "Cannot safely determine which credential to retire. Check your account settings."
                    .into(),
            );
        };

        // BR-07. Setup belongs to the before slot even on first connection.
        // On rollback it must remain available to resume verification. Keep
        // the change record until every removal succeeds, including on restart.
        if !current.profiles.contains_key(&p) || current.key(p) != retired.key(p) {
            if committed && p == X {
                for key in retired.staged_x_keys() {
                    vault.remove(&key)?;
                }
            }
            if retired.profiles.contains_key(&p) {
                vault.remove(&retired.key(p))?;
            }
        }
        fs::remove_file(path).map_err(|e| e.to_string())?;
        if self.retiring.is_empty() {
            self.library.cleanup = None;
        }
        Ok(())
    }

    pub fn connect(
        &mut self,
        vault: &dyn Vault,
        id: &str,
        p: Platform,
        account: Option<(Profile, Credential)>,
    ) -> Result<()> {
        self.finish_change(vault)?;
        let i = self.index(id)?;
        let mut brands = self.library.brands.clone();
        let before = brands[i].clone();
        let candidate = if let Some((profile, mut credential)) = account {
            if let Some(other) = brands.iter().find(|b| {
                b.id != id
                    && b.profiles
                        .get(&p)
                        .is_some_and(|x| x.identity() == profile.identity())
            }) {
                return Err(format!(
                    "This {} account is already connected to {}.",
                    p.name(),
                    other.name
                ));
            }
            credential.identity = Some(profile.identity());
            brands[i].generations.insert(p, Uuid::new_v4().to_string());
            brands[i].profiles.insert(p, profile);
            Some(credential)
        } else {
            if brands[i].profiles.remove(&p).is_none() {
                return Ok(());
            }
            brands[i].generations.remove(&p);
            None
        };
        write(
            &self.change_path(),
            &Change {
                before,
                after: brands[i].clone(),
                platform: p,
            },
        )?;
        let result = (|| {
            if let Some(auth) = candidate {
                vault.save(&brands[i].key(p), &auth)?;
            }
            self.save(brands)
        })();
        if let Err(error) = self.finish_change(vault) {
            let warning =
                format!("Credential cleanup is pending. Reopen Post Them all to retry. {error}");
            self.library.cleanup = Some(warning.clone());
            if let Err(original) = result {
                return Err(format!("{original} {warning}"));
            }
        }
        result
    }
}
pub fn fingerprint(
    p: Platform,
    profile: &Profile,
    text: &str,
    media: &[u8],
    remote: &str,
) -> String {
    let hash = if p == Instagram {
        remote.into()
    } else if media.is_empty() {
        String::new()
    } else {
        STANDARD.encode(Sha256::digest(media))
    };
    let input = [p.name(), &profile.identity(), &hash, text].join("\0");
    format!(
        "pending.v1.{}",
        STANDARD.encode(Sha256::digest(input.as_bytes()))
    )
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
