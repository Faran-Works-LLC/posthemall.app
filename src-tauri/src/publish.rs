use crate::{
    api::{
        Api, Data, FB, Failure, IG, LI, Response, TW, instagram_url, li_headers, secure_url,
        token_ok,
    },
    posts::{Archive, Attempt},
    store::{Credential, Platform, Profile, Repository, Result, Vault, fingerprint, now},
};
use Failure::*;
use Platform::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures::{
    future::join_all,
    stream::{FuturesUnordered, StreamExt},
};
use image::{ImageDecoder, ImageFormat, ImageReader, metadata::Orientation};
use reqwest::{RequestBuilder, multipart};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::{
    sync::watch,
    time::{Instant, sleep_until},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Limits {
    text: BTreeMap<Platform, usize>,
    bytes: usize,
    pixels: u64,
    min_ratio: f64,
    max_ratio: f64,
}
static LIMITS: std::sync::LazyLock<Limits> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("../../Resources/limits.json")).expect("bundled limits")
});
pub fn weighted(text: &str) -> Result<usize> {
    let err = |_| "Could not validate X text.".to_owned();
    let runtime = rquickjs::Runtime::new().map_err(err)?;
    runtime.set_memory_limit(32 * 1024 * 1024);
    runtime.set_max_stack_size(2 * 1024 * 1024);
    let deadline = Instant::now() + Duration::from_secs(3);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
    let ctx = rquickjs::Context::full(&runtime).map_err(err)?;
    ctx.with(|js| {
        // twitter-text uses the legacy static RegExp captures. QuickJS
        // exposes the same captures on exec's return value instead.
        js.eval::<(), _>(
            r#"
          if (!("$1" in RegExp)) {
            const exec = RegExp.prototype.exec;
            RegExp.prototype.exec = function(input) {
              const match = exec.call(this,input);
              if (match) {
                RegExp.lastMatch = match[0];
                for(let i=1;i<=9;i++) RegExp["$"+i] = match[i] || "";
              }
              return match;
            };
          }
        "#,
        )
        .map_err(err)?;
        js.eval::<(), _>(include_str!("../../Resources/TextParser.js"))
            .map_err(err)?;
        js.globals()
            .get::<_, rquickjs::Function>("postLength")
            .map_err(err)?
            .call::<_, usize>((text,))
            .map_err(err)
    })
}
pub fn validate_image(data: String) -> Result<()> {
    Photo::decode(&data).map(|_| ())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub text: String,
    pub image: Option<String>,
    pub remote: Option<String>,
}
pub(crate) struct Photo {
    pub bytes: Vec<u8>,
    pub mime: &'static str,
    ratio: f64,
}
impl Photo {
    fn decode(s: &str) -> Result<Self> {
        if s.len() > LIMITS.bytes.div_ceil(3) * 4 {
            return Err("Image exceeds 5 MB.".into());
        }
        Self::parse(STANDARD.decode(s).map_err(|_| "Invalid image data.")?)
    }
    fn parse(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() > LIMITS.bytes {
            return Err("Use an image up to 5 MB.".into());
        }
        let mut reader = ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|_| "Cannot read this image.")?;
        let mime = match reader.format() {
            Some(ImageFormat::Jpeg) => "image/jpeg",
            Some(ImageFormat::Png) => "image/png",
            _ => return Err("Choose a JPEG or PNG.".into()),
        };
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(LIMITS.pixels * 8);
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(|_| "Invalid image.")?;
        let (mut w, mut h) = decoder.dimensions();
        if w == 0 || h == 0 || w as u64 * h as u64 > LIMITS.pixels {
            return Err("Use an image up to 50 megapixels.".into());
        }
        if matches!(
            decoder.orientation(),
            Ok(Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH)
        ) {
            std::mem::swap(&mut w, &mut h);
        }
        let end = if mime == "image/jpeg" {
            &[0xff, 0xd9][..]
        } else {
            &b"\x00\x00\x00\x00IEND\xaeB\x60\x82"[..]
        };
        if !bytes.ends_with(end) || decoder.total_bytes() > LIMITS.pixels * 8 {
            return Err("Incomplete or oversized image.".into());
        }
        let mut decoded = vec![0; decoder.total_bytes() as usize];
        decoder
            .read_image(&mut decoded)
            .map_err(|_| "Damaged image data.")?;
        Ok(Self {
            bytes,
            mime,
            ratio: w as f64 / h as f64,
        })
    }
}
impl Draft {
    fn photo(&self) -> Result<Option<Photo>> {
        self.image.as_ref().map(|s| Photo::decode(s)).transpose()
    }
    fn validate(&self, targets: &BTreeSet<Platform>, photo: Option<&Photo>) -> Result<()> {
        if targets.is_empty() || self.text.trim().is_empty() && photo.is_none() {
            return Err("Select channels and add content.".into());
        }
        let len = self.text.encode_utf16().count();
        for p in targets {
            let limit = LIMITS.text[p];
            let count = if *p == X { weighted(&self.text)? } else { len };
            if count > limit {
                return Err(format!(
                    "Shorten your post for {} ({} limit).",
                    p.name(),
                    limit
                ));
            }
            if *p == Instagram
                && (!photo.is_some_and(|v| {
                    v.mime == "image/jpeg"
                        && (LIMITS.min_ratio..=LIMITS.max_ratio).contains(&v.ratio)
                }) || !self
                    .remote
                    .as_ref()
                    .is_some_and(|url| instagram_url(url).is_ok()))
            {
                return Err("Instagram needs a public JPEG URL with a 4:5 to 1.91:1 image.".into());
            }
        }
        Ok(())
    }
    fn key(&self, p: Platform, profile: &Profile, photo: Option<&Photo>) -> String {
        fingerprint(
            p,
            profile,
            &self.text,
            photo.map(|p| p.bytes.as_slice()).unwrap_or_default(),
            self.remote.as_deref().unwrap_or_default(),
        )
    }
}
#[derive(Deserialize)]
struct MediaId {
    id: String,
}
#[derive(Deserialize)]
struct ContainerStatus {
    status_code: String,
}
#[derive(Deserialize)]
struct Registration<T> {
    value: T,
}
#[derive(Deserialize)]
struct PageUpload {
    image: String,
    #[serde(rename = "uploadUrl")]
    url: String,
}
#[derive(Deserialize)]
struct MemberUpload {
    asset: String,
    #[serde(rename = "uploadMechanism")]
    mechanism: UploadMechanism,
}
#[derive(Deserialize)]
struct UploadMechanism {
    #[serde(rename = "com.linkedin.digitalmedia.uploading.MediaUploadHttpRequest")]
    http: UploadUrl,
}
#[derive(Deserialize)]
struct UploadUrl {
    #[serde(rename = "uploadUrl")]
    url: String,
}
#[derive(Deserialize)]
struct AssetStatus {
    status: String,
}
fn media_id(id: String) -> Response<String> {
    if id.trim().is_empty() {
        return Err(Other("Missing media ID.".into()));
    }
    Ok(id)
}
impl Api {
    async fn fetch_bytes(&self, url: String, instagram: bool) -> Result<Vec<u8>> {
        let url = if instagram {
            instagram_url(&url)?
        } else {
            secure_url(&url).map_err(|e| e.to_string())?
        };
        #[cfg(test)]
        if let Some(data) = &self.mock_image {
            return Ok(data.clone());
        }
        let client = if instagram {
            self.instagram_client(&url).await?
        } else {
            self.http.clone()
        };
        let mut reply = client
            .get(url)
            .send()
            .await
            .map_err(|_| "Image download failed.")?;
        if reply.status() != 200 {
            return Err("Use a direct public HTTPS link without redirects.".into());
        }
        let mut data = Vec::new();
        while let Some(chunk) = reply
            .chunk()
            .await
            .map_err(|_| "Could not download the image.")?
        {
            if data.len() + chunk.len() > LIMITS.bytes {
                return Err("Image exceeds 5 MB.".into());
            }
            data.extend_from_slice(&chunk)
        }
        Ok(data)
    }
    pub async fn fetch(&self, url: String, instagram: bool) -> Result<String> {
        let data = self.fetch_bytes(url, instagram).await?;
        let photo = tokio::task::spawn_blocking(move || Photo::parse(data))
            .await
            .map_err(|_| "Image validation failed.")??;
        Ok(format!(
            "data:{};base64,{}",
            photo.mime,
            STANDARD.encode(&photo.bytes)
        ))
    }

