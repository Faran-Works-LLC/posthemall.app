//! A generation always contains all brands together. The primary file
//! commits the transaction. A staged mirror cannot become a committed backup.
use super::*;
const PRIMARY: &str = "brands.json";
const MIRROR: &str = "brands.backup.json";

#[derive(Serialize, Deserialize, Clone, PartialEq)]
pub struct Snapshot {
    pub generation: u64,
    pub brands: Vec<Brand>,
    pub repair: BTreeSet<usize>,
    // Keep earlier snapshots byte-compatible for checksum validation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub retiring: Vec<Brand>,
}
#[derive(Serialize, Deserialize)]
struct Envelope {
    snapshot: Snapshot,
    digest: String,
}
fn digest(s: &Snapshot) -> Result<String> {
    Ok(STANDARD.encode(Sha256::digest(
        serde_json::to_vec(s).map_err(|e| e.to_string())?,
    )))
}
fn parse(bytes: &[u8]) -> Option<Snapshot> {
    let Envelope {
        snapshot,
        digest: expected,
    } = serde_json::from_slice(bytes).ok()?;
    if snapshot.generation == 0
        || snapshot.repair.iter().any(|i| *i >= snapshot.brands.len())
        || digest(&snapshot).ok()? != expected
    {
        return None;
    }
    for (i, b) in snapshot.brands.iter().enumerate() {
        if i != 0 && b.legacy() {
            return None;
        }
        b.validate(&snapshot.brands[..i])?;
    }
    for removed in &snapshot.retiring {
        removed.validate(&snapshot.brands)?;
    }
    Some(snapshot)
}
fn preserve(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let copy = dir.join(format!("archive-{}-{name}", Uuid::new_v4()));
    fs::write(copy, bytes).map_err(|e| e.to_string())
}
pub(super) fn archive(dir: &Path, raw: &Option<Vec<u8>>, local: &[Option<Vec<u8>>]) -> Result<()> {
    if let Some(bytes) = raw {
        preserve(dir, PRIMARY, bytes)?
    }
    for (i, data) in local.iter().enumerate() {
        if let Some(bytes) = data {
            preserve(dir, &format!("brand-{i}.json"), bytes)?
        }
    }
    Ok(())
}
pub(super) fn load(dir: &Path, notes: &mut Vec<String>) -> Result<Option<Snapshot>> {
    let a = read(&dir.join(PRIMARY))?;
    let b = read(&dir.join(MIRROR))?;
    let primary = a.as_deref().and_then(parse);
    let backup = b.as_deref().and_then(parse);
    if let (Some(x), Some(y)) = (&primary, &backup) {
        if x == y {
            return Ok(primary);
        }
        // Accept a missing ID only when the newer generation explicitly
        // records that exact removal. All surviving IDs must keep their order.
        let (old, new) = if x.generation < y.generation {
            (x, y)
        } else {
            (y, x)
        };
        let mut current = new.brands.iter();
        let consistent = old
            .brands
            .iter()
            .filter(|b| !new.retiring.contains(b))
            .all(|b| current.next().is_some_and(|v| v.id == b.id));
        if x.generation == y.generation || !consistent {
            let describe = |s: &Snapshot| {
                let slots = s
                    .brands
                    .iter()
                    .map(|b| format!("{} ({})", b.name, b.id))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("generation {} — {slots}", s.generation)
            };
            return Err(format!(
                "The brand snapshots disagree. Primary {}. Backup {}. Check the saved account mappings in the data folder before choosing a snapshot.",
                describe(x),
                describe(y)
            ));
        }
    }
    let Some(best) = primary
        .into_iter()
        .chain(backup)
        .max_by_key(|x| x.generation)
    else {
        if b.is_some() {
            return Err("Both brand snapshots are damaged. Restore a trusted copy.".into());
        }
        return Ok(None);
    };
    notes.push(format!(
        "Recovered your brands from generation {}. Review the channels before posting.",
        best.generation
    ));
    restore_snapshot(dir, &best)?;
    Ok(Some(best))
}
fn restore_snapshot(dir: &Path, s: &Snapshot) -> Result<()> {
    for name in [PRIMARY, MIRROR] {
        if let Some(old) = read(&dir.join(name))? {
            preserve(dir, name, &old)?;
        }
    }
    save(dir, s)?
        .then_some(())
        .ok_or("Failed to restore backup. Check local storage and retry.".into())
}
pub fn restore(dir: &Path, backup: bool) -> Result<()> {
    let path = dir.join(if backup { MIRROR } else { PRIMARY });
    let s = read(&path)?
        .as_deref()
        .and_then(parse)
        .ok_or("The selected copy is missing or damaged.")?;
    // NF-02. Clear selection before either live snapshot can change.
    // A crash now leaves the conflict unresolved or a catalog with no selection.
    write(&dir.join("active.json"), &"")?;
    restore_snapshot(dir, &s)
}
pub fn save(dir: &Path, s: &Snapshot) -> Result<bool> {
    let data = Envelope {
        snapshot: s.clone(),
        digest: digest(s)?,
    };
    // Validate and stage both paths before the primary commit. A failure
    // before that point leaves both live generations and vault keys intact.
    let mirror = dir.join(MIRROR);
    if mirror.exists() && !mirror.is_file() {
        return Err("The brand backup path is not a file.".into());
    }
    let staged = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(staged.as_file(), &data).map_err(|e| e.to_string())?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    write(&dir.join(PRIMARY), &data)?;
    // A crash here leaves the old mirror intact. load repairs it using
    // the higher committed generation before any further mutation.
    Ok(staged.persist(mirror).is_ok())
}
