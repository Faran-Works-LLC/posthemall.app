//! Build provider requests and prepare media. Final dispatch stays in Batch.
use super::{Draft, Photo};
use crate::{
    api::{Api, Data, FB, Failure::*, IG, LI, Response, TW, li_headers, secure_url},
    store::{
        Platform::{self, *},
        Profile,
    },
};
use base64::{Engine, engine::general_purpose::STANDARD};
use reqwest::{RequestBuilder, multipart};
use serde::Deserialize;
use serde_json::json;
use std::time::Duration;
use tokio::time::{Instant, sleep_until};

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
    pub(super) async fn prepare_post(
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
                    let upload = json!({
                        "media": STANDARD.encode(&image.bytes),
                        "media_category": "tweet_image"
                    });
                    let media: Data<MediaId> = self
                        .request(post(format!("{TW}/media/upload")).json(&upload))
                        .await?;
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
                post(format!("{LI}/v2/assets?action=registerUpload")).json(&json!({
                    "registerUploadRequest": {
                        "owner": author,
                        "recipes": ["urn:li:digitalmediaRecipe:feedshare-image"],
                        "serviceRelationships": [{
                            "relationshipType": "OWNER",
                            "identifier": "urn:li:userGeneratedContent"
                        }]
                    }
                }))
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
            let mut body = json!({
                "author": author,
                "commentary": escaped,
                "visibility": "PUBLIC",
                "distribution": {"feedDistribution": "MAIN_FEED"},
                "lifecycleState": "PUBLISHED"
            });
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
            let body = json!({
                "author": author,
                "lifecycleState": "PUBLISHED",
                "specificContent": {"com.linkedin.ugc.ShareContent": share},
                "visibility": {"com.linkedin.ugc.MemberNetworkVisibility": "PUBLIC"}
            });
            Ok(post(format!("{LI}/v2/ugcPosts")).json(&body))
        }
    }
}
