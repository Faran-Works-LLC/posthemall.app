use super::*;
use crate::posts::{self, Archive, Attempt, Filters};
use crate::{
    api::{Api, Failure},
    publish::{Batch, Draft, Outcome},
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};
use tempfile::tempdir;

#[derive(Default)]
struct FakeVault(Mutex<BTreeMap<String, Credential>>);
impl Vault for FakeVault {
    fn optional(&self, key: &str) -> Result<Option<Credential>> {
        Ok(self.0.lock().unwrap().get(key).cloned())
    }
    fn read(&self, key: &str) -> Result<Credential> {
        self.0
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .ok_or("Missing token".into())
    }
    fn save(&self, key: &str, value: &Credential) -> Result<()> {
        self.0.lock().unwrap().insert(key.to_owned(), value.clone());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<()> {
        self.0.lock().unwrap().remove(key);
        Ok(())
    }
}
fn isolated(path: &Path) -> Repository {
    Repository::load(path.into(), || Ok(Legacy::default())).unwrap()
}
fn with_brands(path: &Path, count: usize) -> Repository {
    let mut repo = isolated(path);
    for index in 2..=count {
        repo.add_brand(&format!("Brand {index}")).unwrap();
    }
    repo.select(ORIGINAL.into()).unwrap();
    repo
}
fn credentials(id: &str, p: Platform) -> (Profile, Credential) {
    (
        Profile {
            id: id.into(),
            name: "Test".into(),
            handle: None,
            organization: p == LinkedIn,
        },
        Credential {
            token: format!("private-{}", p.name()),
            ..Default::default()
        },
    )
}
fn draft() -> Draft {
    Draft {
        text: "Hello".into(),

        image: None,
        remote: None,
    }
}
fn photo() -> Draft {
    let mut buf = vec![];
    image::DynamicImage::new_rgb8(32, 32)
        .write_to(
            &mut std::io::Cursor::new(&mut buf),
            image::ImageFormat::Jpeg,
        )
        .unwrap();
    Draft {
        image: Some(STANDARD.encode(buf)),
        remote: Some("https://example.com/test.jpg".into()),
        ..draft()
    }
}
#[test]
fn swift_import_and_recovery() {
    let dir = tempdir().unwrap();
    let mut brands: Vec<_> = (0..4).map(|i| json!(Brand::empty(i))).collect();
    brands[1]["profiles"] = json!(["X",{"id":"4","name":"Studio","handle":"studio"}]);
    let selected = brands[1]["id"].as_str().unwrap().to_owned();
    let mut plist = plist::Dictionary::new();
    plist.insert(
        "brands.v1".into(),
        plist::Value::Data(serde_json::to_vec(&brands).unwrap()),
    );
    plist.insert("activeBrand".into(), selected.clone().into());
    plist.insert("pending.v1.hash".into(), true.into());
    let mut bytes = vec![];
    plist::to_writer_binary(&mut bytes, &plist).unwrap();
    let repo = Repository::load(dir.path().into(), || decode_legacy(&bytes)).unwrap();
    assert_eq!(repo.library.active, selected);
    assert_eq!(repo.library.brands[0].key(X), "X");
    assert_eq!(repo.library.brands[1].key(X), format!("{selected}/X"));
    assert_eq!(repo.library.brands[1].profiles[&X].identity(), "account:4");
    fs::write(dir.path().join("brands.json"), b"broken").unwrap();
    let recovered = Repository::load(dir.path().into(), || panic!("imported twice")).unwrap();
    assert_eq!(recovered.library.brands, repo.library.brands);
    assert!(recovered.library.notice.is_some());
    assert!(recovered.journal.contains("pending.v1.hash"));
    let token: Credential =
        serde_json::from_value(json!({"token":"sample","clientID":"app","expires":100.0})).unwrap();
    assert_eq!(token.client_id.as_deref(), Some("app"));
}
#[test]
fn brands_stay_separate() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 4);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    assert!(
        repo.connect(&vault, &second, X, Some(credentials("1", X)))
            .is_err()
    );
    repo.connect(&vault, &second, X, Some(credentials("2", X)))
        .unwrap();
    assert!(
        repo.rename(["one", "two", "ONE", "four"].map(String::from).to_vec())
            .is_err()
    );
    repo.rename(["A", "B", "C", "D"].map(String::from).to_vec())
        .unwrap();
    repo.select(second.clone()).unwrap();
    let old_key = repo.library.brands[0].key(X);
    repo.connect(&vault, ORIGINAL, X, None).unwrap();
    let reopened = isolated(dir.path());
    assert_eq!(reopened.library.active, second);
    assert!(vault.read(&old_key).is_err());
    assert_eq!(
        vault
            .read(&reopened.library.brands[1].key(X))
            .unwrap()
            .identity
            .as_deref(),
        Some("account:2")
    );
    assert!(
        !fs::read_to_string(dir.path().join("brands.json"))
            .unwrap()
            .contains("private-")
    );
}
#[tokio::test]
async fn invalid_credentials_block_the_whole_batch() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    for p in [X, Facebook] {
        repo.connect(&vault, ORIGINAL, p, Some(credentials("1", p)))
            .unwrap();
    }
    vault.remove(&repo.library.brands[0].key(Facebook)).unwrap();
    let mut api = Api::new();
    api.mock = Some(Arc::new(|_| panic!("network before local preflight")));
    let mut batch = Batch {
        repo: &mut repo,
        vault: &vault,
        api: &api,
    };
    assert!(
        batch
            .send(ORIGINAL, draft(), [X, Facebook].into(), |_, _| {})
            .await
            .is_err()
    );
    assert!(
        batch
            .send(ORIGINAL, draft(), [Instagram].into(), |_, _| {})
            .await
            .is_err()
    );
    api.mock = Some(Arc::new(|req| {
        assert_eq!(req.method(), "GET");
        Ok((
            200,
            json!({"data":{"id":"wrong","name":"Test","username":"Test"}}),
            None,
        ))
    }));
    assert!(
        Batch {
            repo: &mut repo,
            vault: &vault,
            api: &api
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .is_err()
    );
    assert!(repo.journal.status().records.is_empty());
}
#[tokio::test]
async fn refresh_on_expiry_or_401_before_exactly_one_write() {
    for expired in [true, false] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        let (profile, mut auth) = credentials("1", X);
        auth.client_id = Some("app".into());
        auth.refresh = Some("original".into());
        auth.expires = expired.then_some(0.);
        repo.connect(&vault, ORIGINAL, X, Some((profile, auth)))
            .unwrap();
        let mut api = Api::new();
        let writes = Arc::new(AtomicUsize::new(0));
        let calls = writes.clone();
        api.mock = Some(Arc::new(move |req| match req.url().path() {
            "/2/users/me" if req.headers()["authorization"] == "Bearer private-X" => {
                assert!(!expired);
                Ok((401, json!({}), None))
            }
            "/2/oauth2/token" => {
                let body = std::str::from_utf8(req.body().unwrap().as_bytes().unwrap()).unwrap();
                assert!(body.contains("refresh_token=original") && body.contains("client_id=app"));
                Ok((
                    200,
                    json!({"access_token":"current","refresh_token":"next","expires_in":7200}),
                    None,
                ))
            }
            "/2/users/me" => {
                assert_eq!(req.headers()["authorization"], "Bearer current");
                Ok((
                    200,
                    json!({"data":{"id":"1","name":"Test","username":"Test"}}),
                    None,
                ))
            }
            "/2/tweets" => {
                calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(req.headers()["authorization"], "Bearer current");
                Ok((401, json!({}), None))
            }
            _ => panic!("unexpected route"),
        }));
        let result = Batch {
            repo: &mut repo,
            vault: &vault,
            api: &api,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .unwrap();
        assert!(matches!(result.results[&X], Outcome::Failed(_)));
        assert_eq!(
            vault
                .read(&repo.library.brands[0].key(X))
                .unwrap()
                .refresh
                .as_deref(),
            Some("next")
        );
        assert_eq!(writes.load(Ordering::SeqCst), 1);
    }
}
#[tokio::test]
async fn uncertain_delivery_survives_restart_and_holds_other_destinations() {
    for malformed in [false, true] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        for p in [X, Facebook] {
            repo.connect(&vault, ORIGINAL, p, Some(credentials("1", p)))
                .unwrap();
        }
        let mut api = Api::new();
        api.mock = Some(Arc::new(move |req| match req.url().path() {
            "/2/users/me" => Ok((
                200,
                json!({"data":{"id":"1","name":"Test","username":"Test"}}),
                None,
            )),
            "/2/tweets" if malformed => Ok((201, json!({"data":{"id":"."}}), None)),
            "/2/tweets" => Err(Failure::Other("timeout".into())),
            _ => panic!(),
        }));
        let first = Batch {
            repo: &mut repo,
            vault: &vault,
            api: &api,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .unwrap();
        assert_eq!(first.results[&X], Outcome::Unknown);
        let post = first.post_id.as_ref().unwrap();
        assert_eq!(
            posts::detail(dir.path(), ORIGINAL, post).unwrap().channels[0].state,
            "unknown"
        );
        let mut reopened = isolated(dir.path());
        api.mock = Some(Arc::new(|_| panic!("replayed a post")));
        let second = Batch {
            repo: &mut reopened,
            vault: &vault,
            api: &api,
        }
        .send(ORIGINAL, draft(), [X, Facebook].into(), |_, _| {})
        .await
        .unwrap();
        assert_eq!(second.results[&X], Outcome::PriorUnknown);
        assert_eq!(second.results[&Facebook], Outcome::Held);
        reopened
            .journal
            .review(ORIGINAL, &first.keys[&X], false)
            .unwrap();
        assert!(reopened.journal.status().records.is_empty());
        let page = posts::list(dir.path(), ORIGINAL, Filters::default()).unwrap();
        assert_eq!(page.posts.len(), 1);
        assert_eq!(page.posts[0].channels[0].state, "failed");
    }
}
fn photo_api() -> Api {
    let mut api = Api::new();
    api.mock_image = Some(STANDARD.decode(photo().image.unwrap()).unwrap());
    let attempts = AtomicUsize::new(0);
    api.mock = Some(Arc::new(move |req| {
        let host = req.url().host_str().unwrap();
        let path = req.url().path();
        let p = match host {
            "api.x.com" => X,
            "graph.facebook.com" => Facebook,
            "graph.instagram.com" => Instagram,
            "api.linkedin.com" | "www.linkedin.com" => LinkedIn,
            _ => panic!(),
        };
        assert_eq!(
            req.headers()["authorization"],
            format!("Bearer private-{}", p.name())
        );
        let data = match path {
            "/2/users/me" => json!({"data":{"id":"42","name":"test","username":"test"}}),
            "/2/media/upload" => json!({"data":{"id":"media"}}),
            "/2/tweets" => json!({"data":{"id":"123"}}),
            "/v27.0/me" if p == Facebook => json!({"id":"42","name":"test","category":"Page"}),
            "/v27.0/42/photos" => json!({"post_id":"42_456"}),
            "/v27.0/me" => json!({"user_id":42,"username":"ig"}),
            "/v27.0/42/media" => json!({"id":"container"}),
            "/v27.0/container" => {
                json!({"status_code":if attempts.fetch_add(1,Ordering::SeqCst)==0 {"IN_PROGRESS"}else{"FINISHED"}})
            }
            "/v27.0/42/media_publish" => json!({"id":"321"}),
            "/v27.0/321" => json!({"permalink":"https://www.instagram.com/p/abc123/"}),
            "/rest/organizations/42" => json!({"id":42,"localizedName":"test"}),
            "/rest/images" => {
                json!({"value":{"image":"asset","uploadUrl":"https://www.linkedin.com/upload"}})
            }
            "/upload" => {
                assert_eq!(req.method(), "PUT");
                json!({})
            }
            "/rest/images/asset" => json!({"status":"AVAILABLE"}),
            "/rest/posts" => {
                let body: Value =
                    serde_json::from_slice(req.body().unwrap().as_bytes().unwrap()).unwrap();
                assert_eq!(body["author"], "urn:li:organization:42");
                return Ok((201, Value::Null, Some("urn:li:share:789".into())));
            }
            _ => panic!("unexpected route {path}"),
        };
        Ok((200, data, None))
    }));
    api
}

