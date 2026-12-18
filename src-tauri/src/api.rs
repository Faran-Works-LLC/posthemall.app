use crate::store::{Credential, Platform, Profile, now};
use Platform::*;
use reqwest::{Client, RequestBuilder, Url, redirect};
use serde::Deserialize;
use serde_json::Value;
use std::time::Duration;

pub const FB: &str = "https://graph.facebook.com/v27.0";
pub const IG: &str = "https://graph.instagram.com/v27.0";
pub const LI: &str = "https://api.linkedin.com";
pub const TW: &str = "https://api.x.com/2";

#[derive(Debug, Clone)]
pub enum Failure {
    Unauthorized,
    InvalidGrant,
    Rejected(String),
    Other(String),
    Uncertain,
}
pub type Response<T> = std::result::Result<T, Failure>;
use Failure::*;
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(match self {
            InvalidGrant => "Authorization expired. Start sign-in again.",
            Unauthorized => "Access token rejected. Reconnect in Manage channels.",
            Rejected(s) | Other(s) => s,
            Uncertain => "Check the account before retrying.",
        })
    }
}
#[derive(Deserialize)]
#[serde(untagged)]
enum ProviderId {
    Text(String),
    Number(u64),
}
impl ProviderId {
    fn value(self) -> String {
        match self {
            Self::Text(v) => v,
            Self::Number(n) => n.to_string(),
        }
    }
}
#[derive(Deserialize)]
pub struct Data<T> {
    pub data: T,
}
#[derive(Deserialize)]
struct XUser {
    id: String,
    name: String,
    username: String,
}
#[derive(Deserialize)]
struct Page {
    id: ProviderId,
    name: String,
    category: Option<String>,
}
#[derive(Deserialize)]
struct InstagramUser {
    user_id: ProviderId,
    username: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Organization {
    id: ProviderId,
    localized_name: String,
}
#[derive(Deserialize)]
struct Person {
    sub: String,
    name: String,
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<f64>,
}

pub fn token_ok(t: &str) -> bool {
    !t.is_empty() && t.bytes().all(|b| (33..=126).contains(&b))
}
pub fn li_headers(req: RequestBuilder) -> RequestBuilder {
    req.header("X-Restli-Protocol-Version", "2.0.0")
        .header("LinkedIn-Version", "202605")
}
pub fn secure_url(s: &str) -> Response<Url> {
    Url::parse(s)
        .ok()
        .filter(|u| {
            u.scheme() == "https"
                && u.host().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
        .ok_or_else(|| Other("Use a direct HTTPS URL without embedded credentials.".into()))
}

const PUBLIC_IMAGE: &str =
    "Instagram needs a public HTTPS image URL. Choose a publicly hosted JPEG.";

fn public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr::*;
    match ip.to_canonical() {
        V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !ip.is_private()
                && !ip.is_loopback()
                && !ip.is_link_local()
                && !ip.is_documentation()
                && a != 0
                && a < 224
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (198, 18..=19, _) | (192, 0, 0) | (192, 88, 99)
                )
        }
        V6(ip) => {
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

pub fn instagram_url(input: &str) -> crate::store::Result<Url> {
    let url = secure_url(input).map_err(|e| e.to_string())?;
    let valid = match url.host() {
        Some(url::Host::Domain(name)) => {
            let host = name.trim_end_matches('.');
            host.contains('.')
                && ![
                    ".localhost",
                    ".local",
                    ".internal",
                    ".lan",
                    ".home.arpa",
                    ".invalid",
                    ".test",
                ]
                .iter()
                .any(|suffix| host.ends_with(suffix))
                && host != "home.arpa"
        }
        Some(url::Host::Ipv4(ip)) => public_ip(ip.into()),
        Some(url::Host::Ipv6(ip)) => public_ip(ip.into()),
        None => false,
    };
    valid.then_some(url).ok_or_else(|| PUBLIC_IMAGE.into())
}

fn public_addresses(addresses: &[std::net::SocketAddr]) -> crate::store::Result<()> {
    if addresses.is_empty() || addresses.iter().any(|a| !public_ip(a.ip())) {
        return Err(PUBLIC_IMAGE.into());
    }
    Ok(())
}

#[cfg(test)]
pub type Mock = std::sync::Arc<
    dyn Fn(reqwest::Request) -> Response<(u16, Value, Option<String>)> + Send + Sync,
>;
pub struct Api {
    pub http: Client,
    #[cfg(test)]
    pub mock: Option<Mock>,
    #[cfg(test)]
    pub mock_image: Option<Vec<u8>>,
}
impl Api {
    fn client_builder() -> reqwest::ClientBuilder {
        Client::builder()
            .https_only(true)
            .redirect(redirect::Policy::none())
            .timeout(Duration::from_secs(90))
            .connect_timeout(Duration::from_secs(15))
            .retry(reqwest::retry::never())
    }

    // CO-05. Resolve again for each Instagram check and use precisely the
    // checked addresses for this download, retaining the original TLS name.
    pub async fn instagram_client(&self, url: &Url) -> crate::store::Result<Client> {
        let Some(name) = url.domain() else {
            return Ok(self.http.clone());
        };
        let error = "Cannot verify the Instagram image host. Check the URL and your connection.";
        let addresses: Vec<_> = tokio::time::timeout(
            Duration::from_secs(15),
            tokio::net::lookup_host((name, url.port().unwrap_or(443))),
        )
        .await
        .map_err(|_| error)?
        .map_err(|_| error)?
        .collect();
        public_addresses(&addresses)?;
        Self::client_builder()
            .resolve_to_addrs(name, &addresses)
            .build()
            .map_err(|_| error.into())
    }

    pub fn new() -> Self {
        let http = Self::client_builder().build().expect("HTTP client");
        Self {
            http,
            #[cfg(test)]
            mock: None,
            #[cfg(test)]
            mock_image: None,
        }
    }

    async fn send(&self, request: RequestBuilder) -> Response<Reply> {
        let req = request
            .build()
            .map_err(|_| Other("Invalid service request.".into()))?;
        #[cfg(test)]
        if let Some(mock) = &self.mock {
            let (status, data, id) = mock(req)?;
            let bytes = if data.is_null() {
                vec![]
            } else {
                serde_json::to_vec(&data).unwrap()
            };
            return Reply::decode(status, &bytes, id);
        }
        let mut reply = self
            .http
            .execute(req)
            .await
            .map_err(|_| Other("Connection lost or request timed out.".into()))?;
        let status = reply.status().as_u16();
        let id = reply
            .headers()
            .get("x-restli-id")
            .and_then(|h| h.to_str().ok())
            .map(str::to_string);
        let mut bytes = Vec::new();
        while let Some(chunk) = reply
            .chunk()
            .await
            .map_err(|_| Other("Incomplete provider response.".into()))?
        {
            if bytes.len() + chunk.len() > 2_000_000 {
                return Err(Other("Provider response too large.".into()));
            }
            bytes.extend_from_slice(&chunk)
        }
        Reply::decode(status, &bytes, id)
    }
    pub async fn request<T: serde::de::DeserializeOwned>(
        &self,
        req: RequestBuilder,
    ) -> Response<T> {
        let value = self.send(req).await?.object()?;
        serde_json::from_value(value)
            .map_err(|_| Other("The service returned incomplete or unexpected data.".into()))
    }
    pub async fn upload(&self, req: RequestBuilder) -> Response<()> {
        self.send(req).await?.uploaded()
    }
    pub async fn create(&self, p: Platform, photo: bool, req: RequestBuilder) -> Response<String> {
        match self.send(req).await {
            Ok(reply) => reply.created(p, photo),
            Err(e @ Unauthorized) | Err(e @ Rejected(_)) => Err(e),
            Err(_) => Err(Uncertain),
        }
    }
}

pub(crate) struct Reply {
    status: u16,
    data: Option<Value>,
    id: Option<String>,
}
#[derive(serde::Deserialize)]
struct PostId {
    id: String,
}
#[derive(serde::Deserialize)]
struct PagePhoto {
    post_id: Option<String>,
    id: Option<String>,
}
#[derive(serde::Deserialize)]
struct GraphError {
    error: GraphCode,
}
#[derive(serde::Deserialize)]
struct GraphCode {
    code: u32,
}

// RC-01 / RC-03. Validate the provider's confirmation independently of
// whether a public permalink is available (notably for Instagram).
pub(crate) fn valid_post_id(p: Platform, id: &str) -> bool {
    if id.len() > 256 {
        return false;
    }
    let numeric = |s: &str| {
        s.starts_with(|c: char| matches!(c, '1'..='9')) && s.bytes().all(|c| c.is_ascii_digit())
    };
    match p {
        X | Instagram => numeric(id),
        Facebook => {
            numeric(id)
                || id
                    .split_once('_')
                    .is_some_and(|(page, post)| numeric(page) && numeric(post))
        }
        LinkedIn => ["urn:li:share:", "urn:li:ugcPost:", "urn:li:activity:"]
            .iter()
            .any(|prefix| id.strip_prefix(prefix).is_some_and(numeric)),
    }
}

impl Reply {
    pub fn created(self, p: Platform, photo: bool) -> Response<String> {
        if !matches!(self.status, 200 | 201) {
            return Err(Uncertain);
        }
        let json = self.data.unwrap_or_default();
        let id = match p {
            LinkedIn if self.status == 201 => self.id,
            LinkedIn => None,
            X => serde_json::from_value::<Data<PostId>>(json)
                .ok()
                .map(|t| t.data.id),
            Facebook if photo => serde_json::from_value::<PagePhoto>(json)
                .ok()
                .and_then(|v| v.post_id.or(v.id)),
            Facebook | Instagram => serde_json::from_value::<PostId>(json).ok().map(|v| v.id),
        };
        id.filter(|s| valid_post_id(p, s)).ok_or(Uncertain)
    }
    pub fn object(self) -> Response<Value> {
        self.data
            .ok_or_else(|| Other("The service returned an empty response.".into()))
    }
    pub fn uploaded(self) -> Response<()> {
        match self.status {
            200 | 201 | 204 => Ok(()),
            _ => Err(Other("LinkedIn did not confirm the upload.".into())),
        }
    }
    pub fn decode(status: u16, bytes: &[u8], id: Option<String>) -> Response<Self> {
        if (200..300).contains(&status) {
            let data = if bytes.is_empty() {
                None
            } else {
                let v: Value = serde_json::from_slice(bytes)
                    .map_err(|_| Other("Malformed service response.".into()))?;
                if !v.is_object() || v.get("error").is_some() || v.get("errors").is_some() {
                    return Err(Other("The service did not confirm the request.".into()));
                }
                Some(v)
            };
            return Ok(Self { status, data, id });
        }
        // Do not display server-provided tokens, signed upload URLs or other secrets.
        match status {
            400 if serde_json::from_slice::<Value>(bytes)
                .is_ok_and(|v| v.get("error").and_then(Value::as_str) == Some("invalid_grant")) =>
            {
                Err(InvalidGrant)
            }
            401 => Err(Unauthorized),
            408 | 409 | 499 => Err(Other(format!("Service response HTTP {status}."))),
            429 => Err(Rejected("Rate limited. Wait before trying again.".into())),
            400..=499
                if serde_json::from_slice::<GraphError>(bytes)
                    .is_ok_and(|e| e.error.code == 190) =>
            {
                Err(Unauthorized)
            }
            400..=499 => Err(Rejected(format!(
                "Request rejected (HTTP {status}). Check the account permissions and content."
            ))),
            _ => Err(Other(format!(
                "Unexpected service response (HTTP {status})."
            ))),
        }
    }
}
impl Api {
    pub async fn verify(
        &self,
        p: Platform,
        auth: &Credential,
        organization: Option<&str>,
    ) -> Response<Profile> {
        if !token_ok(&auth.token) {
            return Err(Rejected(
                "Paste only the access token, without spaces.".into(),
            ));
        }
        let endpoint = match p {
            X => format!("{TW}/users/me"),
            Facebook => format!("{FB}/me?fields=id,name,category"),
            Instagram => format!("{IG}/me?fields=user_id,username"),
            LinkedIn => match organization {
                Some(id) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
                    format!("{LI}/rest/organizations/{id}")
                }
                Some(_) => return Err(Rejected("Enter the numeric organization ID.".into())),
                None => format!("{LI}/v2/userinfo"),
            },
        };
        let req = self.http.get(endpoint).bearer_auth(&auth.token);
        let (id, name, handle) = match p {
            X => {
                let Data { data: u }: Data<XUser> = self.request(req).await?;
                (u.id, u.name, Some(u.username))
            }
            Facebook => {
                let page: Page = self.request(req).await?;
                if page.category.is_none_or(|s| s.trim().is_empty()) {
                    return Err(Rejected("Connect a Facebook Page.".into()));
                }
                (page.id.value(), page.name, None)
            }
            Instagram => {
                let u: InstagramUser = self.request(req).await?;
                (u.user_id.value(), u.username.clone(), Some(u.username))
            }
            LinkedIn => {
                if let Some(org) = organization {
                    let page: Organization = self.request(li_headers(req)).await?;
                    let id = page.id.value();
                    if id != org {
                        return Err(Rejected("LinkedIn Page mismatch.".into()));
                    }
                    (id, page.localized_name, None)
                } else {
                    let person: Person = self.request(req).await?;
                    (person.sub, person.name, None)
                }
            }
        };
        if id.trim().is_empty()
            || name.trim().is_empty()
            || handle.as_ref().is_some_and(|s| s.trim().is_empty())
        {
            return Err(Other("The provider returned an incomplete account.".into()));
        }
        Ok(Profile {
            id,
            name,
            handle,
            organization: p == LinkedIn && organization.is_some(),
        })
    }
    pub async fn exchange(
        &self,
        p: Platform,
        client_id: &str,
        mut fields: Vec<(&str, &str)>,
    ) -> Response<Credential> {
        let endpoint = match p {
            X => "https://api.x.com/2/oauth2/token",
            LinkedIn => "https://www.linkedin.com/oauth/v2/accessToken",
            _ => return Err(Rejected("This channel requires a token.".into())),
        };
        let mut params: Vec<(String, String)> = fields
            .drain(..)
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
        params.push(("client_id".into(), client_id.into()));
        let data: Tokens = self.request(self.http.post(endpoint).form(&params)).await?;
        if !token_ok(&data.access_token)
            || data.refresh_token.as_ref().is_some_and(|s| !token_ok(s))
        {
            return Err(Other("Invalid token response.".into()));
        }
        Ok(Credential {
            token: data.access_token,
            client_id: Some(client_id.into()),
            refresh: data.refresh_token,
            expires: data.expires_in.map(|s| now() + s),
            identity: None,
        })
    }
    pub async fn check(
        &self,
        p: Platform,
        auth: Credential,
        organization: Option<&str>,
        persist: impl Fn(&Credential) -> crate::store::Result<()>,
    ) -> Response<(Profile, Credential)> {
        let expired = auth.expires.is_some_and(|t| t < now() + 90.);
        if !expired {
            match self.verify(p, &auth, organization).await {
                Ok(profile) => return Ok((profile, auth)),
                Err(Unauthorized) if p == X && auth.refresh.is_some() => {}
                Err(e) => return Err(e),
            }
        }
        let (X, Some(refresh), Some(id)) = (p, auth.refresh.as_deref(), auth.client_id.as_deref())
        else {
            return Err(Unauthorized);
        };
        let mut renewed = self
            .exchange(
                X,
                id,
                vec![("grant_type", "refresh_token"), ("refresh_token", refresh)],
            )
            .await
            .map_err(|error| match error {
                InvalidGrant | Unauthorized => {
                    Rejected("X renewal was rejected. Reconnect X in Manage channels.".into())
                }
                Other(_) => Other(
                    "X renewal could not finish. Check your connection and try again later.".into(),
                ),
                other => other,
            })?;
        if renewed.refresh.is_none() {
            renewed.refresh = Some(refresh.into())
        }
        renewed.identity = auth.identity.clone();
        // The previous refresh token may already have been invalidated.
        persist(&renewed).map_err(Other)?;
        let profile = self.verify(X, &renewed, None).await?;
        if auth.identity.is_some_and(|id| id != profile.identity()) {
            return Err(Rejected(
                "The refresh token belongs to another X account.".into(),
            ));
        }
        Ok((profile, renewed))
    }
}

#[cfg(test)]
mod image_host_tests {
    use super::*;
    #[test]
    fn instagram_requires_only_public_results() {
        let public = "93.184.216.34:443".parse().unwrap();
        let private = "192.168.2.10:443".parse().unwrap();
        assert!(public_addresses(&[public]).is_ok());
        assert!(public_addresses(&[private, public]).is_err());
        assert!(public_addresses(&[]).is_err());
        for host in [
            "localhost.",
            "files.local",
            "gallery",
            "sub.localhost",
            "192.168.1.1",
            "10.0.1.1",
            "127.1",
            "169.254.1.2",
            "100.64.0.1",
            "[::1]",
            "[fc00::1]",
            "[fe80::1]",
            "[::ffff:127.0.0.1]",
        ] {
            assert!(
                instagram_url(&format!("https://{host}/i.jpg")).is_err(),
                "{host}"
            );
        }
        for host in [
            "images.example.org",
            "93.184.216.34",
            "[2606:4700:4700::1111]",
        ] {
            assert!(instagram_url(&format!("https://{host}/i.jpg")).is_ok());
        }
    }
}
