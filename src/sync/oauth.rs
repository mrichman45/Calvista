//! OAuth 2.0 authorization-code flow with PKCE and a loopback redirect, as
//! used by desktop apps for Google and Microsoft sign-in.

use base64::Engine;
use rand::Rng;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Debug, Clone)]
pub struct Provider {
    pub auth_url: &'static str,
    pub token_url: &'static str,
    pub scope: &'static str,
    /// Scope to ask for when refreshing (Microsoft); empty = same as granted.
    pub refresh_scope: &'static str,
    pub redirect_host: &'static str,
    pub extra: &'static [(&'static str, &'static str)],
}

pub const GOOGLE: Provider = Provider {
    auth_url: "https://accounts.google.com/o/oauth2/v2/auth",
    token_url: "https://oauth2.googleapis.com/token",
    scope: "https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/tasks openid email",
    refresh_scope: "",
    redirect_host: "127.0.0.1",
    extra: &[("access_type", "offline"), ("prompt", "consent")],
};

pub const MICROSOFT: Provider = Provider {
    auth_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
    token_url: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
    scope: "offline_access User.Read Calendars.ReadWrite Tasks.ReadWrite",
    refresh_scope: "offline_access User.Read Calendars.ReadWrite",
    redirect_host: "localhost",
    extra: &[("prompt", "select_account")],
};

#[derive(Debug, Clone, Deserialize)]
pub struct TokenResponse {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
}

#[derive(Debug)]
pub struct Pending {
    listener: std::net::TcpListener,
    /// Also listen on IPv6 loopback: browsers may resolve "localhost" to ::1.
    listener6: Option<std::net::TcpListener>,
    verifier: String,
    state: String,
    redirect: String,
    provider: Provider,
    client_id: String,
    client_secret: String,
}

fn random_string(n: usize) -> String {
    const CH: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
    let mut r = rand::thread_rng();
    (0..n).map(|_| CH[r.gen_range(0..CH.len())] as char).collect()
}

/// Opens a loopback listener and builds the browser URL.
pub fn begin(provider: Provider, client_id: &str, client_secret: &str) -> anyhow::Result<(String, Pending)> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let listener6 = std::net::TcpListener::bind(("::1", port)).ok();
    let redirect = format!("http://{}:{}", provider.redirect_host, port);
    let verifier = random_string(64);
    let challenge = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = random_string(24);
    let mut params: Vec<(&str, &str)> = vec![
        ("client_id", client_id),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", provider.scope),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
    ];
    params.extend_from_slice(provider.extra);
    let url = url::Url::parse_with_params(provider.auth_url, &params)?.to_string();
    Ok((
        url,
        Pending {
            listener,
            listener6,
            verifier,
            state,
            redirect,
            provider,
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
        },
    ))
}

const PAGE: &str = "<!doctype html><meta charset=utf-8><title>Calvista</title><body style=\"font-family:sans-serif;text-align:center;padding-top:15vh\"><h2>Signed in</h2><p>You can close this tab and return to Calvista.</p>";

/// Waits for the browser redirect and exchanges the code for tokens.
pub async fn finish(p: Pending) -> anyhow::Result<TokenResponse> {
    p.listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(p.listener)?;
    let listener6 = match p.listener6 {
        Some(l) => {
            l.set_nonblocking(true)?;
            Some(tokio::net::TcpListener::from_std(l)?)
        }
        None => None,
    };
    let code = tokio::time::timeout(std::time::Duration::from_secs(600), async {
        loop {
            let (mut sock, _) = match &listener6 {
                Some(l6) => tokio::select! {
                    r = listener.accept() => r?,
                    r = l6.accept() => r?,
                },
                None => listener.accept().await?,
            };
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await?;
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let path = req.split_whitespace().nth(1).unwrap_or("/").to_string();
            let url = url::Url::parse(&format!("http://localhost{path}"))?;
            let q: std::collections::HashMap<String, String> = url.query_pairs().into_owned().collect();
            if let Some(err) = q.get("error") {
                let _ = sock
                    .write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nSign-in was cancelled.")
                    .await;
                anyhow::bail!("sign-in failed: {err}");
            }
            if let Some(code) = q.get("code") {
                if q.get("state").map(String::as_str) != Some(p.state.as_str()) {
                    anyhow::bail!("sign-in state mismatch");
                }
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    PAGE.len(),
                    PAGE
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                return Ok::<String, anyhow::Error>(code.clone());
            }
            let _ = sock
                .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n")
                .await;
        }
    })
    .await
    .map_err(|_| anyhow::anyhow!("sign-in timed out"))??;

    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &p.redirect),
        ("client_id", &p.client_id),
        ("code_verifier", &p.verifier),
    ];
    if !p.client_secret.is_empty() {
        form.push(("client_secret", &p.client_secret));
    }
    if p.provider.redirect_host == "localhost" {
        form.push(("scope", p.provider.scope));
    }
    let resp = super::http().post(p.provider.token_url).form(&form).send().await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        anyhow::bail!("token exchange failed ({status}): {body}");
    }
    Ok(serde_json::from_str(&body)?)
}

/// Trades a refresh token for an access token. Returns the access token and
/// a rotated refresh token if the provider sent one.
pub async fn refresh(
    provider: &Provider,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> anyhow::Result<TokenResponse> {
    refresh_with_scope(provider, client_id, client_secret, refresh_token, provider.refresh_scope).await
}

pub async fn refresh_with_scope(
    provider: &Provider,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    scope: &str,
) -> anyhow::Result<TokenResponse> {
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", client_id),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret));
    }
    if !scope.is_empty() {
        form.push(("scope", scope));
    }
    let resp = super::http().post(provider.token_url).form(&form).send().await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        anyhow::bail!("could not refresh sign-in ({status}): {body}. Remove and re-add the account.");
    }
    Ok(serde_json::from_str(&body)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_flow() {
        // Mock token endpoint
        let tok = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let tok_url: &'static str = Box::leak(format!("http://{}/token", tok.local_addr().unwrap()).into_boxed_str());
        tokio::spawn(async move {
            let (mut s, _) = tok.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let n = s.read(&mut buf).await.unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(req.contains("code=THECODE"), "{req}");
            assert!(req.contains("code_verifier="));
            let body = r#"{"access_token":"AT","refresh_token":"RT"}"#;
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
            s.write_all(resp.as_bytes()).await.unwrap();
        });
        let provider = Provider { token_url: tok_url, ..GOOGLE };
        let (url, pending) = begin(provider, "cid", "secret").unwrap();
        assert!(url.contains("code_challenge_method=S256"));
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<String, String> = parsed.query_pairs().into_owned().collect();
        let redirect = q["redirect_uri"].clone();
        let state = q["state"].clone();
        let browser = tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            // favicon request first, then the real redirect
            let _ = reqwest::Client::builder().no_proxy().build().unwrap().get(format!("{redirect}/favicon.ico")).send().await;
            let r = reqwest::Client::builder().no_proxy().build().unwrap()
                .get(format!("{redirect}/?code=THECODE&state={state}")).send().await.unwrap();
            r.text().await.unwrap()
        });
        let t = finish(pending).await.unwrap();
        assert_eq!(t.access_token, "AT");
        assert_eq!(t.refresh_token.as_deref(), Some("RT"));
        assert!(browser.await.unwrap().contains("Signed in"));
    }
}