#[tokio::test(start_paused = true)]
async fn four_channel_photo_and_organization_author() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 3);
    let vault = FakeVault::default();
    let brand = repo.library.brands[2].id.clone();
    repo.select(brand.clone()).unwrap();
    let targets = [X, Facebook, Instagram, LinkedIn];
    for p in targets {
        repo.connect(&vault, &brand, p, Some(credentials("42", p)))
            .unwrap();
    }
    let api = photo_api();
    let result = Batch {
        repo: &mut repo,
        vault: &vault,
        api: &api,
    }
    .send(&brand, photo(), targets.into(), |_, _| {})
    .await
    .unwrap();
    for (p, post) in targets
        .into_iter()
        .zip(["123", "42_456", "321", "urn:li:share:789"])
    {
        assert_eq!(result.results[&p], Outcome::Sent(post.into()));
    }
    assert_eq!(repo.journal.status().records.len(), 4);
    repo.journal
        .acknowledge(&brand, &result.keys.values().cloned().collect::<Vec<_>>())
        .unwrap();
    assert!(repo.journal.status().records.is_empty());
    let saved = posts::detail(dir.path(), &brand, &result.post_id.unwrap()).unwrap();
    assert_eq!(saved.text, "Hello");
    assert_eq!(
        saved.image,
        Some(format!("data:image/jpeg;base64,{}", photo().image.unwrap()))
    );
    assert_eq!(saved.remote, photo().remote);
    assert_eq!(saved.channels.len(), 4);
    assert!(saved.channels.iter().all(|c| c.state == "sent"));
    assert_eq!(
        saved
            .channels
            .iter()
            .find(|c| c.platform == Instagram)
            .unwrap()
            .link
            .as_deref(),
        Some("https://www.instagram.com/p/abc123/")
    );
    assert!(
        !fs::read(dir.path().join("posts.sqlite3"))
            .unwrap()
            .windows(9)
            .any(|b| b == b"private-X")
    );
}

#[test]
fn failed_replacement_and_disconnect_leave_live_key_and_backup_untouched() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    let original = repo.library.brands[0].clone();
    let key = original.key(X);
    // Fail the last backup write, after the candidate has reached the vault.
    let damaged = dir.path().join("brands.backup.json");
    let saved = dir.path().join("saved");
    fs::rename(&damaged, &saved).unwrap();
    fs::create_dir(&damaged).unwrap();
    for replacement in [Some(credentials("2", X)), None] {
        assert!(repo.connect(&vault, ORIGINAL, X, replacement).is_err());
        assert_eq!(repo.library.brands[0], original);
        assert_eq!(
            vault.read(&key).unwrap().identity.as_deref(),
            Some("account:1")
        );
        assert_eq!(vault.0.lock().unwrap().len(), 1);
        assert_eq!(
            fs::read(&saved).unwrap(),
            fs::read(dir.path().join("brands.json")).unwrap()
        );
    }
    fs::rename(&damaged, dir.path().join("failure")).unwrap();
    fs::rename(saved, damaged).unwrap();
    let mut reopened = isolated(dir.path());
    assert_eq!(reopened.library.brands[0], original);
    reopened
        .connect(&vault, ORIGINAL, X, Some(credentials("2", X)))
        .unwrap();
    assert!(vault.read(&key).is_err());
    assert_eq!(
        vault
            .read(&reopened.library.brands[0].key(X))
            .unwrap()
            .identity
            .as_deref(),
        Some("account:2")
    );
}

#[test]
fn interrupted_vault_operation_keeps_only_the_committed_credential() {
    for committed in [false, true] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        let (profile, auth) = credentials("1", X);
        // Simulate the unversioned entry shared with Swift.
        vault.save("X", &auth).unwrap();
        repo.library.brands[0].profiles.insert(X, profile);
        repo.save(repo.library.brands.clone()).unwrap();
        let before = repo.library.brands[0].clone();
        let mut after = before.clone();
        after.generations.insert(X, Uuid::new_v4().to_string());
        after.profiles.insert(X, credentials("2", X).0);
        let key = after.key(X);
        write(
            &repo.change_path(),
            &Change {
                before: before.clone(),
                after: after.clone(),
                platform: X,
            },
        )
        .unwrap();
        vault.save(&key, &credentials("2", X).1).unwrap();

        if committed {
            repo.library.brands[0] = after.clone();
            repo.save(repo.library.brands.clone()).unwrap();
        }
        let mut reopened = isolated(dir.path());
        reopened.finish_change(&vault).unwrap();
        assert_eq!(vault.read("X").is_ok(), !committed);
        assert_eq!(vault.read(&key).is_ok(), committed);
        assert_eq!(
            reopened.library.brands[0],
            if committed { after } else { before }
        );
        assert!(!reopened.change_path().exists());
    }
}

#[test]
fn incomplete_import_uses_swift_for_missing_slots_only() {
    for saved_count in 1..4 {
        let dir = tempdir().unwrap();
        let mut brands: Vec<_> = (0..4).map(Brand::empty).collect();
        for (i, b) in brands.iter_mut().enumerate() {
            b.name = format!("Studio {i}");
            b.profiles.insert(X, credentials(&i.to_string(), X).0);
        }
        let main = Some(serde_json::to_vec(&brands).unwrap());
        brands[0].name = "Edited in Tauri".to_owned();
        for (i, brand) in brands.iter().take(saved_count).enumerate() {
            write(&dir.path().join(format!("brand-{i}.json")), brand).unwrap();
        }
        write(&dir.path().join("pending.json"), &vec!["pending.v1.local"]).unwrap();
        let selected = brands[3].id.clone();
        let repo = Repository::load(dir.path().into(), || {
            Ok(Legacy {
                main,
                active: Some(selected.clone()),
                pending: ["pending.v1.swift".to_string()].into(),
                ..Default::default()
            })
        })
        .unwrap();
        assert_eq!(repo.library.brands, brands);
        assert_eq!(repo.library.active, selected);
        assert!(repo.journal.contains("pending.v1.local"));
        assert!(repo.journal.contains("pending.v1.swift"));
        let reopened =
            Repository::load(dir.path().into(), || panic!("repeated migration")).unwrap();
        assert_eq!(reopened.library.brands, brands);
    }
}

#[tokio::test]
async fn missing_or_corrupt_history_recovers_then_blocks_until_explicit_review() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    let key = fingerprint(X, &repo.library.brands[0].profiles[&X], "Hello", &[], "");
    repo.journal
        .reserve(&repo.library.brands[0], &[(X, key.clone())].into(), "batch")
        .unwrap();
    repo.journal.dispatch(&key).unwrap();
    let primary = dir.path().join("pending.json");
    fs::rename(&primary, dir.path().join("saved")).unwrap();
    let mut recovered = isolated(dir.path());
    assert!(recovered.journal.contains(&key));
    assert!(recovered.journal.status().warning.is_some());
    let mut api = Api::new();
    api.mock = Some(Arc::new(|_| panic!("network call before user review")));
    let result = Batch {
        repo: &mut recovered,
        api: &api,
        vault: &vault,
    }
    .send(ORIGINAL, draft(), [X].into(), |_, _| {})
    .await
    .unwrap();
    assert_eq!(result.results[&X], Outcome::PriorUnknown);
    fs::write(&primary, b"broken").unwrap();
    fs::rename(
        dir.path().join("pending.backup.json"),
        dir.path().join("was-backup"),
    )
    .unwrap();
    let mut blocked = isolated(dir.path());
    assert!(blocked.journal.status().blocked);
    assert!(
        Batch {
            repo: &mut blocked,
            api: &api,
            vault: &vault
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .is_err()
    );
    assert_eq!(fs::read(&primary).unwrap(), b"broken");
    assert!(isolated(dir.path()).journal.status().blocked);
    blocked.journal.restore_after_review().unwrap();
    assert!(!isolated(dir.path()).journal.status().blocked);
}
#[tokio::test]
async fn confirmed_id_survives_local_failure_and_cannot_be_retried() {
    // RC-01 / RC-03 / RC-05 / HI-01. Only SQLite may have the provider ID.
    for both in [false, true] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
            .unwrap();
        let mut api = Api::new();
        let mut paths = vec![dir.path().join("pending.json")];
        if both {
            paths.push(dir.path().join("pending.backup.json"));
        }
        let broken = paths.clone();
        api.mock = Some(Arc::new(move |req| match req.url().path() {
            "/2/users/me" => Ok((
                200,
                json!({"data":{"id":"1","name":"Test","username":"Test"}}),
                None,
            )),
            "/2/tweets" => {
                for path in &broken {
                    fs::rename(path, path.with_extension("preflight")).unwrap();
                    fs::create_dir(path).unwrap();
                }
                Ok((201, json!({"data":{"id":"998877"}}), None))
            }
            _ => panic!(),
        }));
        let result = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .unwrap();
        let key = &result.keys[&X];
        assert_eq!(result.results[&X], Outcome::Sent("998877".into()));
        assert!(result.history.warning.is_some());
        assert!(repo.journal.review(ORIGINAL, key, false).is_err());
        assert!(repo.journal.preserve_confirmations(ORIGINAL).is_err());
        assert!(
            repo.journal
                .acknowledge(ORIGINAL, std::slice::from_ref(key))
                .is_err()
        );
        for path in &paths {
            fs::rename(path, path.with_extension("broken")).unwrap();
            fs::rename(path.with_extension("preflight"), path).unwrap();
        }
        drop(repo);
        let mut reopened = isolated(dir.path());
        assert!(reopened.journal.review(ORIGINAL, key, false).is_err());
        assert_eq!(
            reopened.journal.status().records[key].post_id.as_deref(),
            Some("998877")
        );
        // HI-05. The repaired receipt must outlive its history entry.
        posts::delete(dir.path(), ORIGINAL, result.post_id.as_ref().unwrap()).unwrap();
        drop(reopened);
        let mut reopened = isolated(dir.path());
        api.mock = Some(Arc::new(|_| panic!("attempted duplicate post")));
        let blocked = Batch {
            repo: &mut reopened,
            api: &api,
            vault: &vault,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .unwrap();
        assert!(blocked.post_id.is_none());
        assert_eq!(blocked.results[&X], Outcome::PriorSent("998877".into()));
        assert!(reopened.journal.review(ORIGINAL, key, false).is_err());
        reopened
            .journal
            .acknowledge(ORIGINAL, std::slice::from_ref(key))
            .unwrap();
        assert!(isolated(dir.path()).journal.status().records.is_empty());
    }
}
#[test]
fn pending_review_is_bound_to_its_brand_without_raw_draft_data() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 2);
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, Facebook, Some(credentials("1", Facebook)))
        .unwrap();
    let brand = &repo.library.brands[0];
    let key = fingerprint(
        Facebook,
        &brand.profiles[&Facebook],
        "Private draft",
        &[1, 2, 3],
        "",
    );
    // Legacy receipts predate SQLite and have no operation ID.
    repo.journal
        .reserve(brand, &[(Facebook, key.clone())].into(), "")
        .unwrap();
    repo.journal.dispatch(&key).unwrap();
    let mut reopened = isolated(dir.path());
    let key = repo.journal.ticket(&key);
    let other = &reopened.library.brands[1].id;
    assert!(reopened.journal.review(other, &key, false).is_err());
    assert!(
        reopened
            .journal
            .acknowledge(ORIGINAL, std::slice::from_ref(&key))
            .is_err()
    );
    let log = serde_json::to_string(&reopened.journal.status()).unwrap();
    assert!(!log.contains("Private draft") && !log.contains("private-Facebook"));
    reopened.journal.review(ORIGINAL, &key, false).unwrap();
    assert!(!isolated(dir.path()).journal.contains(&key));
}
#[tokio::test]
async fn duplicate_channel_is_quarantined_on_both_brands_until_owner_is_chosen() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 2);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    for b in &mut repo.library.brands[..2] {
        b.profiles.insert(X, credentials("42", X).0);
        vault.save(&b.key(X), &credentials("42", X).1).unwrap();
    }
    repo.save(repo.library.brands.clone()).unwrap();
    // Force a mix of a primary slot and an independently recovered slot.
    let mut slots = json!(repo.library.brands);
    slots[1] = Value::Null;
    write(&dir.path().join("brands.json"), &slots).unwrap();
    let mut recovered = isolated(dir.path());
    let mut api = Api::new();
    api.mock = Some(Arc::new(|_| {
        panic!("ownership checks must precede provider calls")
    }));
    for id in [ORIGINAL, second.as_str()] {
        assert!(recovered.library.conflicted(id, X));
        assert!(!recovered.library.conflicted(id, Facebook));
        let result = Batch {
            repo: &mut recovered,
            api: &api,
            vault: &vault,
        }
        .send(id, draft(), [X].into(), |_, _| {})
        .await;
        assert!(matches!(result,Err(message) if message.contains("more than one brand")));
    }
    recovered.connect(&vault, &second, X, None).unwrap();
    assert!(isolated(dir.path()).library.conflicts.is_empty());
    assert!(vault.read("X").is_ok());
}

