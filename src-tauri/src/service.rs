//! Single writer. Readers see the last committed snapshot during network I/O.
use super::*;
pub const INTERRUPTED: &str = "Operation interrupted. Reopen Post Them all and check Deliveries.";
const BUSY: &str = "Finish the current operation first.";
pub struct Candidate {
    pub ticket: String,
    pub profile: Profile,
    pub credential: Credential,
    pub id: String,
    pub platform: Platform,
    pub expected: String,
    pub revision: u64,
    pub setup: String,
}
// RC-03. Keep only the last batch's outcomes. Reconciliation always
// attaches the current journal, which may have changed since the send.
pub struct LastPublish {
    pub batch: String,
    pub brand: String,
    post_id: Option<String>,
    results: publish::Outcomes,
    keys: BTreeMap<Platform, String>,
}

pub struct Work {
    pub repo: Repository,
    pub candidate: Option<Candidate>,
    pub last: Option<Arc<LastPublish>>,
}

impl Work {
    pub fn remember(&mut self, batch: String, brand: String, report: &Report) {
        self.last = Some(Arc::new(LastPublish {
            batch,
            brand,
            post_id: report.post_id.clone(),
            results: report.results.clone(),
            keys: report.keys.clone(),
        }));
    }
}

struct Reservation {
    id: String,
    cancel: watch::Sender<bool>,
}
struct Inner {
    state: Result<Work>,
    running: Option<Reservation>,
}
#[derive(Clone)]
pub struct Desktop {
    inner: Arc<Mutex<Inner>>,
    pub dir: PathBuf,
    pub api: Arc<Api>,
    pub smoke: bool,
}
fn initial(dir: PathBuf, smoke: bool) -> Result<Work> {
    let repo = if smoke {
        let mut r = Repository::isolated(dir.clone())?;
        let sample = serde_json::json!({
            "revision": 2,
            "legacy": [],
            "records": {"sample": {
                "brand": r.library.active,
                "platform": "X",
                "account": "Sample",
                "started": 1,
                "postId": null
            }}
        });
        for file in ["pending.json", "pending.backup.json"] {
            std::fs::write(dir.join(file), sample.to_string()).map_err(|e| e.to_string())?;
        }
        let mut brand = r.library.brands[0].clone();
        brand.profiles.insert(
            Platform::X,
            Profile {
                id: "10".into(),
                name: "Test account".into(),
                handle: None,
                organization: false,
            },
        );
        let draft = Draft {
            text: "History sample".into(),
            image: None,
            remote: None,
        };
        let archive = posts::Archive::begin(
            &dir,
            &brand,
            &draft,
            None,
            &[Platform::X].into(),
            &posts::Attempt {
                batch: "sample-post",
                retry: None,
            },
        )?;
        archive.result(Platform::X, &Outcome::Sent("1234".into()))?;
        r.journal = store::delivery::Journal::load(&dir, true, BTreeSet::new())?;
        r
    } else {
        Repository::open(dir)?
    };
    Ok(Work {
        repo,
        candidate: None,
        last: None,
    })
}
impl Desktop {
    pub fn new(dir: PathBuf, smoke: bool) -> Self {
        let state = initial(dir.clone(), smoke);
        Self {
            inner: Arc::new(Mutex::new(Inner {
                state,
                running: None,
            })),
            dir,
            api: Arc::new(Api::new()),
            smoke,
        }
    }
    pub fn live(&self) -> Result<()> {
        if self.smoke {
            Err("Disabled in the isolated test.".into())
        } else {
            Ok(())
        }
    }
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn busy(&self) -> bool {
        self.lock().running.is_some()
    }
    // Project just the requested data under the lock. No disk or network I/O
    // here, and no reader needs a copy of the pending verification credential.
    pub fn read<T>(&self, project: impl FnOnce(&Repository) -> Result<T>) -> Result<T> {
        let guard = self.lock();
        let state = guard.state.as_ref().map_err(Clone::clone)?;
        project(&state.repo)
    }

