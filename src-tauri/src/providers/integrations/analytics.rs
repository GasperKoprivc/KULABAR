use super::*;
use chrono::{Duration as Days, Utc};

fn points(
    data: &[Value],
    date: impl Fn(&Value) -> &str,
    value: impl Fn(&Value) -> Option<f64>,
) -> Vec<f64> {
    let mut rows: Vec<_> = data
        .iter()
        .filter_map(|row| Some((date(row), value(row)?)))
        .collect();
    rows.sort_unstable_by_key(|row| row.0);
    rows.into_iter().map(|(_, value)| value).collect()
}

pub async fn read(
    api: &Api<'_>,
    kind: &str,
    fields: &Fields,
    credential: &Credential,
) -> Result<Value, &'static str> {
    let client = api.client;
    let key = &credential.secret;
    let today = Utc::now();
    let from = today - Days::days(13);
    let start = from.format("%Y-%m-%d").to_string();
    let end = today.format("%Y-%m-%d").to_string();
    let (values, label) = match kind {
        "plausible" => {
            let site = field(fields, "reference")?;
            let data=api.data(client.post("https://plausible.io/api/v2/query").bearer_auth(key).json(&json!({
                "site_id":site,"metrics":["visitors"],"date_range":[start,end],"dimensions":["time:day"],"order_by":[["time:day","asc"]],
            }))).await?;
            (
                points(
                    array(&data["results"]),
                    |row| string(&row["dimensions"][0]),
                    |row| number(&row["metrics"][0]),
                ),
                "Daily visitors · 7 days",
            )
        }
        "dub" => {
            let mut request = client
                .get("https://api.dub.co/analytics")
                .bearer_auth(key)
                .query(&[
                    ("groupBy", "timeseries"),
                    ("event", "clicks"),
                    ("start", start.as_str()),
                    ("end", end.as_str()),
                    ("granularity", "day"),
                ]);
            if let Ok(link) = field(fields, "reference") {
                request = request.query(&[("linkId", link)]);
            }
            let data = api.data(request).await?;
            (
                points(
                    array(&data),
                    |row| string(&row["start"]),
                    |row| number(&row["clicks"]),
                ),
                "Link clicks · 7 days",
            )
        }
        "umami" => {
            let site = field(fields, "reference")?;
            let cloud = credential.auxiliary.is_empty();
            let mut url = if cloud {
                Url::parse("https://api.umami.is/v1").map_err(|_| INVALID)?
            } else {
                let url = browser_url(&credential.auxiliary)?;
                if url.scheme() != "https" || url.query().is_some() || url.fragment().is_some() {
                    return Err("Use the HTTPS base URL of your Umami server.");
                }
                endpoint(url.as_str(), &["api"])?
            };
            url.path_segments_mut()
                .map_err(|_| CONFIGURE)?
                .extend(["websites", site, "pageviews"]);
            let mut request = client
                .get(url)
                .query(&[
                    ("startAt", from.timestamp_millis()),
                    ("endAt", today.timestamp_millis()),
                ])
                .query(&[("unit", "day"), ("timezone", "UTC")]);
            if cloud {
                request = request.header("x-umami-api-key", key);
            } else {
                request = request.bearer_auth(key);
            }
            let data = api.data(request).await?;
            (
                points(
                    array(&data["pageviews"]),
                    |row| string(&row["x"]),
                    |row| number(&row["y"]),
                ),
                "Page views · 7 days",
            )
        }
        "ga4" => {
            let id = field(fields, "reference")?;
            if !id.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("Enter the numeric GA4 property ID.");
            }
            let url =
                format!("https://analyticsdata.googleapis.com/v1beta/properties/{id}:runReport");
            let data = api
                .data(client.post(url).bearer_auth(key).json(&json!({
                    "dateRanges":[{"startDate":"13daysAgo","endDate":"today"}],
                    "dimensions":[{"name":"date"}],"metrics":[{"name":"screenPageViews"}],
                    "orderBys":[{"dimension":{"dimensionName":"date"}}],
                })))
                .await?;
            (
                points(
                    array(&data["rows"]),
                    |row| string(&row["dimensionValues"][0]["value"]),
                    |row| number(&row["metricValues"][0]["value"]),
                ),
                "GA4 views · 7 days",
            )
        }
        "posthog" => {
            let id = field(fields, "reference")?;
            let base = if credential.auxiliary.eq_ignore_ascii_case("eu") {
                "https://eu.posthog.com/api/projects/"
            } else {
                "https://us.posthog.com/api/projects/"
            };
            let url = endpoint(base, &[id, "query", ""])?;
            let data=api.data(client.post(url).bearer_auth(key).json(&json!({"query":{"kind":"HogQLQuery",
                "query":"SELECT toDate(timestamp), count() FROM events WHERE timestamp >= toStartOfDay(now() - INTERVAL 13 DAY) GROUP BY 1 ORDER BY 1"}}))).await?;
            (
                points(
                    array(&data["results"]),
                    |row| string(&row[0]),
                    |row| number(&row[1]),
                ),
                "Events · 7 days",
            )
        }
        _ => return Err(INVALID),
    };
    Ok(trend(values, label, 7))
}