#[test]
fn damaged_and_conflicting_legacy_slots_stay_quarantined_until_reset() {
    let dir = tempdir().unwrap();
    let mut slots = json!((0..4).map(Brand::empty).collect::<Vec<_>>());
    slots[2] = Value::Null;
    write(&dir.path().join("brands.json"), &slots).unwrap();
    write(&dir.path().join("brand-1.json"), &Brand::empty(1)).unwrap();
    fs::write(dir.path().join("brand-2.json"), b"broken").unwrap();
    for _ in 0..3 {
        let repo = isolated(dir.path());
        assert_eq!(repo.library.repair, [1, 2].into());
        assert!(repo.library.notice.is_some());
        assert_eq!(repo.library.active, "");
    }
    let files = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|f| f.file_name().to_string_lossy().starts_with("archive-"))
        .collect::<Vec<_>>();
    assert_eq!(files.len(), 3);
    assert!(
        files
            .iter()
            .any(|f| fs::read(f.path()).unwrap() == b"broken")
    );
    let mut repo = isolated(dir.path());
    let id = repo.library.brands[2].id.clone();
    repo.select(id.clone()).unwrap();
    assert!(repo.check_active(&id).is_err());
    repo.reset_slot(&id).unwrap();
    assert_eq!(isolated(dir.path()).library.repair, [1].into());
}
#[test]
fn invalid_selection_never_defaults_to_brand_one() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 4);
    repo.select(repo.library.brands[3].id.clone()).unwrap();
    let active = dir.path().join("active.json");
    fs::write(&active, b"broken").unwrap();
    assert!(isolated(dir.path()).library.active.is_empty());
    fs::remove_file(active).unwrap();
    assert!(isolated(dir.path()).check_active(ORIGINAL).is_err());
}
#[test]
fn snapshot_recovers_latest_generation_but_requires_explicit_choice_for_conflicts() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 4);
    let mirror = dir.path().join("brands.backup.json");
    let old = fs::read(&mirror).unwrap();
    repo.rename(["One", "Two", "Three", "Four"].map(String::from).to_vec())
        .unwrap();
    fs::write(&mirror, old).unwrap();
    assert_eq!(isolated(dir.path()).library.brands, repo.library.brands);
    let other = tempdir().unwrap();
    with_brands(other.path(), 4);
    fs::copy(other.path().join("brands.json"), &mirror).unwrap();
    assert!(Repository::isolated(dir.path().into()).is_err());
    catalog::restore(dir.path(), false).unwrap();
    let restored = isolated(dir.path());
    assert!(restored.library.active.is_empty());
    assert_eq!(restored.library.brands, repo.library.brands);
}
#[test]
fn interrupted_preparation_is_released_but_dispatch_is_bound_to_exact_attempt() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let brand = &mut repo.library.brands[0];
    for p in [X, Facebook] {
        brand.profiles.insert(p, credentials("42", p).0);
    }
    let archive = Archive::begin(
        dir.path(),
        brand,
        &draft(),
        None,
        &[X, Facebook].into(),
        &Attempt {
            batch: "batch1",
            retry: None,
        },
    )
    .unwrap();
    repo.journal
        .reserve(
            brand,
            &[(X, "a".into()), (Facebook, "b".into())].into(),
            "batch1",
        )
        .unwrap();
    archive.reserved(2).unwrap();
    repo.journal.dispatch("a").unwrap();
    let mut reopened = isolated(dir.path());
    let j = &mut reopened.journal;
    assert!(!j.contains("b"));
    let ticket = j.ticket("a");
    j.review(ORIGINAL, &ticket, false).unwrap();
    j.reserve(brand, &[(X, "a".into())].into(), "batch2")
        .unwrap();
    j.dispatch("a").unwrap();
    assert!(j.review(ORIGINAL, &ticket, false).is_err());
    assert!(j.review(ORIGINAL, "a", false).is_err());
    assert_ne!(j.ticket("a"), ticket);
}
#[test]
fn provider_contracts_reject_ambiguous_success_and_redact_errors() {
    use crate::api::Reply;
    for bytes in [b"null".as_slice(), b"{bad", br#"{"errors":[{}]}"#] {
        assert!(Reply::decode(200, bytes, None).is_err())
    }
    let empty = || Reply::decode(204, b"", None).unwrap();
    assert!(empty().uploaded().is_ok());
    assert!(empty().object().is_err());
    assert!(empty().created(X, false).is_err());
    for p in [X, Facebook, Instagram, LinkedIn] {
        let data = if p == X {
            br#"{"id":"bogus"}"#.as_slice()
        } else {
            br#"{"data":{"id":"bogus"}}"#
        };
        assert!(matches!(
            Reply::decode(201, data, None).unwrap().created(p, false),
            Err(Failure::Uncertain)
        ));
    }
    assert!(
        Reply::decode(200, b"", Some("li".into()))
            .unwrap()
            .created(LinkedIn, false)
            .is_err()
    );
    assert!(
        Reply::decode(201, b"", Some("urn:li:share:123".into()))
            .unwrap()
            .created(LinkedIn, false)
            .is_ok()
    );
    assert!(matches!(
        Reply::decode(400, br#"{"error":{"code":190}}"#, None),
        Err(Failure::Unauthorized)
    ));
    assert!(
        !Reply::decode(403, b"secret", None)
            .err()
            .unwrap()
            .to_string()
            .contains("secret")
    );
}
#[tokio::test]
async fn manual_and_saved_x_rotation_survive_rate_limit_and_reverify() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    let mut api = Api::new();
    let (profile, mut auth) = credentials("42", X);
    auth.refresh = Some("old".into());
    auth.client_id = Some("client".into());
    repo.connect(&vault, ORIGINAL, X, Some((profile, auth)))
        .unwrap();
    let key = repo.library.brands[0].key(X);
    api.mock = Some(Arc::new(|req| match req.url().path() {
        "/2/oauth2/token" => Ok((
            200,
            json!({"access_token":"renewed","refresh_token":"next"}),
            None,
        )),
        "/2/users/me" if req.headers()["authorization"] == "Bearer renewed" => {
            Ok((429, Value::Null, None))
        }
        "/2/users/me" => Ok((401, Value::Null, None)),
        _ => panic!("unexpected write"),
    }));
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let login = |retry| crate::Login {
        browser: false,
        client_id: "client".into(),
        token: "old".into(),
        refresh: "old".into(),
        organization: None,
        retry,
    };
    assert!(
        crate::verify_login(&api, &vault, X, login(false), "setup", rx.clone())
            .await
            .is_err()
    );
    assert_eq!(
        vault.read("setup").unwrap().refresh.as_deref(),
        Some("next")
    );
    assert!(
        Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .is_err()
    );
    assert_eq!(vault.read(&key).unwrap().refresh.as_deref(), Some("old"));
    let staged = format!("{key}/rotation");
    assert_eq!(
        vault.read(&staged).unwrap().identity.as_deref(),
        Some("account:42")
    );
    let verified = |id: &'static str| -> crate::api::Mock {
        Arc::new(move |req| {
            assert_eq!(req.headers()["authorization"], "Bearer renewed");
            match req.url().path() {
                "/2/users/me" => Ok((
                    200,
                    json!({"data":{"id":id,"name":"Verified","username":"test"}}),
                    None,
                )),
                "/2/tweets" if id == "42" => Ok((201, json!({"data":{"id":"123"}}), None)),
                _ => panic!("unexpected request"),
            }
        })
    };
    api.mock = Some(verified("99"));
    assert!(
        Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .is_err()
    );
    api.mock = Some(verified("42"));
    assert_eq!(
        crate::verify_login(&api, &vault, X, login(true), "setup", rx)
            .await
            .unwrap()
            .0
            .id,
        "42"
    );
    Batch {
        repo: &mut repo,
        api: &api,
        vault: &vault,
    }
    .send(ORIGINAL, draft(), [X].into(), |_, _| {})
    .await
    .unwrap();
    assert!(vault.optional(&staged).unwrap().is_none());
    assert_eq!(vault.read(&key).unwrap().refresh.as_deref(), Some("next"));
}
#[tokio::test(start_paused = true)]
async fn instagram_changed_media_cancel_deadline_and_terminal_states() {
    for state in [
        "changed",
        "cancel",
        "IN_PROGRESS",
        "ERROR",
        "EXPIRED",
        "PUBLISHED",
        "unexpected",
    ] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        repo.connect(
            &vault,
            ORIGINAL,
            Instagram,
            Some(credentials("42", Instagram)),
        )
        .unwrap();
        let mut api = Api::new();
        api.mock_image = Some(if state == "changed" {
            vec![0]
        } else {
            STANDARD.decode(photo().image.unwrap()).unwrap()
        });
        let (tx, rx) = tokio::sync::watch::channel(false);
        let start = tokio::time::Instant::now();
        api.mock = Some(Arc::new(move |req| {
            Ok((
                200,
                match req.url().path() {
                    "/v27.0/me" => json!({"user_id":42,"username":"test"}),
                    "/v27.0/42/media" if state != "changed" => json!({"id":"container"}),
                    "/v27.0/container" => {
                        assert!(start.elapsed().as_secs() < 300);
                        if state == "cancel" {
                            tx.send_replace(true);
                        }
                        json!({"status_code":if state=="cancel"{"IN_PROGRESS"}else{state}})
                    }
                    _ => panic!("unexpected final write"),
                },
                None,
            ))
        }));
        let result = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .run(
            ORIGINAL,
            photo(),
            [Instagram].into(),
            crate::posts::Attempt {
                batch: "batch",
                retry: None,
            },
            rx,
            |_, _| {},
        )
        .await;
        if state == "changed" {
            assert!(result.err().unwrap().contains("changed"));
            continue;
        }
        let outcome = &result.unwrap().results[&Instagram];
        if state == "PUBLISHED" {
            assert_eq!(*outcome, Outcome::Unknown)
        } else {
            assert!(matches!(outcome, Outcome::Failed(_)));
            assert!(repo.journal.status().records.is_empty());
        }
        if state == "IN_PROGRESS" {
            assert_eq!(start.elapsed().as_secs(), 300);
        }
    }
}
#[tokio::test]
async fn operation_reservation_allows_reads_and_rejects_stale_writers() {
    let dir = tempdir().unwrap();
    let app = crate::Desktop::new(dir.path().into(), true);
    let other = app.clone();
    let (started, ready) = tokio::sync::oneshot::channel();
    let job = tokio::spawn(async move {
        other
            .run("batch".into(), move |state, _, mut cancel| {
                started.send(()).unwrap();
                tokio::runtime::Handle::current()
                    .block_on(cancel.changed())
                    .unwrap();
                assert!(*cancel.borrow());
                state.repo.add_brand("Brand 2")
            })
            .await
    });
    ready.await.unwrap();
    assert_eq!(app.history_dir(ORIGINAL).unwrap(), dir.path());
    assert!(app.history_dir("other").is_err());
    assert!(app.change(|_| Ok(())).await.is_err());
    assert!(app.reconcile(ORIGINAL, "batch").unwrap().is_none());
    app.cancel("old");
    assert!(app.busy());
    app.cancel("batch");
    job.await.unwrap().unwrap();
    assert!(!app.busy());
    app.read(|repo| {
        assert!(crate::check_slot(repo, ORIGINAL, X, "").is_err());
        assert!(crate::check_slot(repo, &repo.library.active, X, "account:wrong").is_err());
        Ok(())
    })
    .unwrap();
}
// RC-03 / PB-01. Reconciliation retains only matching batch results and
// observes changes made to the journal since the original response.
#[tokio::test]
async fn reconciliation_uses_current_receipts_for_the_matching_batch_only() {
    let dir = tempdir().unwrap();
    let app = crate::Desktop::new(dir.path().into(), true);
    app.run("publish".into(), |state, _, _| {
        let report = crate::Report {
            post_id: Some("post".into()),
            keys: [(X, "sample".into())].into(),
            results: [(X, Outcome::Unknown)].into(),
            history: state.repo.journal.status(),
        };
        state.remember("publish".into(), ORIGINAL.into(), &report);
        Ok(())
    })
    .await
    .unwrap();
    app.change(|repo| repo.journal.review(ORIGINAL, "sample", true))
        .await
        .unwrap();
    let result = app.reconcile(ORIGINAL, "publish").unwrap().unwrap();
    assert_eq!(result.post_id.as_deref(), Some("post"));
    assert_eq!(result.keys[&X], "sample");
    assert_eq!(
        result.history.records["sample"].post_id.as_deref(),
        Some("Confirmed by you")
    );
    assert!(
        app.reconcile(ORIGINAL, "other")
            .unwrap()
            .unwrap()
            .results
            .is_empty()
    );
    assert!(app.reconcile("other", "publish").is_err());
}

