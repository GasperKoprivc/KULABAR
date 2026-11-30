use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Mutex as AsyncMutex;

const SERVICE: &str = "KULABAR";
const UNAVAILABLE: &str = "Windows Credential Manager is unavailable.";
const CONNECT: &str = "Connect this provider in Settings → Connections.";
const INTERACTIVE: &str = "Open Settings → Connections to manage credentials.";

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Service {
    pub id: &'static str,
    name: &'static str,
    aux: &'static str,
    oauth: bool,
}

macro_rules! source {
    ($id:literal,$name:literal) => {
        Service {
            id: $id,
            name: $name,
            aux: "",
            oauth: false,
        }
    };
    ($id:literal,$name:literal,$aux:literal) => {
        Service {
            id: $id,
            name: $name,
            aux: $aux,
            oauth: false,
        }
    };
}
pub const SERVICES: &[Service] = &[
    source!("github", "GitHub"),
    source!("linear", "Linear"),
    source!("supabase", "Supabase"),
    source!("vercel", "Vercel"),
    source!("netlify", "Netlify"),
    source!("cloudflare", "Cloudflare"),
    source!("sentry", "Sentry"),
    source!("uptimerobot", "UptimeRobot"),
    source!("wakatime", "WakaTime"),
    source!("plausible", "Plausible"),
    source!("umami", "Umami", "Server HTTPS URL (empty for Umami Cloud)"),
    source!("dub", "Dub"),
    source!("posthog", "PostHog", "Region (us or eu)"),
    source!("stripe", "Stripe"),
    source!("shopify", "Shopify", "Your *.myshopify.com store"),
    source!("lemon", "Lemon Squeezy"),
    source!("polar", "Polar"),
    source!("paddle", "Paddle"),
    source!("youtube", "YouTube Data API"),
    source!("instagram", "Instagram Professional"),
    source!("tiktok", "TikTok"),
    source!("x", "X API"),
    source!("openrouter", "OpenRouter management key"),
    source!("twitch", "Twitch", "Client ID"),
    source!("alphavantage", "Alpha Vantage"),
    source!("gmail-imap", "Gmail app password", "Gmail address"),
    source!("todoist", "Todoist"),
    Service {
        id: "google",
        name: "Google Calendar & Analytics",
        aux: "Desktop OAuth client ID",
        oauth: true,
    },
    Service {
        id: "microsoft",
        name: "Outlook & Microsoft To Do",
        aux: "Public app client ID",
        oauth: true,
    },
];

pub fn service(id: &str) -> Result<Service, &'static str> {
    SERVICES
        .iter()
        .find(|service| service.id == id)
        .copied()
        .ok_or("Unknown connection.")
}

#[derive(Serialize, Deserialize)]
pub struct Credential {
    pub secret: String,
    #[serde(default)]
    pub auxiliary: String,
    #[serde(default)]
    refresh: String,
    #[serde(default)]
    expires: u64,
    #[serde(default)]
    client_secret: String,
}
const CHUNK: usize = 1500;
const MAX_PARTS: usize = 12;

