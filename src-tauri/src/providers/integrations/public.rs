use super::*;
use std::{os::windows::process::CommandExt, process::Command};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub async fn read(api: &Api<'_>, kind: &str, fields: &Fields) -> Result<Value, &'static str> {
    let client = api.client;
    match kind {
        "crypto" | "crypto-chart" => {
            let coin = field(fields, "reference")?;
            let currency = field(fields, "currency")?.to_ascii_lowercase();
            let value = api
                .data(
                    client
                        .get("https://api.coingecko.com/api/v3/simple/price")
                        .query(&[
                            ("ids", coin),
                            ("vs_currencies", &currency),
                            ("include_24hr_change", "true"),
                        ]),
                )
                .await?;
            let price = number(&value[coin][&currency])
                .ok_or("This coin or currency has no public price.")?;
            let mut card = json!({"value":price,"label":format!("{coin} · {}",currency.to_uppercase()),
                "delta":number(&value[coin][format!("{currency}_24h_change")])});
            if kind == "crypto-chart" {
                let url = endpoint(
                    "https://api.coingecko.com/api/v3/coins/",
                    &[coin, "market_chart"],
                )?;
                if let Ok(chart) = api
                    .data(
                        client
                            .get(url)
                            .query(&[("vs_currency", currency.as_str()), ("days", "7")]),
                    )
                    .await
                {
                    let values: Vec<_> = array(&chart["prices"])
                        .iter()
                        .step_by(4)
                        .filter_map(|pair| number(&pair[1]))
                        .collect();
                    card["points"] = json!(values);
                }
            }
            Ok(card)
        }
        "currency" => {
            let base = field(fields, "reference")?.to_ascii_uppercase();
            let target = field(fields, "currency")?.to_ascii_uppercase();
            if base == target {
                return Ok(metric(1.0, format!("{base} → {target}")));
            }
            let value = api
                .data(
                    client
                        .get("https://api.frankfurter.dev/v1/latest")
                        .query(&[("base", &base), ("symbols", &target)]),
                )
                .await?;
            currency_card(&value, &base, &target)
        }
        "hacker-news" => {
            let ids = api
                .data(client.get("https://hacker-news.firebaseio.com/v0/topstories.json"))
                .await?;
            let mut tasks = tokio::task::JoinSet::new();
            for (index, id) in array(&ids)
                .iter()
                .filter_map(Value::as_u64)
                .take(8)
                .enumerate()
            {
                let client = client.clone();
                tasks.spawn(async move {
                    let url = format!("https://hacker-news.firebaseio.com/v0/item/{id}.json");
                    let data: Value = client.get(url).send().await.ok()?.json().await.ok()?;
                    let link = data["url"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("https://news.ycombinator.com/item?id={id}"));
                    Some((
                        index,
                        item(
                            data["title"].as_str()?,
                            format!("{} points", data["score"].as_u64().unwrap_or(0)),
                            link,
                        ),
                    ))
                });
            }
            let mut results = Vec::new();
            while let Some(result) = tasks.join_next().await {
                if let Ok(Some(result)) = result {
                    results.push(result)
                }
            }
            results.sort_unstable_by_key(|entry| entry.0);
            Ok(feed(
                results.into_iter().map(|(_, item)| item).collect(),
                "Hacker News",
            ))
        }
        "rss" => {
            let endpoint = browser_url(field(fields, "reference")?)?;
            let bytes = api.bytes(client.get(endpoint)).await?;
            let feed_data = feed_rs::parser::parse(bytes.as_slice())
                .map_err(|_| "This address did not return a readable RSS or Atom feed.")?;
            let label = feed_data
                .title
                .map_or("RSS".to_string(), |title| title.content);
            let entries = feed_data
                .entries
                .into_iter()
                .take(18)
                .filter_map(|entry| {
                    let url = entry
                        .links
                        .iter()
                        .find(|link| browser_url(&link.href).is_ok())
                        .map(|link| link.href.clone());
                    let text = entry.title?.content;
                    Some(item(
                        text,
                        entry
                            .published
                            .map(|date| date.format("%Y-%m-%d").to_string()),
                        url,
                    ))
                })
                .collect();
            Ok(feed(entries, &label))
        }
        "internet-status" => {
            api.permit().await?;
            let start = std::time::Instant::now();
            let response = client
                .get("https://www.gstatic.com/generate_204")
                .send()
                .await
                .map_err(|_| OFFLINE)?;
            if response.status().as_u16() != 204 {
                return Err(OFFLINE);
            }
            Ok(metric(
                "Online",
                format!("{} ms · HTTPS probe", start.elapsed().as_millis()),
            ))
        }
        "public-ip" => {
            let data = api
                .data(
                    client
                        .get("https://api.ipify.org")
                        .query(&[("format", "json")]),
                )
                .await?;
            let ip = data["ip"]
                .as_str()
                .filter(|ip| ip.parse::<std::net::IpAddr>().is_ok())
                .ok_or(INVALID)?;
            let interfaces = sysinfo::Networks::new_with_refreshed_list();
            let tunnel = interfaces.keys().any(|name| {
                let lower = name.to_ascii_lowercase();
                [
                    "wireguard",
                    "tailscale",
                    "vpn",
                    "tunnel",
                    "wintun",
                    "tap-windows",
                ]
                .iter()
                .any(|key| lower.contains(key))
            });
            Ok(metric(
                ip,
                if tunnel {
                    "Tunnel interface detected"
                } else {
                    "Public IP"
                },
            ))
        }
        "github-public" => {
            let login = field(fields, "reference")?;
            let url = endpoint("https://api.github.com/users/", &[login])?;
            let profile = api.data(client.get(url)).await?;
            Ok(metric(
                profile["public_repos"].clone(),
                format!("{login} · {} followers", profile["followers"]),
            ))
        }
        "npm-downloads" => {
            let name = field(fields, "reference")?;
            let url = endpoint("https://api.npmjs.org/downloads/range/last-week/", &[name])?;
            let data = api.data(client.get(url)).await?;
            let samples = array(&data["downloads"])
                .iter()
                .filter_map(|day| number(&day["downloads"]))
                .collect();
            Ok(trend(samples, "npm downloads · 7 days", 7))
        }
        "pypi-downloads" => {
            let project = field(fields, "reference")?;
            let url = endpoint("https://pypistats.org/api/packages/", &[project, "recent"])?;
            let data = api.data(client.get(url)).await?;
            Ok(metric(
                number(&data["data"]["last_week"]).ok_or(INVALID)?,
                "PyPI downloads · 7 days",
            ))
        }
        "docker" => tauri::async_runtime::spawn_blocking(|| {
            let reply = Command::new("docker.exe")
                .args(["ps", "--format", "{{json .}}"])
                .creation_flags(CREATE_NO_WINDOW.0)
                .output()
                .map_err(|_| "Docker CLI is unavailable.")?;
            if !reply.status.success() {
                return Err("Docker Desktop is not running or access was denied.");
            }
            let items = String::from_utf8_lossy(&reply.stdout)
                .lines()
                .take(30)
                .filter_map(|line| {
                    let value: Value = serde_json::from_str(line).ok()?;
                    Some(item(
                        string(&value["Names"]),
                        string(&value["Status"]),
                        Value::Null,
                    ))
                })
                .collect();
            Ok(feed(items, "Running containers"))
        })
        .await
        .unwrap_or(Err("Docker Desktop is unavailable.")),
        _ => Err(INVALID),
    }
}

fn currency_card(data: &Value, base: &str, target: &str) -> Result<Value, &'static str> {
    Ok(metric(
        number(&data["rates"][target]).ok_or(INVALID)?,
        format!("{base} → {target} · {}", string(&data["date"])),
    ))
}

impl Api<'_> {
    async fn permit(&self) -> Result<(), &'static str> {
        self.connections.permit(self.id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_recorded_currency_response() {
        let data: Value = serde_json::from_str(include_str!(
            "../../../../docs/fixtures/frankfurter-eur-usd.json"
        ))
        .unwrap();
        let card = currency_card(&data, "EUR", "USD").unwrap();
        assert!(
            card["value"]
                .as_f64()
                .is_some_and(|rate| (0.5..2.0).contains(&rate))
        );
        assert!(currency_card(&data, "EUR", "invalid").is_err());
    }
}