#[tokio::test]
async fn damaged_startup_can_be_retried_without_using_system_preferences() {
    let dir = tempdir().unwrap();
    let repo = isolated(dir.path());
    let primary = dir.path().join("brands.json");
    let mirror = dir.path().join("brands.backup.json");
    let bytes = fs::read(&primary).unwrap();
    fs::write(&primary, "bad").unwrap();
    fs::write(&mirror, "bad").unwrap();
    let app = crate::Desktop::new(dir.path().into(), false);
    assert!(app.read(|_| Ok(())).is_err());
    assert!(app.change(|_| Ok(())).await.is_err());
    fs::write(mirror, bytes).unwrap();
    app.reopen(Some(true)).await.unwrap();
    let ready = app.read(|repo| Ok(repo.library.clone())).unwrap();
    assert_eq!(ready.brands, repo.library.brands);
    assert_eq!(ready.active, "");
    assert!(app.reopen(Some(false)).await.is_err());
}
#[cfg(target_os = "macos")]
#[test]
fn swift_credential_transfer_establishes_one_owner() {
    let dir = tempdir().unwrap();
    let vault = FakeVault::default();
    let mut repo = isolated(dir.path());
    let (profile, cred) = credentials("42", X);
    vault.save("X", &cred).unwrap();
    let mut brands = repo.library.brands.clone();
    brands[0].profiles.insert(X, profile);
    repo.save(brands).unwrap();
    let mut repo = isolated(dir.path());
    assert!(repo.library.shared[ORIGINAL].contains(&X));
    repo.transfer(&vault, ORIGINAL, X).unwrap();
    assert!(vault.optional("X").unwrap().is_none());
    let reopened = isolated(dir.path());
    assert!(reopened.library.shared.is_empty());
    assert_eq!(
        vault
            .read(&reopened.library.brands[0].key(X))
            .unwrap()
            .identity
            .as_deref(),
        Some("account:42")
    );
}

#[test]
fn fresh_library_can_grow_past_four_and_reopen_with_separate_accounts() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    assert_eq!(repo.library.brands.len(), 1);
    assert_eq!(repo.library.active, ORIGINAL);
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    let first = repo.library.brands[0].clone();
    repo.journal
        .reserve(&first, &[(X, "prior".into())].into(), "one")
        .unwrap();
    repo.journal.dispatch("prior").unwrap();
    repo.journal.complete("prior", Some("654".into()));
    for i in 2..=12 {
        repo.add_brand(&format!("  Shop {i}  ")).unwrap();
        let brand = repo.library.brands.last().unwrap();
        assert_eq!(brand.name, format!("Shop {i}"));
        assert_eq!(brand.id, repo.library.active);
        assert!(brand.profiles.is_empty() && brand.generations.is_empty());
    }
    let last = repo.library.active.clone();
    assert!(
        repo.connect(&vault, &last, X, Some(credentials("1", X)))
            .is_err()
    );
    repo.connect(&vault, &last, X, Some(credentials("12", X)))
        .unwrap();
    let mut names: Vec<_> = repo.library.brands.iter().map(|b| b.name.clone()).collect();
    names[11] = "Studio".into();
    repo.rename(names).unwrap();
    let reopened = isolated(dir.path());
    assert_eq!(reopened.library.brands.len(), 12);
    assert_eq!(reopened.library.brands[0], first);
    assert_eq!(reopened.library.active, last);
    assert_eq!(reopened.check_active(&last).unwrap().profiles[&X].id, "12");
    assert_eq!(reopened.library.brands[11].name, "Studio");
    assert_eq!(reopened.journal.record("prior").unwrap().brand, ORIGINAL);
    assert_eq!(
        reopened.journal.record("prior").unwrap().post_id.as_deref(),
        Some("654")
    );
}

#[test]
fn adding_to_four_brand_snapshot_recovers_from_outdated_mirror() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 4);
    let old = repo.library.brands.clone();
    let mirror = dir.path().join("brands.backup.json");
    let bytes = fs::read(&mirror).unwrap();
    repo.add_brand("Fifth").unwrap();
    fs::write(&mirror, bytes).unwrap();
    let recovered = isolated(dir.path());
    assert_eq!(recovered.library.brands[..4], old);
    assert_eq!(recovered.library.brands[4].name, "Fifth");
    assert_eq!(recovered.library.active, repo.library.active);
    fs::write(dir.path().join("brands.json"), b"damaged").unwrap();
    assert_eq!(
        isolated(dir.path()).library.brands,
        recovered.library.brands
    );
}

#[test]
fn rejected_add_or_stale_rename_leaves_existing_catalog_unchanged() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    for name in ["", "   ", " BRand 1 ", "bad\nname", &"x".repeat(41)] {
        assert!(repo.add_brand(name).is_err());
    }
    assert_eq!(repo.library.brands.len(), 1);
    repo.add_brand("North").unwrap();
    let before = repo.library.clone();
    assert!(repo.rename(vec!["Brand 1".into()]).is_err());
    let mirror = dir.path().join("brands.backup.json");
    fs::rename(&mirror, dir.path().join("old")).unwrap();
    fs::create_dir(&mirror).unwrap();
    assert!(repo.add_brand("Not saved").is_err());
    assert_eq!(repo.library.brands, before.brands);
    assert_eq!(repo.library.active, before.active);
}

