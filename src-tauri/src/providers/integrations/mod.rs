mod analytics;
mod finance;
mod public;
mod work;

use crate::{
    connections::{self, Connections, Credential},
    widgets::Fields,
};
use reqwest::{Client, RequestBuilder, Response, Url};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::{AppHandle, Manager, State, WebviewWindow};

pub const INVALID: &str = "The provider returned an unexpected response.";
pub const OFFLINE: &str = "The provider is offline.";
pub const CONFIGURE: &str = "Open the widget settings and enter its account or project details.";

pub fn source(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "crypto" | "crypto-chart" => "coingecko",
        "currency" => "frankfurter",
        "hacker-news" => "hacker-news",
        "rss" => "rss",
        "internet-status" | "public-ip" => "network",
        "github-public"
        | "github-activity"
        | "github-overview"
        | "github-notifications"
        | "github-actions" => "github",
        "linear" => "linear",
        "supabase" => "supabase",
        "vercel" => "vercel",
        "netlify" => "netlify",
        "cloudflare" => "cloudflare",
        "sentry" => "sentry",
        "uptime-monitor" => "uptimerobot",
        "docker" => "docker",
        "wakatime" => "wakatime",
        "npm-downloads" => "npm",
        "pypi-downloads" => "pypistats",
        "plausible" => "plausible",
        "umami" => "umami",
        "dub" => "dub",
        "ga4" | "google-calendar" => "google",
        "posthog" => "posthog",
        "stripe" | "stripe-chart" => "stripe",
        "shopify" | "shopify-chart" => "shopify",
        "lemon" | "lemon-chart" => "lemon",
        "polar" | "polar-chart" => "polar",
        "paddle" | "paddle-chart" => "paddle",
        "youtube" => "youtube",
        "instagram-followers" => "instagram",
        "tiktok-followers" => "tiktok",
        "x-followers" => "x",
        "api-credits" => "openrouter",
        "twitch" => "twitch",
        "stock" | "stocks-watchlist" => "alphavantage",
        "gmail-unread" => "gmail-imap",
        "outlook-unread" | "outlook-calendar" | "ms-todo" => "microsoft",
        "todoist" => "todoist",
        _ => return None,
    })
}
pub fn needs_credential(kind: &str) -> bool {
    !matches!(
        kind,
        "crypto"
            | "crypto-chart"
            | "currency"
            | "hacker-news"
            | "rss"
            | "internet-status"
            | "public-ip"
            | "github-public"
            | "docker"
            | "npm-downloads"
            | "pypi-downloads"
    )
}
pub fn interval(kind: &str) -> Duration {
    Duration::from_secs(match kind {
        "stock" | "stocks-watchlist" => 7200,
        "npm-downloads" | "pypi-downloads" | "currency" => 3_600,
        "rss" | "crypto" | "crypto-chart" | "hacker-news" | "github-activity" => 600,
        "internet-status" | "docker" => 90,
        _ => 300,
    })
}

pub struct Api<'a> {
    pub client: &'a Client,
    connections: &'a Connections,
    id: &'static str,
}
impl Api<'_> {
    pub async fn response(&self, request: RequestBuilder) -> Result<Response, &'static str> {
        self.connections.permit(self.id).await?;
        let response = request.send().await.map_err(|_| OFFLINE)?;
        let status = response.status();
        if status.as_u16() == 429
            || (status.as_u16() == 403
                && response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|value| value == "0"))
        {
            let wait = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.parse().ok())
                .unwrap_or(120);
            self.connections.backoff(self.id, wait);
            return Err("The provider rate limit was reached. Retrying later.");
        }
        if matches!(status.as_u16(), 401 | 403) {
            return Err(
                "The provider rejected this credential or it lacks the required read access.",
            );
        }
        if !status.is_success() {
            return Err("The provider could not complete the request.");
        }
        Ok(response)
    }

    pub async fn data(&self, request: RequestBuilder) -> Result<Value, &'static str> {
        let bytes = self.bytes(request).await?;
        let json: Value = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        if json
            .get("errors")
            .and_then(Value::as_array)
            .is_some_and(|values| !values.is_empty())
        {
            return Err(
                "The provider could not read these resources. Check connection permissions and widget settings.",
            );
        }
        Ok(json)
    }
    pub async fn bytes(&self, request: RequestBuilder) -> Result<Vec<u8>, &'static str> {
        let mut response = self.response(request).await?;
        const MAX: usize = 6_000_000;
        if response
            .content_length()
            .is_some_and(|size| size > MAX as u64)
        {
            return Err("The provider response was too large.");
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| OFFLINE)? {
            if bytes.len() + chunk.len() > MAX {
                return Err("The provider response was too large.");
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    }
}

pub fn field<'a>(fields: &'a Fields, key: &str) -> Result<&'a str, &'static str> {
    fields
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 1_024)
        .ok_or(CONFIGURE)
}

pub fn endpoint(base: &str, segments: &[&str]) -> Result<Url, &'static str> {
    let mut url = Url::parse(base).map_err(|_| CONFIGURE)?;
    url.path_segments_mut()
        .map_err(|_| CONFIGURE)?
        .pop_if_empty()
        .extend(segments);
    Ok(url)
}
pub fn browser_url(value: &str) -> Result<Url, &'static str> {
    let url = Url::parse(value.trim()).map_err(|_| "Enter a valid web address.")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Use a public HTTP or HTTPS address without credentials.");
    }
    Ok(url)
}

