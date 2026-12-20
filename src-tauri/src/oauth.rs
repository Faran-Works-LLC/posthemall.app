use crate::{
    api::{Api, token_ok},
    store::{Credential, Platform, Result},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::{Duration, timeout},
};
use url::Url;
use uuid::Uuid;

const MAX_HEADERS: usize = 16384;
async fn callback(stream: &mut (impl AsyncRead + Unpin), state: &str) -> Option<Result<String>> {
    let mut buf = Vec::new();
    let mut chunk = [0; 1024];
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 || buf.len() + n > MAX_HEADERS {
            return None;
        }
        let start = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if buf[start..].windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    let line = std::str::from_utf8(&buf).ok()?.lines().next()?;
    let parts: Vec<_> = line.split(' ').collect();
    if parts.len() != 3
        || parts[0] != "GET"
        || !parts[1].starts_with("/callback?")
        || !parts[2].starts_with("HTTP/1.")
    {
        return None;
    }
    let url = Url::parse(&format!("http://127.0.0.1{}", parts[1])).ok()?;
    if url.fragment().is_some() {
        return None;
    }
    let values = |k: &str| {
        url.query_pairs()
            .filter(|(key, _)| key == k)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>()
    };
    if values("state") != [state] {
        return None;
    }
    let codes = values("code");
    if !values("error").is_empty() {
        return codes
            .is_empty()
            .then(|| Err("Sign-in declined. Check your app permissions.".into()));
    }
    if codes.len() != 1 || codes[0].is_empty() {
        return None;
    }
    Some(Ok(codes[0].clone()))
}
pub async fn authorize(api: &Api, p: Platform, client_id: &str) -> Result<Credential> {
    if !token_ok(client_id) {
        return Err("Enter your public OAuth client ID.".into());
    }
    let (endpoint, scope, port) = match p {
        Platform::X => (
            "https://x.com/i/oauth2/authorize",
            "tweet.read tweet.write users.read media offline.access",
            48761,
        ),
        Platform::LinkedIn => (
            "https://www.linkedin.com/oauth/native-pkce/authorization",
            "openid profile w_member_social",
            0,
        ),
        _ => return Err("Browser sign-in is unavailable for this account.".into()),
    };
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|_| "Cannot open the local sign-in callback. Close other sign-in windows.")?;
    let redirect = format!(
        "http://127.0.0.1:{}/callback",
        listener.local_addr().map_err(|e| e.to_string())?.port()
    );
    let state = Uuid::new_v4().to_string();
    let verifier = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let url = Url::parse_with_params(
        endpoint,
        &[
            ("response_type", "code"),
            ("client_id", client_id),
            ("scope", scope),
            ("redirect_uri", &redirect),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ],
    )
    .map_err(|e| e.to_string())?;
    open::that_detached(url.as_str().replace('+', "%20"))
        .map_err(|_| "Cannot open your browser.")?;
    const RESPONSE: &str = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/plain\r\n",
        "Cache-Control: no-store\r\n",
        "Connection: close\r\n\r\n",
        "Return to Post Them all to finish connecting. You can close this tab."
    );
    let code = timeout(Duration::from_secs(180), async {
        loop {
            let (mut stream, _) = listener
                .accept()
                .await
                .map_err(|_| "Sign-in callback failed.")?;
            let reply = timeout(Duration::from_secs(4), callback(&mut stream, &state)).await;
            if let Ok(Some(result)) = reply {
                let _ = stream.write_all(RESPONSE.as_bytes()).await;
                return result;
            }
        }
    })
    .await
    .map_err(|_| "Sign-in timed out.")??;
    drop(listener);
    api.exchange(
        p,
        client_id,
        vec![
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("code_verifier", &verifier),
            ("redirect_uri", &redirect),
        ],
    )
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn fragmented_callback() {
        let (mut w, mut r) = tokio::io::duplex(1);
        let (sent, got) = tokio::join!(
            w.write_all(
                b"GET /callback?code=a%2Bb%3D&state=test HTTP/1.1\r\nHost: localhost\r\n\r\n"
            ),
            callback(&mut r, "test")
        );
        sent.unwrap();
        assert_eq!(got.unwrap().unwrap(), "a+b=");
        for q in [
            "state=bad&code=x",
            "state=test&state=duplicate&code=x",
            "code=a",
            "state=test&code=a&code=b",
        ] {
            let data = format!("GET /callback?{q} HTTP/1.1\r\n\r\n");
            assert!(callback(&mut data.as_bytes(), "test").await.is_none());
        }
    }
}