#[test]
fn delete_requires_confirmation_for_current_revision_and_only_removes_owned_channels() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 3);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    repo.connect(&vault, &second, X, Some(credentials("second", X)))
        .unwrap();
    let keep = repo.library.brands[1].clone();
    let old = repo.library.revision;
    for platform in [X, Facebook, Instagram, LinkedIn] {
        repo.connect(
            &vault,
            ORIGINAL,
            platform,
            Some(credentials("first", platform)),
        )
        .unwrap();
    }
    let first = repo.library.brands[0].clone();
    let key = first.key(X);
    vault
        .save(&format!("{key}/rotation"), &credentials("first", X).1)
        .unwrap();
    vault
        .save(&format!("{key}/setup"), &credentials("first", X).1)
        .unwrap();
    let revision = repo.library.revision;
    assert!(
        repo.delete_brand(&vault, ORIGINAL, revision, false)
            .is_err()
    );
    assert!(repo.delete_brand(&vault, ORIGINAL, old, true).is_err());
    assert_eq!(vault.0.lock().unwrap().len(), 7);
    assert_eq!(repo.library.brands.len(), 3);
    repo.delete_brand(&vault, ORIGINAL, revision, true).unwrap();
    let repo = isolated(dir.path());
    assert_eq!(repo.library.brands.len(), 2);
    assert!(repo.library.active.is_empty());
    assert_eq!(keep, repo.library.brands[0]);
    assert_eq!(vault.0.lock().unwrap().len(), 1);
    assert!(vault.read(&keep.key(X)).is_ok());
    assert!(repo.retiring.is_empty());
    for path in ["brands.json", "brands.backup.json"] {
        let stored = fs::read_to_string(dir.path().join(path)).unwrap();
        assert!(!stored.contains(ORIGINAL));
    }
}
#[test]
fn delete_last_persists_empty_and_recreation_never_reuses_the_original_id() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    vault.save("X/setup", &credentials("1", X).1).unwrap();
    repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
        .unwrap();
    assert!(vault.0.lock().unwrap().is_empty());
    let mut reopened = Repository::load(dir.path().into(), || panic!("unexpected import")).unwrap();
    assert!(reopened.library.brands.is_empty());
    reopened.add_brand("Brand 1").unwrap();
    let current = isolated(dir.path());
    assert_ne!(current.library.active, ORIGINAL);
    assert!(current.library.brands[0].profiles.is_empty());
    assert_eq!(current.library.brands[0].id, current.library.active);
}
#[test]
fn deleting_an_inactive_brand_remaps_repairs_and_preserves_current_draft_owner() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 5);
    let id = repo.library.brands[1].id.clone();
    repo.library.repair = [1, 3, 4].into();
    repo.delete_brand(&FakeVault::default(), &id, repo.library.revision, true)
        .unwrap();
    let reopened = isolated(dir.path());
    assert_eq!(reopened.library.repair, [2, 3].into());
    assert_eq!(reopened.library.active, ORIGINAL);
}
#[test]
fn failed_deletion_commit_keeps_credentials_and_brand() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    let key = repo.library.brands[0].key(X);
    let mirror = dir.path().join("brands.backup.json");
    fs::rename(&mirror, dir.path().join("saved")).unwrap();
    fs::create_dir(&mirror).unwrap();
    assert!(
        repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
            .is_err()
    );
    assert!(vault.read(&key).is_ok());
    assert_eq!(repo.library.active, ORIGINAL);
    assert_eq!(repo.library.brands[0].key(X), key);
    assert!(repo.retiring.is_empty());
}
#[test]
fn interrupted_deletion_recovers_catalog_and_retries_only_retired_keys() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 3);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    repo.connect(&vault, &second, X, Some(credentials("old", X)))
        .unwrap();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("live", X)))
        .unwrap();
    let mirror = dir.path().join("brands.backup.json");
    let old = fs::read(&mirror).unwrap();
    let mut next = repo.library.brands.clone();
    let deleted = next.remove(1);
    let obsolete = deleted.key(X);
    repo.commit_catalog(next, BTreeSet::new(), vec![deleted])
        .unwrap();
    fs::write(mirror, old).unwrap();
    let mut recovered = isolated(dir.path());
    assert_eq!(recovered.library.brands.len(), 2);
    recovered.finish_deletion(&vault).unwrap();
    assert!(vault.read(&obsolete).is_err());
    assert!(vault.read(&repo.library.brands[0].key(X)).is_ok());
    assert!(isolated(dir.path()).retiring.is_empty());
}
#[tokio::test]
async fn receipt_after_deletion_prevents_reposting_on_a_reconnected_account() {
    let dir = tempdir().unwrap();
    let vault = FakeVault::default();
    let mut repo = isolated(dir.path());
    repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
        .unwrap();
    let brand = &repo.library.brands[0];
    let key = fingerprint(X, &brand.profiles[&X], "Hello", &[], "");
    let archive = Archive::begin(
        dir.path(),
        brand,
        &draft(),
        None,
        &[X].into(),
        &Attempt {
            batch: "batch",
            retry: None,
        },
    )
    .unwrap();
    repo.journal
        .reserve(brand, &[(X, key.clone())].into(), "batch")
        .unwrap();
    repo.journal.dispatch(&key).unwrap();
    repo.journal.complete(&key, Some("654".into()));
    archive.result(X, &Outcome::Sent("654".into())).unwrap();
    drop(archive);
    let old = repo.journal.ticket(&key);
    repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
        .unwrap();
    repo.add_brand("New owner").unwrap();
    let id = repo.library.active.clone();
    repo.connect(&vault, &id, X, Some(credentials("1", X)))
        .unwrap();
    let mut api = Api::new();
    api.mock = Some(Arc::new(|_| panic!("duplicate post")));
    let report = Batch {
        api: &api,
        repo: &mut repo,
        vault: &vault,
    }
    .send(&id, draft(), [X].into(), |_, _| {})
    .await
    .unwrap();
    assert_eq!(report.results[&X], Outcome::PriorSent("654".into()));
    assert_ne!(old, report.keys[&X]);
    repo.journal
        .acknowledge(&id, &[report.keys[&X].clone()])
        .unwrap();
}

struct Locked;
impl Vault for Locked {
    fn read(&self, _: &str) -> Result<Credential> {
        unreachable!()
    }
    fn optional(&self, _: &str) -> Result<Option<Credential>> {
        unreachable!()
    }
    fn save(&self, _: &str, _: &Credential) -> Result<()> {
        unreachable!()
    }
    fn remove(&self, _: &str) -> Result<()> {
        Err("Locked".into())
    }
}

#[test]
fn locked_vault_removals_are_retried_without_affecting_new_owners() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 2);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    for id in [ORIGINAL, second.as_str()] {
        repo.connect(&vault, id, X, Some(credentials("old", X)))
            .unwrap();
        repo.delete_brand(&Locked, id, repo.library.revision, true)
            .unwrap();
        assert!(repo.library.cleanup.is_some());
    }
    assert_eq!(vault.0.lock().unwrap().len(), 2);
    let mut recovered = isolated(dir.path());
    assert_eq!(recovered.retiring.len(), 2);
    recovered.add_brand("Brand 1").unwrap();
    let current = recovered.library.active.clone();
    recovered
        .connect(&vault, &current, X, Some(credentials("new", X)))
        .unwrap();
    recovered.finish_deletion(&vault).unwrap();
    let ready = isolated(dir.path());
    assert!(ready.retiring.is_empty());
    assert_eq!(vault.0.lock().unwrap().len(), 1);
    assert!(
        vault
            .read(&ready.check_active(&current).unwrap().key(X))
            .is_ok()
    );
}
#[tokio::test]
async fn retry_history_is_bound_to_failed_destinations_and_preserves_the_original() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    for p in [X, Facebook] {
        repo.connect(&vault, ORIGINAL, p, Some(credentials("42", p)))
            .unwrap()
    }
    let mut api = Api::new();
    api.mock = Some(Arc::new(|req| match req.url().path() {
        "/2/users/me" => Ok((
            200,
            json!({"data":{"id":"42","name":"Test","username":"Test"}}),
            None,
        )),
        "/2/tweets" => Ok((201, json!({"data":{"id":"123"}}), None)),
        "/v27.0/me" => Ok((
            200,
            json!({"id":"42","name":"Page","category":"Page"}),
            None,
        )),
        "/v27.0/42/feed" => Ok((403, json!({"error":{"message":"secret"}}), None)),
        _ => panic!("unexpected request"),
    }));
    let report = Batch {
        api: &api,
        vault: &vault,
        repo: &mut repo,
    }
    .send(ORIGINAL, draft(), [X, Facebook].into(), |_, _| {})
    .await
    .unwrap();
    let post = report.post_id.unwrap();
    assert!(matches!(report.results[&Facebook], Outcome::Failed(_)));
    let r = posts::detail(dir.path(), ORIGINAL, &post).unwrap();
    assert_eq!(
        r.channels[0].link.as_deref(),
        Some("https://x.com/i/web/status/123")
    );
    assert!(!r.channels[1].detail.as_ref().unwrap().contains("secret"));
    repo.journal
        .acknowledge(ORIGINAL, &[report.keys[&X].clone()])
        .unwrap();
    let mut repo = isolated(dir.path());
    let attempt = Attempt {
        batch: "new",
        retry: Some(&post),
    };
    let mut other = repo.library.brands[0].clone();
    other
        .profiles
        .insert(Facebook, credentials("other", Facebook).0);
    assert!(
        Archive::begin(
            dir.path(),
            &other,
            &draft(),
            None,
            &[Facebook].into(),
            &attempt
        )
        .is_err()
    );
    let brand = &repo.library.brands[0];
    assert!(Archive::begin(dir.path(), brand, &draft(), None, &[X].into(), &attempt).is_err());
    let mut changed = draft();
    changed.text = "New content".into();
    assert!(
        Archive::begin(
            dir.path(),
            brand,
            &changed,
            None,
            &[Facebook].into(),
            &attempt
        )
        .is_err()
    );
    api.mock = Some(Arc::new(|req| match req.url().path() {
        "/v27.0/me" => Ok((
            200,
            json!({"id":"42","name":"Page","category":"Page"}),
            None,
        )),
        "/v27.0/42/feed" => Ok((200, json!({"id":"42_456"}), None)),
        _ => panic!("retried a successful account"),
    }));
    let (_tx, rx) = tokio::sync::watch::channel(false);
    Batch {
        api: &api,
        vault: &vault,
        repo: &mut repo,
    }
    .run(ORIGINAL, draft(), [Facebook].into(), attempt, rx, |_, _| {})
    .await
    .unwrap();
    let page = posts::list(dir.path(), ORIGINAL, Filters::default()).unwrap();
    assert_eq!(page.posts.len(), 1);
    assert_eq!(page.posts[0].id, post);
    let channels = &page.posts[0].channels;
    assert!(channels.iter().all(|c| c.state == "sent"));
    assert_eq!(
        channels[1].link.as_deref(),
        Some("https://www.facebook.com/42/posts/456")
    );
    posts::delete(dir.path(), ORIGINAL, &post).unwrap();
    assert_eq!(repo.journal.status().records.len(), 1);
}
#[test]
fn local_history_pagination_search_brand_scope_and_deletion() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 2);
    let vault = FakeVault::default();
    let second = repo.library.brands[1].id.clone();
    for (id, user) in [(ORIGINAL, "a"), (&second, "b")] {
        for p in [X, Facebook] {
            repo.connect(&vault, id, p, Some(credentials(user, p)))
                .unwrap()
        }
    }
    for i in 0..23 {
        let brand = &repo.library.brands[usize::from(i == 22)];
        let batch = format!("batch{i}");
        let mut d = draft();
        d.text = if i == 0 {
            "Café 50% OFF".into()
        } else {
            format!("Entry {i}")
        };
        let archive = Archive::begin(
            dir.path(),
            brand,
            &d,
            None,
            &[X, Facebook].into(),
            &Attempt {
                batch: &batch,
                retry: None,
            },
        )
        .unwrap();
        archive.result(X, &Outcome::Sent("3".into())).unwrap();
        archive
            .result(Facebook, &Outcome::Failed("Error".into()))
            .unwrap();
    }
    let list = |filters| posts::list(dir.path(), ORIGINAL, filters).unwrap();
    let page = list(Filters::default());
    assert_eq!(page.posts.len(), 20);
    for (index, post) in page.posts.iter().enumerate() {
        assert_eq!(post.id, format!("batch{}", 21 - index));
        assert_eq!(post.channels.len(), 2);
    }
    assert!(page.more);
    assert_eq!(
        list(Filters {
            offset: 20,
            ..Default::default()
        })
        .posts
        .len(),
        2
    );
    assert!(
        list(Filters {
            platform: Some(X),
            status: Some("failed".into()),
            ..Default::default()
        })
        .posts
        .is_empty()
    );
    let found = list(Filters {
        query: "CAFÉ 50%".into(),
        platform: Some(Facebook),
        status: Some("failed".into()),
        ..Default::default()
    });
    assert_eq!(found.posts.len(), 1);
    // HI-02. A channel filter selects posts but must keep the other outcomes.
    assert_eq!(found.posts[0].channels.len(), 2);
    assert_eq!(found.posts[0].channels[0].state, "sent");
    assert!(
        list(Filters {
            until: Some(found.posts[0].created),
            ..Default::default()
        })
        .posts
        .is_empty()
    );
    assert!(
        list(Filters {
            from: Some(page.posts[0].created + 1),
            ..Default::default()
        })
        .posts
        .is_empty()
    );
    assert_eq!(
        posts::post_link(dir.path(), ORIGINAL, "batch0", X).unwrap(),
        "https://x.com/i/web/status/3"
    );
    assert!(posts::post_link(dir.path(), ORIGINAL, "batch0", Facebook).is_err());
    assert!(posts::post_link(dir.path(), &second, "batch0", X).is_err());
    assert!(posts::detail(dir.path(), &second, "batch0").is_err());
    assert!(posts::delete(dir.path(), &second, "batch0").is_err());
    repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
        .unwrap();
    assert!(list(Filters::default()).posts.is_empty());
    assert!(posts::detail(dir.path(), &second, "batch22").is_ok());
    let db = rusqlite::Connection::open(dir.path().join("posts.sqlite3")).unwrap();
    let n: i64 = db
        .query_row("SELECT count(*) FROM channels", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 2);
}
#[test]
fn interrupted_history_is_conservative_and_uses_confirmed_receipts() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let brand = &mut repo.library.brands[0];
    for p in [X, Facebook] {
        brand.profiles.insert(p, credentials("1", p).0);
    }
    let archive = Archive::begin(
        dir.path(),
        brand,
        &draft(),
        None,
        &[X, Facebook].into(),
        &Attempt {
            batch: "crash",
            retry: None,
        },
    )
    .unwrap();
    repo.journal
        .reserve(brand, &[(X, "a".into())].into(), "crash")
        .unwrap();
    // Simulate the old pending format with a missing Facebook receipt.
    archive.reserved(2).unwrap();
    repo.journal.dispatch("a").unwrap();
    repo.journal.complete("a", Some("42".into()));
    isolated(dir.path());
    let post = posts::detail(dir.path(), ORIGINAL, "crash").unwrap();
    assert_eq!(post.channels[0].state, "sent");
    assert_eq!(post.channels[1].state, "unknown");
}

