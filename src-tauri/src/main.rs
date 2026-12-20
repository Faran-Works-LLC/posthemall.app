#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod api;
mod oauth;
mod posts;
mod publish;
mod store;
use api::{Api, token_ok};
use publish::{Batch, Draft, Outcome, Report};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard},
};
use store::delivery::Status;
use store::{Credential, Library, NativeVault, Platform, Profile, Repository, Result, Vault};
use tauri::{Manager, State, ipc::Channel};
use tokio::{runtime::Handle, sync::watch};
use uuid::Uuid;

mod service;
use service::{Candidate, Desktop};

#[tauri::command]
fn library(app: State<Desktop>) -> Result<Library> {
    app.read(|repo| Ok(repo.library.clone()))
}
#[tauri::command]
fn history(app: State<Desktop>) -> Result<Status> {
    app.read(|repo| Ok(repo.journal.status()))
}
#[tauri::command]
async fn retry_startup(app: State<'_, Desktop>, backup: Option<bool>) -> Result<()> {
    app.reopen(backup).await
}
#[tauri::command]
fn open_storage(app: State<Desktop>) -> Result<()> {
    open::that_detached(&app.dir).map_err(|_| "Could not open the application data folder.".into())
}
#[tauri::command]
async fn select_brand(app: State<'_, Desktop>, id: String) -> Result<()> {
    app.change(move |r| r.select(id)).await
}
#[tauri::command]
async fn add_brand(app: State<'_, Desktop>, name: String) -> Result<Library> {
    app.change(move |r| {
        r.add_brand(&name)?;
        Ok(r.library.clone())
    })
    .await
}
#[tauri::command]
async fn delete_brand(
    app: State<'_, Desktop>,
    id: String,
    revision: u64,
    confirmed: bool,
) -> Result<Library> {
    app.live()?;
    app.run(Uuid::new_v4().to_string(), move |state, _, _| {
        state
            .repo
            .delete_brand(&NativeVault, &id, revision, confirmed)?;
        if state.candidate.as_ref().is_some_and(|c| c.id == id) {
            state.candidate = None;
        }
        if state.last.as_ref().is_some_and(|last| last.brand == id) {
            state.last = None;
        }
        Ok(state.repo.library.clone())
    })
    .await
}
#[tauri::command]
async fn rename_brands(
    app: State<'_, Desktop>,
    names: Vec<String>,
    revision: u64,
) -> Result<Library> {
    app.change(move |r| {
        if revision != r.library.revision {
            return Err("The brand list changed. Reopen Manage brands.".into());
        }
        r.rename(names)?;
        Ok(r.library.clone())
    })
    .await
}
#[tauri::command]
async fn reset_slot(app: State<'_, Desktop>, id: String) -> Result<Library> {
    app.change(move |r| {
        r.reset_slot(&id)?;
        Ok(r.library.clone())
    })
    .await
}
fn check_slot(repo: &Repository, id: &str, p: Platform, expected: &str) -> Result<String> {
    let brand = repo.check_active(id)?;
    let actual = brand
        .profiles
        .get(&p)
        .map(Profile::identity)
        .unwrap_or_default();
    if actual != expected {
        return Err("The account changed. Reopen Manage channels.".into());
    }
    Ok(brand.key(p))
}
#[tauri::command]
async fn disconnect(
    app: State<'_, Desktop>,
    id: String,
    platform: Platform,
    expected: String,
    transfer: bool,
) -> Result<Library> {
    app.live()?;
    app.change(move |r| {
        check_slot(r, &id, platform, &expected)?;
        if transfer {
            r.transfer(&NativeVault, &id, platform)?;
        } else {
            r.connect(&NativeVault, &id, platform, None)?;
        }
        Ok(r.library.clone())
    })
    .await
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Login {
    browser: bool,
    token: String,
    client_id: String,
    refresh: String,
    organization: Option<String>,
    retry: bool,
}
#[derive(serde::Serialize)]
struct Verified {
    ticket: String,
    profile: Profile,
}

async fn verify_login(
    api: &Api,
    vault: &dyn Vault,
    p: Platform,
    login: Login,
    setup: &str,
    mut cancel: watch::Receiver<bool>,
) -> Result<(Profile, Credential)> {
    if login.organization.is_some() && (p != Platform::LinkedIn || login.browser) {
        return Err("Use a Page token for a LinkedIn organization.".into());
    }
    let client = login.client_id.trim();
    let auth = if login.retry && p == Platform::X {
        vault
            .optional(setup)?
            .ok_or("No pending X verification for this channel.")?
    } else if login.browser {
        tokio::select! {result=oauth::authorize(api,p,client)=>result?,_=cancel.changed()=>return Err("Sign-in cancelled.".into())}
    } else {
        let token = login.token.trim();
        if !token_ok(token) {
            return Err("Paste a valid user access token.".into());
        }
        let mut auth = Credential {
            token: token.into(),
            ..Default::default()
        };
        let refresh = login.refresh.trim();
        if p == Platform::X && (!refresh.is_empty() || !client.is_empty()) {
            if !token_ok(client) || !token_ok(refresh) {
                return Err("Enter both client ID and refresh token or leave both blank.".into());
            }
            auth.client_id = Some(client.into());
            auth.refresh = Some(refresh.into())
        }
        auth
    };
    if p == Platform::X && login.browser && !login.retry {
        vault.save(setup, &auth)?;
    }
    let result = api
        .check(p, auth, login.organization.as_deref(), |new| {
            vault.save(setup, new)
        })
        .await
        .map_err(|e| e.to_string())?;
    if *cancel.borrow() {
        return Err("Sign-in cancelled.".into());
    }
    Ok(result)
}

#[tauri::command]
async fn connect(
    app: State<'_, Desktop>,
    id: String,
    platform: Platform,
    expected: String,
    login: Login,
    operation: String,
) -> Result<Verified> {
    app.live()?;
    app.run(operation, move |state, api, cancel| {
        let key = check_slot(&state.repo, &id, platform, &expected)?;
        state.candidate = None;
        let setup = format!("{key}/setup");
        let (profile, credential) = Handle::current().block_on(verify_login(
            api,
            &NativeVault,
            platform,
            login,
            &setup,
            cancel,
        ))?;
        let ticket = Uuid::new_v4().to_string();
        state.candidate = Some(Candidate {
            ticket: ticket.clone(),
            profile: profile.clone(),
            credential,
            id,
            platform,
            expected,
            revision: state.repo.library.revision,
            setup,
        });
        Ok(Verified { ticket, profile })
    })
    .await
}
#[tauri::command]
async fn confirm_connection(
    app: State<'_, Desktop>,
    ticket: String,
    accept: bool,
) -> Result<Library> {
    app.live()?;
    app.run(Uuid::new_v4().to_string(), move |state, _, _| {
        let c = state.candidate.as_ref().filter(|c| c.ticket == ticket)
            .ok_or("Verification expired. Verify this account again.")?;
        let r = &mut state.repo;
        if accept {
            check_slot(r, &c.id, c.platform, &c.expected)?;
            if c.revision != r.library.revision {
                return Err("Brand settings changed. Verify this channel again.".into());
            }
            // On acceptance the account-change journal owns setup cleanup.
            r.connect(
                &NativeVault,
                &c.id,
                c.platform,
                Some((c.profile.clone(), c.credential.clone())),
            )?;
        } else if c.platform == Platform::X && NativeVault.remove(&c.setup).is_err() {
            r.library.cleanup = Some(
                "A pending X verification could not be removed. Unlock your credential store and review the channel.".into(),
            );
        }
        state.candidate = None;
        Ok(r.library.clone())
    }).await
}
#[tauri::command]
fn cancel_operation(app: State<Desktop>, operation: String) {
    app.cancel(&operation)
}
#[tauri::command]
async fn validate_image(image: String) -> Result<()> {
    tokio::task::spawn_blocking(move || publish::validate_image(image))
        .await
        .map_err(|_| "Image validation failed.")?
}
#[tauri::command]
fn developer_tools(platform: Platform, browser: bool) -> Result<()> {
    let url = match platform {
        Platform::X => "https://console.x.com/",
        Platform::Facebook => "https://developers.facebook.com/tools/explorer/",
        Platform::Instagram => "https://developers.facebook.com/apps/",
        Platform::LinkedIn if browser => "https://www.linkedin.com/developers/apps",
        Platform::LinkedIn => "https://www.linkedin.com/developers/tools/oauth",
    };
    open::that_detached(url).map_err(|_| "Unable to open developer tools.".into())
}
#[tauri::command]
async fn fetch_image(app: State<'_, Desktop>, url: String, instagram: bool) -> Result<String> {
    app.live()?;
    app.api.fetch(url, instagram).await
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum PublishError {
    Rejected { preflight: String },
    Interrupted { interrupted: bool },
}
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Submission {
    id: String,
    batch_id: String,
    draft: Draft,
    retry_post_id: Option<String>,
    targets: BTreeSet<Platform>,
    expected: BTreeMap<Platform, String>,
}
#[tauri::command]
async fn publish(
    app: State<'_, Desktop>,
    submission: Submission,
    progress: Channel<(Platform, Outcome)>,
) -> std::result::Result<Report, PublishError> {
    let Submission {
        id,
        batch_id,
        draft,
        retry_post_id,
        targets,
        expected,
    } = submission;
    let reject = |preflight| PublishError::Rejected { preflight };
    app.live().map_err(reject)?;
    if Uuid::parse_str(&batch_id).is_err() {
        return Err(reject("Invalid batch ID.".into()));
    }
    app.run(batch_id.clone(), move |state, api, cancel| {
        let repo = &mut state.repo;
        for &p in &targets {
            check_slot(
                repo,
                &id,
                p,
                expected.get(&p).ok_or("Confirm all target accounts.")?,
            )?;
        }
        if state
            .last
            .as_ref()
            .is_some_and(|last| last.batch == batch_id)
        {
            return Err("This batch already ran. Review deliveries.".into());
        }
        let attempt_targets = targets.clone();
        let mut batch = Batch {
            api,
            vault: &NativeVault,
            repo,
        };
        let report = Handle::current()
            .block_on(batch.run(
                &id,
                draft,
                targets,
                posts::Attempt {
                    batch: &batch_id,
                    retry: retry_post_id.as_deref(),
                },
                cancel,
                |p, status| {
                    let _ = progress.send((p, status));
                },
            ))
            .or_else(|reason| {
                // Return the saved post ID also for account-check failures.
                // Only batches recorded as wholly unsent can take this path.
                let Some(post_id) = posts::failed_attempt(&repo.dir, &id, &batch_id) else {
                    return Err(reason);
                };
                Ok(Report {
                    post_id: Some(post_id),
                    results: attempt_targets
                        .into_iter()
                        .map(|p| (p, Outcome::Failed(reason.clone())))
                        .collect(),
                    keys: BTreeMap::new(),
                    history: repo.journal.status(),
                })
            })?;
        state.remember(batch_id, id, &report);
        Ok(report)
    })
    .await
    .map_err(|e| {
        if e == service::INTERRUPTED {
            PublishError::Interrupted { interrupted: true }
        } else {
            reject(e)
        }
    })
}
#[tauri::command]
fn reconcile(app: State<Desktop>, id: String, batch_id: String) -> Result<Option<Report>> {
    app.reconcile(&id, &batch_id)
}
#[tauri::command]
async fn review(app: State<'_, Desktop>, id: String, key: String, found: bool) -> Result<Status> {
    app.change(move |r| {
        r.check_active(&id)?;
        r.journal.review(&id, &key, found)?;
        Ok(r.journal.status())
    })
    .await
}
#[tauri::command]
async fn acknowledge(app: State<'_, Desktop>, id: String, keys: Vec<String>) -> Result<Status> {
    app.change(move |r| {
        r.check_active(&id)?;
        r.journal.acknowledge(&id, &keys)?;
        Ok(r.journal.status())
    })
    .await
}
#[tauri::command]
async fn restore_history(app: State<'_, Desktop>) -> Result<Status> {
    app.change(move |r| {
        r.journal.restore_after_review()?;
        Ok(r.journal.status())
    })
    .await
}
#[tauri::command]
async fn list_posts(
    app: State<'_, Desktop>,
    id: String,
    filters: posts::Filters,
) -> Result<posts::Page> {
    let dir = app.history_dir(&id)?;
    tokio::task::spawn_blocking(move || posts::list(&dir, &id, filters))
        .await
        .map_err(|_| "Unable to read post history.")?
}
#[tauri::command]
async fn get_post(app: State<'_, Desktop>, id: String, post_id: String) -> Result<posts::Post> {
    let dir = app.history_dir(&id)?;
    tokio::task::spawn_blocking(move || posts::detail(&dir, &id, &post_id))
        .await
        .map_err(|_| "Unable to read post history.")?
}
#[tauri::command]
async fn delete_post(
    app: State<'_, Desktop>,
    id: String,
    post_id: String,
    confirmed: bool,
) -> Result<()> {
    app.change(move |r| {
        r.check_active(&id)?;
        if !confirmed {
            return Err("Confirm removal of the history entry.".into());
        }
        r.journal.preserve_confirmations(&id)?;
        posts::delete(&r.dir, &id, &post_id)
    })
    .await
}
#[tauri::command]
async fn open_post(
    app: State<'_, Desktop>,
    id: String,
    post_id: String,
    platform: Platform,
) -> Result<()> {
    app.live()?;
    app.change(move |r| {
        r.check_active(&id)?;
        let url = posts::post_link(&r.dir, &id, &post_id, platform)?;
        open::that_detached(url).map_err(|_| "Could not open the post.".into())
    })
    .await
}
#[tauri::command]
fn report(app: tauri::AppHandle, state: State<Desktop>, status: String) {
    if state.smoke {
        if status != "ok" {
            eprintln!("Smoke check failed: {status}");
        }
        app.exit(if status == "ok" { 42 } else { 1 });
    }
}
fn main() {
    let smoke = std::env::args().any(|arg| arg == "--smoke-test");
    let mut builder = tauri::Builder::default();
    if !smoke {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }
    let app = builder
        .setup(move |app| {
            let dir = if smoke {
                let temp = tempfile::tempdir()?;
                let path = temp.path().to_owned();
                app.manage(temp);
                path
            } else {
                app.path().app_local_data_dir()?.join("desktop-v1")
            };
            app.manage(Desktop::new(dir, smoke));
            Ok(())
        })
        .on_page_load(move |view, event| {
            if smoke && matches!(event.event(), tauri::webview::PageLoadEvent::Finished) {
                let _ = view.eval(include_str!("smoke.js"));
            }
        })
        .invoke_handler(tauri::generate_handler![
            library,
            history,
            list_posts,
            get_post,
            delete_post,
            open_post,
            select_brand,
            add_brand,
            rename_brands,
            delete_brand,
            connect,
            confirm_connection,
            disconnect,
            cancel_operation,
            developer_tools,
            validate_image,
            fetch_image,
            publish,
            reconcile,
            review,
            acknowledge,
            restore_history,
            retry_startup,
            open_storage,
            reset_slot,
            report
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            if let tauri::RunEvent::ExitRequested { api, .. } = event {
                if app.state::<Desktop>().busy() {
                    api.prevent_exit();
                }
            } else if let tauri::RunEvent::WindowEvent {
                event: tauri::WindowEvent::CloseRequested { api, .. },
                ..
            } = event
                && app.state::<Desktop>().busy()
            {
                api.prevent_close();
            }
        }),
        Err(error) => {
            eprintln!("Unable to start Post Them all: {error}");
            std::process::exit(1)
        }
    }
}