pub fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str().and_then(|value| value.parse::<f64>().ok()))
        .filter(|value| value.is_finite())
}
pub fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}
pub fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
pub fn metric(value: impl serde::Serialize, label: impl serde::Serialize) -> Value {
    json!({"value":value,"label":label})
}
pub fn feed(items: Vec<Value>, label: &str) -> Value {
    json!({"value":items.len(),"label":label,"items":items})
}
pub fn item(
    title: impl serde::Serialize,
    subtitle: impl serde::Serialize,
    url: impl serde::Serialize,
) -> Value {
    json!({"title":title,"subtitle":subtitle,"url":url})
}
pub fn trend(points: Vec<f64>, label: &str, days: usize) -> Value {
    let latest = points.len().saturating_sub(days);
    let previous = latest.saturating_sub(days);
    let current = points[latest..].iter().sum::<f64>();
    let base = points[previous..latest].iter().sum::<f64>();
    let delta = (base.abs() > 0.01).then(|| (current - base) / base.abs() * 100.0);
    json!({"value":current,"label":label,"points":&points[latest..],"delta":delta})
}

pub async fn read(
    client: &Client,
    connections: &Connections,
    kind: &str,
    fields: &Fields,
) -> Result<Value, &'static str> {
    let source = source(kind).ok_or("Unknown integration.")?;
    let api = Api {
        client,
        connections,
        id: source,
    };
    if !needs_credential(kind) {
        return public::read(&api, kind, fields).await;
    }
    let credential = connections.credential(client, source).await?;
    match kind {
        "plausible" | "umami" | "dub" | "ga4" | "posthog" => {
            analytics::read(&api, kind, fields, &credential).await
        }
        "stripe" | "stripe-chart" | "shopify" | "shopify-chart" | "lemon" | "lemon-chart"
        | "polar" | "polar-chart" | "paddle" | "paddle-chart" | "stock" | "stocks-watchlist" => {
            finance::read(&api, kind, fields, &credential).await
        }
        _ => work::read(&api, kind, fields, &credential).await,
    }
}

#[tauri::command]
pub async fn test_connection(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, super::Providers>,
    source: String,
    widget: Option<String>,
    reference: Option<String>,
) -> Result<String, String> {
    if window.label() != "settings" {
        return Err("Open Settings → Connections.".into());
    }
    let service = connections::service(&source).map_err(str::to_owned)?;
    let connections = app.state::<Connections>();
    let credential = connections
        .credential(state.client(), &source)
        .await
        .map_err(str::to_owned)?;
    let api = Api {
        client: state.client(),
        connections: &connections,
        id: service.id,
    };
    if let Some(kind) = widget {
        if self::source(&kind) != Some(service.id) {
            return Err("Choose a widget for this connection.".into());
        }
        let fields =
            crate::widgets::integration_fields(&kind, reference.as_deref().unwrap_or_default())
                .map_err(|error| error.to_owned())?;
        read(state.client(), &connections, &kind, &fields)
            .await
            .map_err(str::to_owned)?;
    } else {
        verify(&api, service.id, &credential)
            .await
            .map_err(str::to_owned)?;
    }
    Ok("Connection verified.".into())
}
async fn verify(api: &Api<'_>, source: &str, credential: &Credential) -> Result<(), &'static str> {
    let url = match source {
        "github" => "https://api.github.com/user",
        "supabase" => "https://api.supabase.com/v1/projects",
        "vercel" => "https://api.vercel.com/v2/user",
        "netlify" => "https://api.netlify.com/api/v1/user",
        "cloudflare" => "https://api.cloudflare.com/client/v4/user/tokens/verify",
        "sentry" => "https://sentry.io/api/0/organizations/",
        "stripe" => "https://api.stripe.com/v1/balance",
        "lemon" => "https://api.lemonsqueezy.com/v1/users/me",
        "polar" => "https://api.polar.sh/v1/organizations/?limit=1",
        "paddle" => "https://api.paddle.com/event-types",
        "openrouter" => "https://openrouter.ai/api/v1/credits",
        "todoist" => "https://api.todoist.com/api/v1/projects?limit=1",
        "microsoft" => "https://graph.microsoft.com/v1.0/me/todo/lists?$top=1",
        "google" => "https://www.googleapis.com/calendar/v3/users/me/calendarList?maxResults=1",
        "gmail-imap" => {
            work::imap_read(credential).await?;
            return Ok(());
        }
        "linear" => {
            api.data(
                api.client
                    .post("https://api.linear.app/graphql")
                    .header("Authorization", &credential.secret)
                    .json(&json!({"query":"query { viewer { id } }"})),
            )
            .await?;
            return Ok(());
        }
        "wakatime" => {
            api.data(
                api.client
                    .get("https://wakatime.com/api/v1/users/current")
                    .basic_auth(&credential.secret, Some("")),
            )
            .await?;
            return Ok(());
        }
        _ => return Err("Choose a widget and enter its reference to test this provider."),
    };
    api.data(api.client.get(url).bearer_auth(&credential.secret))
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn open_widget_link(url: String) -> Result<(), String> {
    let url = browser_url(&url).map_err(str::to_owned)?.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        super::system::shell_open(std::ffi::OsStr::new(&url))
    })
    .await
    .map_err(|_| "Could not open this link.")?
    .map_err(str::to_owned)
}