// RC-01 / RC-03. An HTTP success alone cannot prove publication.
#[test]
fn only_recognized_post_identifiers_confirm_delivery() {
    use crate::api::Reply;
    let created = |p, id: &str, photo| {
        let body = match p {
            X => json!({"data":{"id":id}}),
            Facebook if photo => json!({"post_id":id,"id":"999"}),
            LinkedIn => Value::Null,
            _ => json!({"id":id}),
        };
        let bytes = if p == LinkedIn {
            vec![]
        } else {
            serde_json::to_vec(&body).unwrap()
        };
        Reply::decode(201, &bytes, Some(id.into()))
            .unwrap()
            .created(p, photo)
    };
    for (p, id, photo) in [
        (X, "1851908294289291415", false),
        (Facebook, "42_987654321", false),
        (Facebook, "42_987654321", true),
        (Facebook, "987654321", false),
        (Instagram, "17900000000000001", true),
        (LinkedIn, "urn:li:share:123", false),
        (LinkedIn, "urn:li:ugcPost:456", true),
        (LinkedIn, "urn:li:activity:789", false),
    ] {
        assert_eq!(created(p, id, photo).unwrap(), id);
        for bad in [
            "",
            ".",
            "0",
            " ",
            "bogus",
            "123abc",
            "42_",
            "_12",
            "1_2_3",
            "urn:li:share:",
            "urn:li:share:abc",
            "urn:li:person:123",
        ] {
            assert!(
                matches!(created(p, bad, photo), Err(Failure::Uncertain)),
                "{p:?} accepted {bad:?}"
            );
        }
    }
    for (p, id) in [
        (X, "1_2"),
        (Instagram, "1_2"),
        (LinkedIn, "123"),
        (Facebook, "urn:li:share:123"),
    ] {
        assert!(matches!(created(p, id, false), Err(Failure::Uncertain)));
    }
}

fn reserved_pair(path: &Path) -> (Repository, Archive) {
    let mut repo = isolated(path);
    let brand = &mut repo.library.brands[0];
    for p in [X, Facebook] {
        brand.profiles.insert(p, credentials("42", p).0);
    }
    let archive = Archive::begin(
        path,
        brand,
        &draft(),
        None,
        &[X, Facebook].into(),
        &Attempt {
            batch: "original",
            retry: None,
        },
    )
    .unwrap();
    repo.journal
        .reserve(
            brand,
            &[(X, "x".into()), (Facebook, "fb".into())].into(),
            "original",
        )
        .unwrap();
    archive.reserved(2).unwrap();
    repo.journal.dispatch("x").unwrap();
    (repo, archive)
}

fn block_history_updates(path: &Path) -> rusqlite::Connection {
    let db = rusqlite::Connection::open(path.join("posts.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER reject_update BEFORE UPDATE ON channels BEGIN SELECT RAISE(FAIL,'simulated'); END;").unwrap();
    db
}

// NF-03 / RC-02. Only a positive preparation marker authorizes retry.
#[test]
fn restart_distinguishes_reserved_from_dispatched_even_after_storage_failure() {
    for locked in [false, true] {
        let dir = tempdir().unwrap();
        let path = dir.path();
        drop(reserved_pair(path));
        if locked {
            let db = block_history_updates(path);
            drop(isolated(path));
            db.execute_batch("DROP TRIGGER reject_update").unwrap();
        }
        for _ in 0..2 {
            let repo = isolated(path);
            let status = repo.journal.status();
            assert_eq!(status.records.len(), 1);
            assert_eq!(status.records.values().next().unwrap().platform, X);
            let post = posts::detail(path, ORIGINAL, "original").unwrap();
            assert_eq!(post.channels[0].state, "unknown");
            assert_eq!(post.channels[1].state, "failed");
        }
    }
}

// RC-01 / RC-03 / HI-01 / HI-04. Both receipts must survive a failed
// history write, even when the user closes the results screen.
#[test]
fn confirmed_and_reviewed_outcomes_survive_history_write_failure() {
    for found in [false, true] {
        let dir = tempdir().unwrap();
        let path = dir.path();
        let (mut repo, archive) = reserved_pair(path);
        let journal = &mut repo.journal;
        journal.dispatch("fb").unwrap();
        archive.result(Facebook, &Outcome::Unknown).unwrap();
        let db = block_history_updates(path);
        journal.complete("x", Some("123".into()));
        assert!(archive.result(X, &Outcome::Sent("123".into())).is_err());
        journal
            .review(ORIGINAL, &journal.ticket("fb"), found)
            .unwrap();
        assert!(journal.status().warning.is_some());
        assert!(
            journal
                .acknowledge(ORIGINAL, &[journal.ticket("x")])
                .is_err()
        );
        assert_eq!(journal.record("x").unwrap().post_id.as_deref(), Some("123"));
        drop(archive);
        drop(repo);
        drop(isolated(path));
        db.execute_batch("DROP TRIGGER reject_update").unwrap();
        for _ in 0..2 {
            let mut reopened = isolated(path);
            let post = posts::detail(path, ORIGINAL, "original").unwrap();
            assert_eq!(post.channels[0].state, "sent");
            assert_eq!(post.channels[0].detail.as_deref(), Some("123"));
            assert_eq!(
                post.channels[1].state,
                if found { "sent" } else { "failed" }
            );
            let j = &mut reopened.journal;
            let keys = j.status().records.keys().cloned().collect::<Vec<_>>();
            if !keys.is_empty() {
                j.acknowledge(ORIGINAL, &keys).unwrap();
            }
        }
    }
}

// NF-03 / RC-02. No provider request can leave during credential checks.
#[test]
fn interruption_during_preflight_is_retryable_on_the_original_account() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("42", X)))
        .unwrap();
    Archive::begin(
        dir.path(),
        &repo.library.brands[0],
        &draft(),
        None,
        &[X].into(),
        &Attempt {
            batch: "check",
            retry: None,
        },
    )
    .unwrap();
    drop(repo);
    let repo = isolated(dir.path());
    let before = posts::detail(dir.path(), ORIGINAL, "check").unwrap();
    assert_eq!(before.channels[0].state, "failed");
    assert!(repo.journal.status().records.is_empty());
    let archive = Archive::begin(
        dir.path(),
        &repo.library.brands[0],
        &draft(),
        None,
        &[X].into(),
        &Attempt {
            batch: "retry",
            retry: Some("check"),
        },
    )
    .unwrap();
    assert_eq!(archive.post, "check");
}

// PRD section 6. A history retry and a delivery review share one original
// post, including when SQLite was unavailable at the moment of review.
#[tokio::test(start_paused = true)]
async fn four_channel_restart_and_review_keep_exact_request_counts() {
    for found in [true, false] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        let targets = [X, Facebook, Instagram, LinkedIn];
        for p in targets {
            repo.connect(&vault, ORIGINAL, p, Some(credentials("42", p)))
                .unwrap();
        }
        let mut api = photo_api();
        let success = api.mock.take().unwrap();
        let counts = Arc::new(Mutex::new(BTreeMap::new()));
        let calls = counts.clone();
        api.mock = Some(Arc::new(move |req| {
            let p = match req.url().path() {
                "/2/tweets" => X,
                "/v27.0/42/photos" => Facebook,
                "/v27.0/42/media_publish" => Instagram,
                "/rest/posts" => LinkedIn,
                _ => return success(req),
            };
            let mut totals = calls.lock().unwrap();
            let count = totals.entry(p).or_insert(0);
            *count += 1;
            match (p, *count) {
                (Facebook, 1) => Ok((403, json!({}), None)),
                (Instagram, 1) => Err(Failure::Other("response lost".into())),
                _ => success(req),
            }
        }));
        let invitation = || Draft {
            text: "Open house".into(),
            ..photo()
        };
        let report = Batch {
            repo: &mut repo,
            vault: &vault,
            api: &api,
        }
        .send(ORIGINAL, invitation(), targets.into(), |_, _| {})
        .await
        .unwrap();
        assert_eq!(report.results[&Instagram], Outcome::Unknown);
        assert!(matches!(report.results[&Facebook], Outcome::Failed(_)));
        let post = report.post_id.unwrap();
        drop(repo);
        let mut repo = isolated(dir.path());
        for p in [Facebook, Instagram] {
            if p == Instagram {
                let db = block_history_updates(dir.path());
                repo.journal
                    .review(ORIGINAL, &report.keys[&Instagram], found)
                    .unwrap();
                assert!(repo.journal.status().warning.is_some());
                db.execute_batch("DROP TRIGGER reject_update").unwrap();
                assert_eq!(
                    *counts.lock().unwrap(),
                    [(X, 1), (Facebook, 2), (Instagram, 1), (LinkedIn, 1)].into()
                );
                if found {
                    break;
                }
            }
            let (_tx, rx) = tokio::sync::watch::channel(false);
            Batch {
                api: &api,
                repo: &mut repo,
                vault: &vault,
            }
            .run(
                ORIGINAL,
                invitation(),
                [p].into(),
                Attempt {
                    batch: p.name(),
                    retry: Some(&post),
                },
                rx,
                |_, _| {},
            )
            .await
            .unwrap();
        }
        drop(repo);
        let _reopened = isolated(dir.path());
        let page = posts::list(dir.path(), ORIGINAL, Filters::default()).unwrap();
        assert_eq!(page.posts.len(), 1);
        assert_eq!(page.posts[0].id, post);
        assert_eq!(page.posts[0].channels.len(), 4);
        assert!(page.posts[0].channels.iter().all(|c| c.state == "sent"));
        assert_eq!(
            *counts.lock().unwrap(),
            [
                (X, 1),
                (Facebook, 2),
                (Instagram, if found { 1 } else { 2 }),
                (LinkedIn, 1)
            ]
            .into()
        );
    }
}