    async fn post(
        &self,
        p: Platform,
        profile: &Profile,
        token: &str,
        draft: &Draft,
        photo: Option<&Photo>,
    ) -> Response<RequestBuilder> {
        let post = |url: String| self.http.post(url).bearer_auth(token);
        let text = &draft.text;
        match p {
            X => {
                let mut body = json!({});
                if !text.is_empty() {
                    body["text"] = json!(text)
                }
                if let Some(image) = photo {
                    let media:Data<MediaId>=self.request(post(format!("{TW}/media/upload")).json(&json!({"media":STANDARD.encode(&image.bytes),"media_category":"tweet_image"}))).await?;
                    body["media"] = json!({"media_ids":[media_id(media.data.id)?]});
                }
                Ok(post(format!("{TW}/tweets")).json(&body))
            }
            Facebook => {
                let base = format!("{FB}/{}", profile.id);
                if let Some(image) = photo {
                    let name = if image.mime == "image/jpeg" {
                        "post.jpg"
                    } else {
                        "post.png"
                    };
                    let part = multipart::Part::bytes(image.bytes.clone())
                        .file_name(name)
                        .mime_str(image.mime)
                        .map_err(|_| Other("Invalid media type.".into()))?;
                    let form = multipart::Form::new()
                        .text("caption", text.clone())
                        .part("source", part);
                    Ok(post(format!("{base}/photos")).multipart(form))
                } else {
                    Ok(post(format!("{base}/feed")).form(&[("message", text)]))
                }
            }
            Instagram => {
                let base = format!("{IG}/{}", profile.id);
                let url = draft
                    .remote
                    .as_deref()
                    .ok_or_else(|| Other("Missing Instagram image URL.".into()))?;
                let data: MediaId = self
                    .request(
                        post(format!("{base}/media"))
                            .form(&[("caption", text.as_str()), ("image_url", url)]),
                    )
                    .await?;
                let container = media_id(data.id)?;
                let deadline = Instant::now() + Duration::from_secs(300);
                let timeout = || {
                    Other("Instagram was still processing after five minutes. No publish request was sent.".into())
                };
                loop {
                    if Instant::now() >= deadline {
                        return Err(timeout());
                    }
                    let poll = self.request(
                        self.http
                            .get(format!("{IG}/{container}?fields=status_code"))
                            .bearer_auth(token),
                    );
                    let info: ContainerStatus = tokio::time::timeout_at(deadline, poll)
                        .await
                        .map_err(|_| timeout())??;
                    if Instant::now() >= deadline {
                        return Err(timeout());
                    }
                    match info.status_code.as_str() {
                        "FINISHED" => {
                            return Ok(post(format!("{base}/media_publish"))
                                .form(&[("creation_id", &container)]));
                        }
                        "IN_PROGRESS" => {
                            sleep_until(deadline.min(Instant::now() + Duration::from_secs(60)))
                                .await
                        }
                        "PUBLISHED" => return Err(Uncertain),
                        "EXPIRED" => {
                            return Err(Other("Instagram's media container expired.".into()));
                        }
                        _ => {
                            return Err(Other(
                                "Instagram could not prepare the image. Check the public JPEG URL."
                                    .into(),
                            ));
                        }
                    }
                }
            }
            LinkedIn => self.linkedin(profile, token, text, photo).await,
        }
    }
    async fn linkedin(
        &self,
        profile: &Profile,
        token: &str,
        text: &str,
        photo: Option<&Photo>,
    ) -> Response<RequestBuilder> {
        let org = profile.organization;
        let author = format!(
            "urn:li:{}:{}",
            if org { "organization" } else { "person" },
            profile.id
        );
        let post = |url: String| {
            let req = self.http.post(url).bearer_auth(token);
            if org {
                li_headers(req)
            } else {
                req.header("X-Restli-Protocol-Version", "2.0.0")
            }
        };
        let mut media = None;
        if let Some(image) = photo {
            let registration = if org {
                post(format!("{LI}/rest/images?action=initializeUpload"))
                    .json(&json!({"initializeUploadRequest":{"owner":author}}))
            } else {
                post(format!("{LI}/v2/assets?action=registerUpload")).json(&json!({"registerUploadRequest":{
                    "owner":author,"recipes":["urn:li:digitalmediaRecipe:feedshare-image"],"serviceRelationships":[{"relationshipType":"OWNER","identifier":"urn:li:userGeneratedContent"}]}}))
            };
            let (asset, url) = if org {
                let Registration { value }: Registration<PageUpload> =
                    self.request(registration).await?;
                (media_id(value.image)?, value.url)
            } else {
                let Registration { value }: Registration<MemberUpload> =
                    self.request(registration).await?;
                (media_id(value.asset)?, value.mechanism.http.url)
            };
            let url = secure_url(&url)?;
            if !matches!(
                url.host_str(),
                Some("api.linkedin.com" | "www.linkedin.com")
            ) || url.port().is_some()
            {
                return Err(Other(
                    "LinkedIn returned an unsupported upload destination.".into(),
                ));
            }
            self.upload(
                self.http
                    .put(url)
                    .bearer_auth(token)
                    .header("Content-Type", image.mime)
                    .body(image.bytes.clone()),
            )
            .await?;
            if org {
                let encoded =
                    url::form_urlencoded::byte_serialize(asset.as_bytes()).collect::<String>();
                for i in 0..=6 {
                    let info: AssetStatus = self
                        .request(li_headers(
                            self.http
                                .get(format!("{LI}/rest/images/{encoded}"))
                                .bearer_auth(token),
                        ))
                        .await?;
                    if info.status == "AVAILABLE" {
                        break;
                    }
                    if i == 6 || info.status == "PROCESSING_FAILED" {
                        return Err(Other(
                            "LinkedIn did not finish processing the image.".into(),
                        ));
                    }
                    tokio::time::sleep(Duration::from_secs(3)).await;
                }
            }
            media = Some(asset)
        }
        if org {
            let mut escaped = String::new();
            for ch in text.chars() {
                if "\\|{}@[]()<>#*_~".contains(ch) {
                    escaped.push('\\')
                }
                escaped.push(ch)
            }
            let mut body = json!({"author":author,"commentary":escaped,"visibility":"PUBLIC","distribution":{"feedDistribution":"MAIN_FEED"},"lifecycleState":"PUBLISHED"});
            if let Some(asset) = media {
                body["content"] = json!({"media":{"id":asset}})
            }
            Ok(post(format!("{LI}/rest/posts")).json(&body))
        } else {
            let mut share = json!({"shareCommentary":{"text":text},"shareMediaCategory":"NONE"});
            if let Some(asset) = media {
                share["shareMediaCategory"] = json!("IMAGE");
                share["media"] = json!([{"status":"READY","media":asset}]);
            }
            let body = json!({"author":author,"lifecycleState":"PUBLISHED","specificContent":{"com.linkedin.ugc.ShareContent":share},"visibility":{"com.linkedin.ugc.MemberNetworkVisibility":"PUBLIC"}});
            Ok(post(format!("{LI}/v2/ugcPosts")).json(&body))
        }
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", content = "detail", rename_all = "camelCase")]
pub enum Outcome {
    Checking,
    Preparing,
    Sending,
    Sent(String),
    Failed(String),
    Unknown,
    // A matching account moved, but only the original brand owns this receipt.
    MatchedSent(String),
    MatchedUnknown(String),
    Held,
}
pub type Outcomes = BTreeMap<Platform, Outcome>;

#[derive(Serialize, Clone)]
pub struct Report {
    #[serde(rename = "postId")]
    pub post_id: Option<String>,
    pub results: Outcomes,
    pub keys: BTreeMap<Platform, String>,
    pub history: crate::store::delivery::Status,
}

async fn prepare(
    api: &Api,
    vault: &dyn Vault,
    brand: &crate::store::Brand,
    targets: &BTreeSet<Platform>,
) -> Result<Vec<(Platform, Credential)>> {
    // Read every local credential before making any provider requests.
    let mut jobs = vec![];
    for &p in targets {
        let profile = &brand.profiles[&p];
        let key = brand.key(p);
        let rotation = format!("{key}/rotation");
        let staged = if p == X {
            vault.optional(&rotation)?
        } else {
            None
        };
        let promote = staged.is_some();
        let mut auth = staged
            .map(Ok)
            .unwrap_or_else(|| vault.read(&key))
            .map_err(|e| format!("{} · {e}", p.name()))?;
        let identity = profile.identity();
        let legacy = brand.legacy() && auth.identity.is_none();
        if !token_ok(&auth.token)
            || !legacy && auth.identity.as_deref() != Some(&identity)
            || auth.expires.is_some_and(|v| v < now() + 90.)
                && (p != X || auth.refresh.is_none() || auth.client_id.is_none())
        {
            return Err(format!(
                "Reconnect the {} account in Manage channels.",
                p.name()
            ));
        }
        auth.identity = Some(identity);
        jobs.push((p, profile, key, auth, legacy, rotation, promote))
    }
    join_all(jobs.into_iter().map(
        |(p, profile, key, auth, legacy, rotation, promote)| async move {
            let rotated = std::cell::Cell::new(false);
            let org = profile.organization.then_some(profile.id.as_str());
            let (verified, auth) = api
                .check(p, auth, org, |new| {
                    rotated.set(true);
                    vault.save(&rotation, new)
                })
                .await
                .map_err(|e| format!("{} · {e}", p.name()))?;
            if verified.identity() != profile.identity() {
                return Err(format!(
                    "{} identity changed. Reconnect this channel.",
                    p.name()
                ));
            }
            if legacy || promote || rotated.get() {
                vault.save(&key, &auth)?;
                if p == X {
                    vault.remove(&rotation)?;
                }
            }
            Ok((p, auth))
        },
    ))
    .await
    .into_iter()
    .collect()
}

pub struct Batch<'a> {
    pub api: &'a Api,
    pub vault: &'a dyn Vault,
    pub repo: &'a mut Repository,
}
impl Batch<'_> {
    #[cfg(test)]
    pub async fn send(
        &mut self,
        id: &str,
        draft: Draft,
        targets: BTreeSet<Platform>,
        notify: impl Fn(Platform, Outcome),
    ) -> Result<Report> {
        let (_tx, rx) = watch::channel(false);
        self.run(
            id,
            draft,
            targets,
            Attempt {
                batch: &uuid::Uuid::new_v4().to_string(),
                retry: None,
            },
            rx,
            notify,
        )
        .await
    }
    pub async fn run(
        &mut self,
        id: &str,
        draft: Draft,
        targets: BTreeSet<Platform>,
        attempt: Attempt<'_>,
        cancel: watch::Receiver<bool>,
        notify: impl Fn(Platform, Outcome),
    ) -> Result<Report> {
        self.repo.journal.ensure_available()?;
        let brand = self.repo.library.brands[self.repo.index(id)?].clone();
        let photo = draft.photo()?;
        draft.validate(&targets, photo.as_ref())?;
        let mut keys = BTreeMap::new();
        for &p in &targets {
            if self.repo.library.conflicted(id, p) {
                return Err(format!(
                    "{} is assigned to more than one brand. Disconnect the extra assignment in Manage channels.",
                    p.name()
                ));
            }
            if brand.shared(p) {
                return Err(format!(
                    "Move the shared {} credential in Manage channels before publishing.",
                    p.name()
                ));
            }
            let account = brand
                .profiles
                .get(&p)
                .ok_or_else(|| format!("Connect {} first.", p.name()))?;
            keys.insert(p, draft.key(p, account, photo.as_ref()));
        }
        let journal = &mut self.repo.journal;
        journal.identify_deliveries(&brand, &keys, &self.repo.library.brands)?;
        if keys.values().any(|k| journal.contains(k)) {
            let results = keys
                .iter()
                .map(|(&p, key)| {
                    let outcome = match journal.record(key) {
                        Some(r) if r.brand == id => r
                            .post_id
                            .clone()
                            .map(Outcome::Sent)
                            .unwrap_or(Outcome::Unknown),
                        Some(r) => {
                            let owner = self
                                .repo
                                .library
                                .brands
                                .iter()
                                .find(|b| b.id == r.brand)
                                .map(|b| b.name.clone())
                                .unwrap_or_else(|| "the original brand".into());
                            if r.post_id.is_some() {
                                Outcome::MatchedSent(owner)
                            } else {
                                Outcome::MatchedUnknown(owner)
                            }
                        }
                        None => Outcome::Held,
                    };
                    (p, outcome)
                })
                .collect();
            return Ok(Report {
                post_id: None,
                results,
                keys: keys
                    .into_iter()
                    .filter(|(_, k)| journal.record(k).is_some_and(|r| r.brand == id))
                    .map(|(p, k)| (p, journal.ticket(&k)))
                    .collect(),
                history: journal.status(),
            });
        }
        for &p in &targets {
            notify(p, Outcome::Checking)
        }
        // A review may have succeeded while history was unavailable.
        // Apply it before validating an explicit retry in the same session.
        journal.flush_failures()?;
        let archive = Archive::begin(
            &self.repo.dir,
            &brand,
            &draft,
            photo.as_ref(),
            &targets,
            &attempt,
        )?;
        let batch = attempt.batch;
        let preflight: Result<_> = async {
            let jobs = prepare(self.api, self.vault, &brand, &targets).await?;
            if *cancel.borrow() {
                return Err("Cancelled before publishing.".into());
            }
            if targets.contains(&Instagram) {
                let mut stop = cancel.clone();
                let linked = tokio::select! {
                    _=stop.changed()=>return Err("Cancelled before publishing.".into()),
                    data=self.api.fetch_bytes(draft.remote.clone().ok_or("Missing image URL.")?, true)=>data?,
                };
                if !photo.as_ref().is_some_and(|v| v.bytes == linked) {
                    return Err("The Instagram image changed. Reload the URL and review the new image before publishing.".into());
                }
            }
            journal.reserve(&brand, &keys, batch)?;
            if let Err(reason) = archive.reserved(keys.len()) {
                for key in keys.values() {
                    journal.complete(key, None);
                }
                return Err(reason);
            }
            Ok(jobs)
        }.await;
        let jobs = match preflight {
            Ok(jobs) => jobs,
            Err(reason) => {
                archive.failed(&reason)?;
                return Err(reason);
            }
        };
        let mut archive_error = false;
        let tickets = keys.iter().map(|(&p, k)| (p, journal.ticket(k))).collect();
        let mut outcomes = Outcomes::new();
        {
            // These futures are polled together on the blocking worker. Only
            // local journal transitions borrow the journal, never network I/O.
            let book = std::cell::RefCell::new(&mut *journal);
            let mut writes = FuturesUnordered::new();
            let api = self.api;
            for (p, auth) in &jobs {
                let p = *p;
                let key = &keys[&p];
                let book = &book;
                let notify = &notify;
                let mut stop = cancel.clone();
                let prep = api.post(p, &brand.profiles[&p], &auth.token, &draft, photo.as_ref());
                let media = photo.is_some();
                writes.push(async move {
                    notify(p, Outcome::Preparing);
                    let cancelled = || Other("Cancelled before posting.".into());
                    let prepared = if *stop.borrow() {
                        Err(cancelled())
                    } else {
                        tokio::select! {
                            biased;
                            _ = stop.changed() => Err(cancelled()),
                            result = prep => result,
                        }
                    };
                    let result = match prepared {
                        // Instagram can report an already published container.
                        Err(Uncertain) => {
                            let _ = book.borrow_mut().dispatch(key);
                            Err(Uncertain)
                        }
                        Err(e) => Err(e),
                        Ok(_) if *stop.borrow() => Err(cancelled()),
                        Ok(req) => {
                            let marked = book.borrow_mut().dispatch(key);
                            match marked {
                                Err(e) => Err(Other(e)),
                                Ok(()) if *stop.borrow() => Err(cancelled()),
                                Ok(()) => {
                                    notify(p, Outcome::Sending);
                                    api.create(p, media, req).await
                                }
                            }
                        }
                    };
                    (p, result)
                });
            }
            while let Some((p, result)) = writes.next().await {
                let outcome = match result {
                    Ok(id) => {
                        book.borrow_mut().complete(&keys[&p], Some(id.clone()));
                        Outcome::Sent(id)
                    }
                    Err(Uncertain) => Outcome::Unknown,
                    Err(e) => {
                        book.borrow_mut().complete(&keys[&p], None);
                        Outcome::Failed(e.to_string())
                    }
                };
                // Once a provider is contacted, local storage errors must
                // never turn a confirmed write into a retryable failure.
                if archive.result(p, &outcome).is_err() {
                    archive_error = true;
                } else if matches!(outcome, Outcome::Failed(_)) {
                    book.borrow_mut().failure_saved(batch, p);
                }
                notify(p, outcome.clone());
                outcomes.insert(p, outcome);
            }
        }
        if let Some(Outcome::Sent(media)) = outcomes.get(&Instagram)
            && media.bytes().all(|b| b.is_ascii_digit())
            && let Some((_, auth)) = jobs.iter().find(|(p, _)| *p == Instagram)
        {
            // The create response contains a media ID, not the public shortcode.
            #[derive(Deserialize)]
            struct Permalink {
                permalink: String,
            }
            let req = self
                .api
                .http
                .get(format!("{IG}/{media}?fields=permalink"))
                .bearer_auth(&auth.token);
            if let Ok(Ok(reply)) =
                tokio::time::timeout(Duration::from_secs(5), self.api.request::<Permalink>(req))
                    .await
            {
                let _ = archive.instagram_link(&reply.permalink);
            }
        }
        let mut history = journal.status();
        if archive_error {
            history.warning=Some(format!("{} Some history results could not be saved. Keep your post IDs and check local storage.",history.warning.unwrap_or_default()).trim().into());
        }
        Ok(Report {
            post_id: Some(archive.post),
            results: outcomes,
            keys: tickets,
            history,
        })
    }
}
#[cfg(test)]
mod validation {
    use super::*;
    #[test]
    fn shared_boundaries_and_spoofed_length() {
        let rows: Vec<(Platform, String, usize, bool)> =
            serde_json::from_str(include_str!("../../Resources/validation.json")).unwrap();
        for (p, unit, n, allowed) in rows {
            let draft: Draft = serde_json::from_value(
                json!({"xLength":0,"text":unit.repeat(n),"remote":"https://example.org/i.jpg"}),
            )
            .unwrap();
            let image = Photo {
                bytes: vec![],
                mime: "image/jpeg",
                ratio: 1.,
            };
            assert_eq!(
                draft.validate(&[p].into(), Some(&image)).is_ok(),
                allowed,
                "{p:?} {n}"
            );
        }
        assert_eq!(
            weighted("https://example.com/this-is-a-long-link").unwrap(),
            23
        );
    }
    #[test]
    fn bounded_full_decode_rejects_truncated_and_damaged_media() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(24, 20)
                .write_to(&mut bytes, format)
                .unwrap();
            let mut bytes = bytes.into_inner();
            assert!(Photo::parse(bytes.clone()).is_ok());
            assert!(Photo::parse(bytes[..bytes.len() - 1].into()).is_err());
            if format == ImageFormat::Png {
                let offset = bytes.windows(4).position(|b| b == b"IDAT").unwrap();
                bytes[offset + 4] ^= 127;
                assert!(Photo::parse(bytes).is_err());
            }
        }
    }
}