    pub fn history_dir(&self, id: &str) -> Result<PathBuf> {
        self.read(|repo| {
            repo.check_active(id)?;
            Ok(repo.dir.clone())
        })
    }
    pub fn cancel(&self, id: &str) {
        if let Some(op) = &self.lock().running
            && op.id == id
        {
            op.cancel.send_replace(true);
        }
    }
    pub fn reconcile(&self, id: &str, batch: &str) -> Result<Option<Report>> {
        let guard = self.lock();
        if guard.running.as_ref().is_some_and(|r| r.id == batch) {
            return Ok(None);
        }
        let state = guard.state.as_ref().map_err(Clone::clone)?;
        state.repo.check_active(id)?;
        let history = state.repo.journal.status();
        if let Some(last) = &state.last
            && last.batch == batch
            && last.brand == id
        {
            return Ok(Some(Report {
                post_id: last.post_id.clone(),
                results: last.results.clone(),
                keys: last.keys.clone(),
                history,
            }));
        }
        let mut report = Report {
            post_id: None,
            history,
            keys: BTreeMap::new(),
            results: BTreeMap::new(),
        };
        for (key, r) in &report.history.records {
            if r.brand == id && r.batch_id == batch && !r.preparing {
                report.keys.insert(r.platform, key.clone());
                report.results.insert(
                    r.platform,
                    r.post_id
                        .clone()
                        .map(Outcome::Sent)
                        .unwrap_or(Outcome::Unknown),
                );
            }
        }
        Ok(Some(report))
    }
    pub async fn reopen(&self, backup: Option<bool>) -> Result<()> {
        self.live()?;
        let app = self.clone();
        tokio::task::spawn_blocking(move || {
            {
                let mut inner = app.lock();
                if inner.running.is_some() || inner.state.is_ok() {
                    return Err("Already open. Restart to reload.".into());
                }
                inner.running = Some(Reservation {
                    id: "startup".into(),
                    cancel: watch::channel(false).0,
                });
            }
            let state = (|| {
                if let Some(use_backup) = backup {
                    store::catalog::restore(&app.dir, use_backup)?;
                }
                initial(app.dir.clone(), false)
            })();
            let mut inner = app.lock();
            inner.running = None;
            inner.state = state;
            inner.state.as_ref().map(|_| ()).map_err(Clone::clone)
        })
        .await
        .map_err(|_| INTERRUPTED)?
    }
    pub async fn change<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Repository) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.run(Uuid::new_v4().to_string(), move |state, _, _| {
            f(&mut state.repo)
        })
        .await
    }
    pub async fn run<T: Send + 'static>(
        &self,
        id: String,
        f: impl FnOnce(&mut Work, &Api, watch::Receiver<bool>) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (cancel, rx) = watch::channel(false);
        let mut state = {
            let mut inner = self.lock();
            if inner.running.is_some() {
                return Err(BUSY.into());
            }
            let current = inner.state.as_mut().map_err(|e| e.clone())?;
            let snapshot = Work {
                repo: current.repo.clone(),
                candidate: current.candidate.take(),
                last: current.last.clone(),
            };
            inner.running = Some(Reservation {
                id: id.clone(),
                cancel,
            });
            snapshot
        };
        let revision = state.repo.library.revision;
        let app = self.clone();
        // The worker owns the reservation even if the IPC caller disappears.
        tokio::task::spawn_blocking(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                f(&mut state, &app.api, rx)
            }));
            let mut inner = app.lock();
            if !inner.running.take().is_some_and(|r| r.id == id)
                || !inner
                    .state
                    .as_ref()
                    .is_ok_and(|s| s.repo.library.revision == revision)
                || result.is_err()
            {
                inner.state = Err(INTERRUPTED.into());
                return Err(INTERRUPTED.into());
            }
            inner.state = Ok(state);
            result.unwrap_or_else(|_| Err(INTERRUPTED.into()))
        })
        .await
        .map_err(|_| INTERRUPTED)?
    }
}