// RC-01 / HI-05. A missing database can return. A deleted entry stays deleted.
#[test]
fn missing_history_file_defers_cleanup_without_recreating_deleted_posts() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let (mut repo, archive) = reserved_pair(path);
    drop(archive);
    let j = &mut repo.journal;
    j.complete("x", Some("456".into()));
    let ticket = j.ticket("x");
    let file = path.join("posts.sqlite3");
    let backup = path.join("offline");
    fs::rename(&file, &backup).unwrap();
    assert!(
        j.acknowledge(ORIGINAL, std::slice::from_ref(&ticket))
            .is_err()
    );
    drop(repo);
    let mut repo = isolated(path);
    assert!(repo.journal.contains("x"));
    fs::rename(&backup, &file).unwrap();
    posts::delete(path, ORIGINAL, "original").unwrap();
    repo.journal.acknowledge(ORIGINAL, &[ticket]).unwrap();
    drop(repo);
    let _repo = isolated(path);
    assert!(
        posts::list(path, ORIGINAL, Filters::default())
            .unwrap()
            .posts
            .is_empty()
    );
}

// RC-04 / RC-05. Moving a connection doesn't move the old receipt.
#[tokio::test]
async fn moved_account_shows_owner_and_result_without_granting_control() {
    for sent in [true, false] {
        let dir = tempdir().unwrap();
        let vault = FakeVault::default();
        let mut repo = with_brands(dir.path(), 2);
        let second = repo.library.brands[1].id.clone();
        repo.connect(&vault, ORIGINAL, X, Some(credentials("42", X)))
            .unwrap();
        let mut api = Api::new();
        api.mock = Some(Arc::new(move |req| match req.url().path() {
            "/2/users/me" => Ok((
                200,
                json!({"data":{"id":"42","name":"Test","username":"Test"}}),
                None,
            )),
            "/2/tweets" if sent => Ok((201, json!({"data":{"id":"12345"}}), None)),
            "/2/tweets" => Err(Failure::Uncertain),
            _ => panic!("unexpected provider call"),
        }));
        let original = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .unwrap();
        let key = &original.keys[&X];
        repo.connect(&vault, ORIGINAL, X, None).unwrap();
        repo.select(second.clone()).unwrap();
        for p in [X, LinkedIn] {
            repo.connect(&vault, &second, p, Some(credentials("42", p)))
                .unwrap();
        }
        drop(repo);
        let mut repo = isolated(dir.path());
        api.mock = Some(Arc::new(|_| panic!("held selection contacted a provider")));
        let result = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .send(&second, draft(), [X, LinkedIn].into(), |_, _| {})
        .await
        .unwrap();
        let state = if sent {
            "matchedSent"
        } else {
            "matchedUnknown"
        };
        assert_eq!(
            serde_json::to_value(&result.results[&X]).unwrap(),
            json!({"state":state,"detail":"Brand 1"})
        );
        assert_eq!(result.results[&LinkedIn], Outcome::Held);
        assert!(result.keys.is_empty());
        assert!(
            posts::list(dir.path(), &second, Filters::default())
                .unwrap()
                .posts
                .is_empty()
        );
        assert!(repo.journal.review(&second, key, false).is_err());
        assert!(
            repo.journal
                .acknowledge(&second, std::slice::from_ref(key))
                .is_err()
        );
        repo.select(ORIGINAL.into()).unwrap();
        if !sent {
            repo.journal.review(ORIGINAL, key, true).unwrap();
        }
        repo.journal
            .acknowledge(ORIGINAL, std::slice::from_ref(key))
            .unwrap();
    }
}

// CO-05 / PB-03. A private JPEG must stop the entire batch, including previews.
#[tokio::test]
async fn private_instagram_photo_stops_all_channels() {
    let dir = tempdir().unwrap();
    let vault = FakeVault::default();
    let mut repo = isolated(dir.path());
    let targets = [X, Facebook, Instagram, LinkedIn];
    for p in targets {
        repo.connect(&vault, ORIGINAL, p, Some(credentials("42", p)))
            .unwrap();
    }
    let mut api = photo_api();
    api.mock = Some(Arc::new(|_| {
        panic!("non-public image contacted a provider")
    }));
    for host in ["localhost", "192.168.2.1", "[::1]", "nas.local"] {
        let mut post = photo();
        let url = format!("https://{host}/photo.jpg");
        assert!(
            api.fetch(url.clone(), true)
                .await
                .unwrap_err()
                .contains("public")
        );
        post.remote = Some(url);
        let err = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .send(ORIGINAL, post, targets.into(), |_, _| {})
        .await
        .err()
        .unwrap();
        assert!(err.contains("Instagram"));
    }
    assert!(repo.journal.status().records.is_empty());
    assert!(
        posts::list(dir.path(), ORIGINAL, Filters::default())
            .unwrap()
            .posts
            .is_empty()
    );
}

// AC-05 / NF-04. Confine the reconnect message to rejected renewal.
#[tokio::test]
async fn x_renewal_reports_safe_specific_actions() {
    for (status, expected) in [
        (400, "Reconnect X in Manage channels"),
        (401, "Reconnect X in Manage channels"),
        (429, "Rate limited"),
        (503, "try again later"),
    ] {
        let dir = tempdir().unwrap();
        let vault = FakeVault::default();
        let mut repo = isolated(dir.path());
        let (profile, mut auth) = credentials("42", X);
        auth.client_id = Some("client".into());
        auth.refresh = Some("private-refresh".into());
        auth.expires = Some(0.);
        repo.connect(&vault, ORIGINAL, X, Some((profile, auth)))
            .unwrap();
        let mut api = Api::new();
        api.mock = Some(Arc::new(move |req| {
            assert_eq!(req.url().path(), "/2/oauth2/token");
            Ok((
                status,
                json!({"error":"invalid_grant","error_description":"private-refresh"}),
                None,
            ))
        }));
        let err = Batch {
            repo: &mut repo,
            api: &api,
            vault: &vault,
        }
        .send(ORIGINAL, draft(), [X].into(), |_, _| {})
        .await
        .err()
        .unwrap();
        assert!(err.contains(expected), "{err}");
        assert!(!err.contains("private-refresh"));
        assert!(repo.journal.status().records.is_empty());
        let saved = posts::list(dir.path(), ORIGINAL, Filters::default()).unwrap();
        assert_eq!(
            saved.posts[0].channels[0].detail.as_deref(),
            Some(err.as_str())
        );
    }
}

// NF-02 / BR-03. Fail writes on either side of the restore boundary.
#[test]
fn restore_never_commits_a_snapshot_with_the_old_selection() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    let path = dir.path();
    with_brands(path, 3);
    with_brands(other.path(), 3);
    let primary = path.join("brands.json");
    let mirror = path.join("brands.backup.json");
    let active = path.join("active.json");
    fs::copy(other.path().join("brands.json"), &mirror).unwrap();
    let old = fs::read(&primary).unwrap();
    let trusted = fs::read(&mirror).unwrap();
    assert_ne!(old, trusted);
    fs::rename(&active, path.join("prior")).unwrap();
    fs::create_dir(&active).unwrap();
    assert!(catalog::restore(path, true).is_err());
    assert_eq!(fs::read(&primary).unwrap(), old);
    assert_eq!(fs::read(&mirror).unwrap(), trusted);
    fs::remove_dir(&active).unwrap();
    fs::rename(path.join("prior"), &active).unwrap();
    fs::rename(&primary, path.join("original")).unwrap();
    fs::create_dir(&primary).unwrap();
    assert!(catalog::restore(path, true).is_err());
    assert_eq!(fs::read(&active).unwrap(), br#""""#);
    fs::remove_dir(&primary).unwrap();
    fs::rename(path.join("original"), &primary).unwrap();
    assert!(Repository::isolated(path.into()).is_err());
    catalog::restore(path, true).unwrap();
    assert!(isolated(path).library.active.is_empty());
}

// BR-02. Both dialogs delegate trimmed Unicode length to the same validator.
#[test]
fn brand_names_accept_forty_unicode_characters_and_reject_forty_one() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let forty = "🌿".repeat(40);
    repo.add_brand(&format!("  {forty} ")).unwrap();
    assert_eq!(repo.library.brands[1].name, forty);
    assert!(repo.rename(vec!["New".into(), "🌿".repeat(41)]).is_err());
    assert_eq!(isolated(dir.path()).library.brands[1].name, forty);
}

// BR-06 / BR-07 / AC-06. Simulate a crash before the setup token is removed.
#[test]
fn interrupted_first_x_connection_retires_only_the_committed_setup_slot() {
    for committed in [false, true] {
        let dir = tempdir().unwrap();
        let mut repo = with_brands(dir.path(), 2);
        let vault = FakeVault::default();
        let second = repo.library.brands[1].id.clone();
        repo.connect(&vault, &second, X, Some(credentials("2", X)))
            .unwrap();
        let other = repo.library.brands[1].key(X);
        let before = repo.library.brands[0].clone();
        let mut after = before.clone();
        let (profile, auth) = credentials("1", X);
        after.profiles.insert(X, profile);
        after.generations.insert(X, Uuid::new_v4().to_string());
        vault.save("X/setup", &auth).unwrap();
        vault.save(&after.key(X), &auth).unwrap();
        write(
            &repo.change_path(),
            &Change {
                before,
                after: after.clone(),
                platform: X,
            },
        )
        .unwrap();
        if committed {
            repo.library.brands[0] = after.clone();
            repo.save(repo.library.brands.clone()).unwrap();
        }
        drop(repo);
        let mut repo = isolated(dir.path());
        assert!(repo.finish_change(&Locked).is_err());
        assert!(repo.change_path().exists());
        let mut repo = isolated(dir.path());
        repo.finish_change(&vault).unwrap();
        assert_eq!(vault.read("X/setup").is_ok(), !committed);
        assert_eq!(vault.read(&after.key(X)).is_ok(), committed);
        repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
            .unwrap();
        assert!(vault.read(&other).is_ok());
        assert_eq!(vault.0.lock().unwrap().len(), 1);
    }
}

// BR-06 / AC-06. Older versions could erase the change record first.
#[test]
fn removal_also_clears_orphaned_first_x_setup_from_older_versions() {
    for disconnect in [false, true] {
        let dir = tempdir().unwrap();
        let mut repo = isolated(dir.path());
        let vault = FakeVault::default();
        repo.connect(&vault, ORIGINAL, X, Some(credentials("1", X)))
            .unwrap();
        vault.save("X/setup", &credentials("1", X).1).unwrap();
        if disconnect {
            repo.connect(&vault, ORIGINAL, X, None).unwrap();
        } else {
            repo.delete_brand(&vault, ORIGINAL, repo.library.revision, true)
                .unwrap();
        }
        assert!(vault.0.lock().unwrap().is_empty());
    }
}