fn entry(id: &str) -> Result<keyring::Entry, &'static str> {
    keyring::Entry::new(SERVICE, id).map_err(|_| UNAVAILABLE)
}
fn marker(id: &str) -> Result<Option<(u8, usize)>, &'static str> {
    service(id)?;
    match entry(id)?.get_secret() {
        Ok(data)
            if data.len() == 2 && data[0] <= 1 && (1..=MAX_PARTS).contains(&(data[1] as usize)) =>
        {
            Ok(Some((data[0], data[1] as usize)))
        }
        Ok(_) => Err("This connection needs to be saved again."),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(UNAVAILABLE),
    }
}
fn chunk(id: &str, slot: u8, index: usize) -> Result<keyring::Entry, &'static str> {
    entry(&format!("{id}/{slot}/{index}"))
}
fn persist(id: &str, value: &Credential) -> Result<(), &'static str> {
    let bytes = serde_json::to_vec(value).map_err(|_| UNAVAILABLE)?;
    let parts = bytes.len().div_ceil(CHUNK);
    if !(1..=MAX_PARTS).contains(&parts) {
        return Err("The provider credential exceeds Windows storage limits.");
    }
    let old = marker(id)?;
    let slot = old.map_or(0, |(slot, _)| 1 - slot);
    for (index, bytes) in bytes.chunks(CHUNK).enumerate() {
        chunk(id, slot, index)?
            .set_secret(bytes)
            .map_err(|_| "Windows could not save these credentials.")?;
    }
    entry(id)?
        .set_secret(&[slot, parts as u8])
        .map_err(|_| "Windows could not save these credentials.")?;
    if let Some((slot, count)) = old {
        for index in 0..count {
            if let Ok(chunk) = chunk(id, slot, index) {
                let _ = chunk.delete_credential();
            }
        }
    }
    Ok(())
}
fn stored(id: &str) -> Result<Option<Credential>, &'static str> {
    let Some((slot, count)) = marker(id)? else {
        return Ok(None);
    };
    let mut bytes = Vec::with_capacity(count * CHUNK);
    for index in 0..count {
        bytes.extend(
            chunk(id, slot, index)?
                .get_secret()
                .map_err(|_| "This connection needs to be saved again.")?,
        );
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| "This connection needs to be saved again.")
}
fn delete(id: &str) -> Result<(), &'static str> {
    service(id)?;
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(_) => return Err(UNAVAILABLE),
    }
    for slot in 0..=1 {
        for index in 0..MAX_PARTS {
            if let Ok(entry) = chunk(id, slot, index) {
                let _ = entry.delete_credential();
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Connections {
    generation: AtomicU64,
    auth: AsyncMutex<()>,
    limits: Mutex<HashMap<&'static str, Instant>>,
}

impl Connections {
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }
    fn changed(&self, app: &AppHandle) {
        let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = app.emit("connections-changed", generation);
    }
    pub async fn credential(
        &self,
        client: &reqwest::Client,
        id: &str,
    ) -> Result<Credential, &'static str> {
        let service = service(id)?;
        let _guard = self.auth.lock().await;
        if !service.oauth {
            return stored(id)?.ok_or(CONNECT);
        }
        let mut credential = stored(id)?.ok_or(CONNECT)?;
        if credential.expires == 0
            || credential.expires > crate::productivity::now_ms() / 1_000 + 60
        {
            return Ok(credential);
        }
        if credential.refresh.is_empty() {
            return Err("Sign in again in Settings → Connections.");
        }
        let (_, url, _) = oauth_endpoints(id)?;
        let mut fields = vec![
            ("grant_type", "refresh_token"),
            ("client_id", &credential.auxiliary),
            ("refresh_token", &credential.refresh),
        ];
        if !credential.client_secret.is_empty() {
            fields.push(("client_secret", &credential.client_secret));
        }
        let response = token(client, url, &fields).await?;
        credential.secret = response.access_token;
        if let Some(refresh) = response.refresh_token {
            credential.refresh = refresh;
        }
        credential.expires =
            crate::productivity::now_ms() / 1_000 + response.expires_in.unwrap_or(3600);
        persist(id, &credential)?;
        Ok(credential)
    }
    pub async fn permit(&self, source: &'static str) -> Result<(), &'static str> {
        let wait = {
            let mut limits = self
                .limits
                .lock()
                .map_err(|_| "Connection scheduler is unavailable.")?;
            let now = Instant::now();
            let at = limits.get(source).copied().unwrap_or(now).max(now);
            let wait = at - now;
            if wait > Duration::from_secs(2) {
                return Err("Provider rate limit is active. Retrying later.");
            }
            limits.insert(source, at + Duration::from_millis(110));
            wait
        };
        if wait > Duration::ZERO {
            tokio::time::sleep(wait).await;
        }
        Ok(())
    }
    pub fn backoff(&self, source: &'static str, seconds: u64) {
        if let Ok(mut limits) = self.limits.lock() {
            limits.insert(
                source,
                Instant::now() + Duration::from_secs(seconds.clamp(10, 3600)),
            );
        }
    }
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    #[serde(flatten)]
    service: Service,
    connected: bool,
}

fn interactive(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "settings" {
        Ok(())
    } else {
        Err(INTERACTIVE.into())
    }
}
#[tauri::command]
pub async fn list_connections(window: tauri::WebviewWindow) -> Result<Vec<Status>, String> {
    interactive(&window)?;
    tauri::async_runtime::spawn_blocking(|| {
        SERVICES
            .iter()
            .map(|service| Status {
                service: *service,
                connected: marker(service.id).ok().flatten().is_some(),
            })
            .collect()
    })
    .await
    .map_err(|_| UNAVAILABLE.into())
}
#[tauri::command]
pub async fn save_connection(
    window: tauri::WebviewWindow,
    app: AppHandle,
    source: String,
    token: String,
    auxiliary: String,
) -> Result<(), String> {
    interactive(&window)?;
    let service = service(&source).map_err(str::to_owned)?;
    if service.oauth {
        return Err("Use browser sign-in for this connection.".into());
    }
    let secret = token.trim().to_owned();
    let auxiliary = auxiliary.trim().to_owned();
    if secret.is_empty() || secret.len() > 6000 || auxiliary.len() > 240 {
        return Err("Check the token or account field length.".into());
    }
    if matches!(service.id, "shopify" | "twitch" | "gmail-imap") && auxiliary.is_empty() {
        return Err("Fill in the account field for this provider.".into());
    }
    let credentials = Credential {
        secret,
        auxiliary,
        refresh: String::new(),
        expires: 0,
        client_secret: String::new(),
    };
    let connections = app.state::<Connections>();
    let _guard = connections.auth.lock().await;
    tauri::async_runtime::spawn_blocking(move || persist(service.id, &credentials))
        .await
        .map_err(|_| UNAVAILABLE.to_string())?
        .map_err(str::to_owned)?;
    connections.changed(&app);
    Ok(())
}
#[tauri::command]
pub async fn remove_connection(
    window: tauri::WebviewWindow,
    app: AppHandle,
    source: String,
) -> Result<(), String> {
    interactive(&window)?;
    let connections = app.state::<Connections>();
    let _guard = connections.auth.lock().await;
    tauri::async_runtime::spawn_blocking(move || delete(&source))
        .await
        .map_err(|_| UNAVAILABLE.to_string())?
        .map_err(str::to_owned)?;
    connections.changed(&app);
    Ok(())
}

fn oauth_endpoints(id: &str) -> Result<(&'static str, &'static str, &'static str), &'static str> {
    match id {
        "google" => Ok((
            "https://accounts.google.com/o/oauth2/v2/auth",
            "https://oauth2.googleapis.com/token",
            "https://www.googleapis.com/auth/calendar.readonly https://www.googleapis.com/auth/analytics.readonly",
        )),
        "microsoft" => Ok((
            "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            "offline_access Mail.ReadBasic Calendars.Read Tasks.Read",
        )),
        _ => Err("This provider does not use browser sign-in."),
    }
}
#[derive(Deserialize)]
struct Token {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}
async fn token(
    client: &reqwest::Client,
    url: &str,
    fields: &[(&str, &str)],
) -> Result<Token, &'static str> {
    client.post(url).form(fields).send().await.map_err(|_|"The sign-in service is offline.")?
        .error_for_status().map_err(|_|"The provider rejected the authorization. Check the desktop app registration and sign in again.")?
        .json().await.map_err(|_|"The provider returned an invalid token response.")
}

fn random() -> Result<String, &'static str> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Secure random numbers are unavailable.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn reply(stream: &mut TcpStream, success: bool) {
    let body = if success {
        "Authorization received. Return to KULABAR."
    } else {
        "This authorization could not be accepted."
    };
    let code = if success { "200 OK" } else { "400 Bad Request" };
    let _ = write!(
        stream,
        "HTTP/1.1 {code}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
fn query_callback(request: &str, expected: &str) -> Option<Result<String, &'static str>> {
    let mut line = request.lines().next()?.split_whitespace();
    if line.next()? != "GET" {
        return None;
    }
    let target = line.next()?;
    if !target.starts_with("/oauth?") {
        return None;
    }
    let url = reqwest::Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let pairs: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    if pairs.get("state").map(String::as_str) != Some(expected) {
        return None;
    }
    Some(
        pairs
            .get("code")
            .cloned()
            .ok_or("Browser authorization was declined."),
    )
}
fn callback(listener: TcpListener, expected: &str) -> Result<String, &'static str> {
    listener
        .set_nonblocking(true)
        .map_err(|_| "Could not start the loopback callback.")?;
    let until = Instant::now() + Duration::from_secs(180);
    while Instant::now() < until {
        match listener.accept() {
            Ok((mut stream, address)) if address.ip().is_loopback() => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
                let mut bytes = [0u8; 8192];
                let mut size = 0;
                while size < bytes.len() {
                    let Ok(read) = stream.read(&mut bytes[size..]) else {
                        break;
                    };
                    if read == 0 {
                        break;
                    }
                    size += read;
                    if bytes[..size].windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
                if let Ok(request) = std::str::from_utf8(&bytes[..size]) {
                    if let Some(result) = query_callback(request, expected) {
                        reply(&mut stream, result.is_ok());
                        return result;
                    }
                }
                reply(&mut stream, false);
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(75))
            }
            Err(_) => return Err("The local authorization callback failed."),
        }
    }
    Err("Browser sign-in timed out.")
}
#[tauri::command]
pub async fn connect_oauth(
    window: tauri::WebviewWindow,
    app: AppHandle,
    source: String,
    client_id: String,
    client_secret: Option<String>,
) -> Result<(), String> {
    interactive(&window)?;
    let (authorize, exchange, scopes) = oauth_endpoints(&source).map_err(str::to_owned)?;
    let id = client_id.trim().to_owned();
    let secret = client_secret.unwrap_or_default().trim().to_owned();
    if id.is_empty() || id.len() > 240 || secret.len() > 240 {
        return Err("Enter the client ID from the provider's desktop app registration.".into());
    }
    let listener =
        TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "Could not open a loopback port.")?;
    let port = listener
        .local_addr()
        .map_err(|_| "Could not open a loopback port.")?
        .port();
    let host = if source == "microsoft" {
        "localhost"
    } else {
        "127.0.0.1"
    };
    let redirect = format!("http://{host}:{port}/oauth");
    let nonce = random().map_err(str::to_owned)?;
    let verifier = random().map_err(str::to_owned)?;
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = reqwest::Url::parse(authorize).map_err(|_| "Invalid sign-in address.")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", id.as_str()),
        ("response_type", "code"),
        ("redirect_uri", redirect.as_str()),
        ("scope", scopes),
        ("state", nonce.as_str()),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
    ]);
    if source == "google" {
        url.query_pairs_mut()
            .append_pair("access_type", "offline")
            .append_pair("prompt", "consent");
    }
    let address = url.to_string();
    let code = tauri::async_runtime::spawn_blocking(move || {
        crate::providers::open_authorization(&address)?;
        callback(listener, &nonce)
    })
    .await
    .map_err(|_| "Browser sign-in failed.")?
    .map_err(str::to_owned)?;
    let mut fields = vec![
        ("grant_type", "authorization_code"),
        ("client_id", id.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("code", code.as_str()),
        ("code_verifier", verifier.as_str()),
    ];
    if !secret.is_empty() {
        fields.push(("client_secret", secret.as_str()));
    }
    let response = token(
        app.state::<crate::providers::Providers>().client(),
        exchange,
        &fields,
    )
    .await
    .map_err(str::to_owned)?;
    let credentials = Credential {
        secret: response.access_token,
        auxiliary: id,
        refresh: response.refresh_token.unwrap_or_default(),
        expires: crate::productivity::now_ms() / 1_000 + response.expires_in.unwrap_or(3600),
        client_secret: secret,
    };
    let connections = app.state::<Connections>();
    let _guard = connections.auth.lock().await;
    persist(&source, &credentials).map_err(str::to_owned)?;
    connections.changed(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loopback_requires_path_and_state() {
        assert!(query_callback("GET /oauth?code=bad&state=wrong HTTP/1.1\r\n", "nonce").is_none());
        assert!(query_callback("GET /favicon.ico HTTP/1.1\r\n", "nonce").is_none());
        assert_eq!(
            query_callback("GET /oauth?code=accepted&state=nonce HTTP/1.1\r\n", "nonce")
                .unwrap()
                .unwrap(),
            "accepted"
        );
    }
}