// RC-01 / RC-03 / NF-03. Validate a copy before using its revision for repair.
#[test]
fn malformed_confirmation_cannot_supersede_a_good_copy_or_confirm_history() {
    for both in [false, true] {
        let dir = tempdir().unwrap();
        let path = dir.path();
        let (mut repo, archive) = reserved_pair(path);
        repo.journal.dispatch("fb").unwrap();
        repo.journal
            .review(ORIGINAL, &repo.journal.ticket("fb"), true)
            .unwrap();
        drop((repo, archive));
        let file = path.join("pending.json");
        let mut damaged: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        damaged["records"]["x"]["postId"] = json!(".");
        damaged["revision"] = json!(damaged["revision"].as_u64().unwrap() + 1);
        write(&file, &damaged).unwrap();
        if both {
            // Simulate an older app already replaying this invalid ID.
            let db = rusqlite::Connection::open(path.join("posts.sqlite3")).unwrap();
            db.execute(
                "UPDATE channels SET status='sent', detail='.' WHERE platform='X'",
                [],
            )
            .unwrap();
            write(&path.join("pending.backup.json"), &damaged).unwrap();
        }
        let repo = isolated(path);
        assert_eq!(repo.journal.status().blocked, both);
        if !both {
            assert!(repo.journal.record("x").unwrap().post_id.is_none());
            assert_eq!(
                repo.journal.record("fb").unwrap().post_id.as_deref(),
                Some("Confirmed by you")
            );
            assert_eq!(
                fs::read(&file).unwrap(),
                fs::read(path.join("pending.backup.json")).unwrap()
            );
        }
        let post = posts::detail(path, ORIGINAL, "original").unwrap();
        assert_ne!(post.channels[0].state, "sent");
    }
}

// RC-03. A missing decision must recheck history if it was offline at startup.
#[test]
fn review_rechecks_a_returning_history_database() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let (repo, archive) = reserved_pair(path);
    archive.result(X, &Outcome::Sent("123".into())).unwrap();
    drop((repo, archive));
    let file = path.join("posts.sqlite3");
    let backup = path.join("offline");
    fs::rename(&file, &backup).unwrap();
    let mut repo = isolated(path);
    let journal = &mut repo.journal;
    let key = journal.ticket("x");
    // HI-01 / RC-03. Browsing history must not replace an offline database.
    assert!(
        posts::list(path, ORIGINAL, Filters::default())
            .unwrap()
            .posts
            .is_empty()
    );
    assert!(posts::detail(path, ORIGINAL, "original").is_err());
    assert!(posts::delete(path, ORIGINAL, "original").is_err());
    assert!(journal.prepare_archive().is_err());
    assert!(!file.exists());
    assert!(journal.review(ORIGINAL, &key, false).is_err());
    fs::rename(backup, file).unwrap();
    assert!(journal.review(ORIGINAL, &key, false).is_err());
    assert_eq!(journal.record("x").unwrap().post_id.as_deref(), Some("123"));
}

// RC-01 / RC-03. Never import another attempt's confirmation, even when
// the account display name or a provider's post ID happens to match.
#[test]
fn restoration_matches_the_operation_brand_platform_and_account() {
    for change in [
        "UPDATE channels SET batch='other' WHERE platform='X'",
        "UPDATE posts SET brand='other'",
        "UPDATE channels SET platform='Instagram' WHERE platform='X'",
        "UPDATE channels SET identity='account:99' WHERE platform='X'",
        "UPDATE channels SET detail='.' WHERE platform='X'",
    ] {
        let dir = tempdir().unwrap();
        let path = dir.path();
        let (repo, archive) = reserved_pair(path);
        archive.result(X, &Outcome::Sent("123".into())).unwrap();
        drop((repo, archive));
        let db = rusqlite::Connection::open(path.join("posts.sqlite3")).unwrap();
        db.execute(change, []).unwrap();
        let reopened = isolated(path);
        assert!(reopened.journal.record("x").unwrap().post_id.is_none());
    }
}

// RC-03 / HI-01. A malformed confirmation previously copied into SQLite
// must not suppress a later valid review or remain in the Published filter.
#[test]
fn previously_replayed_invalid_id_is_uncertain_until_reviewed() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let (repo, archive) = reserved_pair(path);
    archive.result(X, &Outcome::Sent(".".into())).unwrap();
    drop((repo, archive));
    let mut reopened = isolated(path);
    let filter = Filters {
        platform: Some(X),
        status: Some("unknown".into()),
        ..Default::default()
    };
    assert_eq!(posts::list(path, ORIGINAL, filter).unwrap().posts.len(), 1);
    let key = reopened.journal.ticket("x");
    reopened.journal.review(ORIGINAL, &key, true).unwrap();
    let post = posts::detail(path, ORIGINAL, "original").unwrap();
    assert_eq!(post.channels[0].detail.as_deref(), Some("Confirmed by you"));
}

// NF-03 / NF-04 / RC-03 / HI-01. Loss of both copies erases preparation
// evidence. Only the preflight that never reserved can be retried directly.
#[test]
fn resume_rebuilds_reviewable_receipts_before_unblocking() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let (repo, archive) = reserved_pair(path);
    let brand = &repo.library.brands[0];
    let x = fingerprint(X, &brand.profiles[&X], "Hello", &[], "");
    let fb = fingerprint(Facebook, &brand.profiles[&Facebook], "Hello", &[], "");
    drop(
        Archive::begin(
            path,
            brand,
            &draft(),
            None,
            &[X].into(),
            &Attempt {
                batch: "checking",
                retry: None,
            },
        )
        .unwrap(),
    );
    drop((repo, archive));
    for name in ["pending.json", "pending.backup.json"] {
        fs::write(path.join(name), b"damaged").unwrap();
    }
    let mut repo = isolated(path);
    let journal = &mut repo.journal;
    assert!(journal.status().blocked);
    let db = block_history_updates(path);
    assert!(journal.restore_after_review().is_err());
    assert!(journal.status().blocked);
    assert!(isolated(path).journal.status().blocked);
    db.execute_batch("DROP TRIGGER reject_update").unwrap();
    journal.restore_after_review().unwrap();
    assert!(!journal.status().blocked);
    let ticket = journal.ticket(&x);
    for j in [journal.clone(), isolated(path).journal] {
        assert_eq!(j.ticket(&x), ticket);
        assert_eq!(j.status().records.len(), 2);
        for key in [&x, &fb] {
            let receipt = j.record(key).unwrap();
            assert_eq!(receipt.batch_id, "original");
            assert!(receipt.post_id.is_none() && !receipt.preparing);
        }
        assert!(
            posts::detail(path, ORIGINAL, "original")
                .unwrap()
                .channels
                .iter()
                .all(|c| c.state == "unknown")
        );
        assert_eq!(
            posts::detail(path, ORIGINAL, "checking").unwrap().channels[0].state,
            "failed"
        );
    }
    assert!(
        !fs::read_to_string(path.join("pending.json"))
            .unwrap()
            .contains("Hello")
    );
    let mut reopened = isolated(path);
    reopened.journal.review(ORIGINAL, &ticket, true).unwrap();
    reopened
        .journal
        .review(ORIGINAL, &reopened.journal.ticket(&fb), false)
        .unwrap();
    let final_repo = isolated(path);
    assert!(final_repo.journal.contains(&x));
    assert!(!final_repo.journal.contains(&fb));
    let post = posts::detail(path, ORIGINAL, "original").unwrap();
    assert_eq!(post.channels[0].state, "sent");
    assert_eq!(post.channels[1].state, "failed");
}

// RC-03 / RC-05. Recover previously orphaned attempts with the original
// media fingerprint, including Instagram's URL, without logging the content.
#[test]
fn orphaned_media_attempts_hold_the_exact_original_destinations() {
    let dir = tempdir().unwrap();
    let path = dir.path();
    let mut repo = isolated(path);
    let brand = &mut repo.library.brands[0];
    let draft = photo();
    for p in [X, Instagram] {
        brand.profiles.insert(p, credentials("77", p).0);
    }
    let image = draft.photo().unwrap().unwrap();
    let archive = Archive::begin(
        path,
        brand,
        &draft,
        Some(&image),
        &[X, Instagram].into(),
        &Attempt {
            batch: "orphan",
            retry: None,
        },
    )
    .unwrap();
    archive.reserved(2).unwrap();
    drop(archive);
    let reopened = isolated(path);
    for p in [X, Instagram] {
        let key = fingerprint(
            p,
            &brand.profiles[&p],
            &draft.text,
            &image.bytes,
            draft.remote.as_deref().unwrap(),
        );
        assert_eq!(reopened.journal.record(&key).unwrap().batch_id, "orphan");
    }
    let json = fs::read_to_string(path.join("pending.json")).unwrap();
    assert!(!json.contains("Hello") && !json.contains("example.com"));
}

// BR-02. Reject embedded line breaks on both paths without partially
// committing another rename or changing the selected brand.
#[test]
fn single_line_brand_names_reject_unicode_separators() {
    let dir = tempdir().unwrap();
    let mut repo = with_brands(dir.path(), 2);
    let before = repo.library.clone();
    for sep in ['\u{2028}', '\u{2029}', '\u{85}', '\n', '\r', '\t'] {
        let invalid = format!("Rose{sep}Studio");
        assert!(repo.add_brand(&invalid).is_err(), "{sep:?}");
        assert!(repo.rename(vec!["New".into(), invalid]).is_err(), "{sep:?}");
    }
    let saved = isolated(dir.path()).library;
    assert_eq!(saved.brands, before.brands);
    assert_eq!(saved.active, before.active);
    assert_eq!(saved.revision, before.revision);
}

// BR-02. Apply full Unicode case folding to the comparison key only.
#[test]
fn brand_names_match_case_variants_without_rewriting_display_names() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    for (display, variant) in [
        ("ΣΟΣ", "σοσ"),
        ("ΣΟΣ", "σος"),
        ("Straße", "STRASSE"),
        ("Studio", "studio"),
    ] {
        repo.rename(vec![display.into()]).unwrap();
        assert!(
            repo.add_brand(&format!(" {variant} ")).is_err(),
            "{variant}"
        );
    }
    repo.add_brand("Other").unwrap();
    for (display, variant) in [("ΣΟΣ", "σοσ"), ("σος", "ΣΟΣ"), ("Straße", "STRASSE")] {
        assert!(repo.rename(vec![display.into(), variant.into()]).is_err());
    }
    let forty = "ß".repeat(40);
    repo.rename(vec![" Straße ".into(), forty.clone()]).unwrap();
    let mut reopened = isolated(dir.path());
    assert_eq!(reopened.library.brands[0].name, "Straße");
    assert_eq!(reopened.library.brands[1].name, forty);
    assert!(reopened.add_brand("strasse").is_err());
    assert!(reopened.add_brand("Stråße").is_ok());
}

// CO-02 / PB-02. Even a direct native request cannot publish blank text.
#[tokio::test]
async fn blank_drafts_stop_before_history_or_network() {
    let dir = tempdir().unwrap();
    let mut repo = isolated(dir.path());
    let vault = FakeVault::default();
    repo.connect(&vault, ORIGINAL, X, Some(credentials("42", X)))
        .unwrap();
    let mut api = Api::new();
    api.mock = Some(Arc::new(|_| panic!("contacted provider for blank draft")));
    for text in [
        "",
        " \t\n",
        "\u{85}",
        "\u{2028}\u{2029}",
        "\u{feff}",
        "\u{a0}\u{85}\u{feff}",
    ] {
        let result = Batch {
            repo: &mut repo,
            vault: &vault,
            api: &api,
        }
        .send(
            ORIGINAL,
            Draft {
                text: text.into(),
                ..draft()
            },
            [X].into(),
            |_, _| {},
        )
        .await;
        assert_eq!(
            result.err().as_deref(),
            Some("Select channels and add content."),
            "{text:?}"
        );
    }
    assert!(!dir.path().join("posts.sqlite3").exists());
    assert!(repo.journal.status().records.is_empty());
}
