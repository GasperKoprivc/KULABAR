use super::*;
use chrono::{DateTime, Duration as Days, NaiveDate, Utc};
use std::collections::BTreeMap;

fn iso(value: &Value) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value.as_str()?.get(..10)?, "%Y-%m-%d").ok()
}
fn money_places(currency: &str) -> f64 {
    if matches!(
        currency,
        "BIF"
            | "CLP"
            | "DJF"
            | "GNF"
            | "JPY"
            | "KMF"
            | "KRW"
            | "MGA"
            | "PYG"
            | "RWF"
            | "UGX"
            | "VND"
            | "VUV"
            | "XAF"
            | "XOF"
            | "XPF"
    ) {
        1.0
    } else if matches!(currency, "BHD" | "JOD" | "KWD" | "OMR" | "TND") {
        1000.0
    } else {
        100.0
    }
}
type Payment = (NaiveDate, f64);

fn revenue_card(
    orders: Vec<Payment>,
    currency: &str,
    name: &str,
    truncated: bool,
    today: NaiveDate,
) -> Value {
    let mut days = [0.0; 60];
    for (date, value) in orders {
        let age = (today - date).num_days();
        if (0..60).contains(&age) {
            days[59 - age as usize] += value;
        }
    }
    let mut result = trend(days.to_vec(), &format!("{name} · 30 days"), 30);
    result["currency"] = json!(currency);
    if truncated {
        result["note"] =
            json!("The service returned more orders than the widget can read per refresh.");
    }
    result
}
fn same_currency(value: &Value, currency: &str) -> bool {
    string(value).eq_ignore_ascii_case(currency)
}
fn stripe(rows: &[Value], currency: &str) -> Vec<Payment> {
    rows.iter()
        .filter_map(|row| {
            if row["paid"] != true || !same_currency(&row["currency"], currency) {
                return None;
            }
            let date = DateTime::from_timestamp(row["created"].as_i64()?, 0)?.date_naive();
            let amount =
                number(&row["amount"])? - number(&row["amount_refunded"]).unwrap_or_default();
            Some((date, amount / money_places(currency)))
        })
        .collect()
}
fn selected_currency(fields: &Fields) -> Result<String, &'static str> {
    let currency = field(fields, "currency")?.to_ascii_uppercase();
    if currency.len() != 3 || !currency.bytes().all(|byte| byte.is_ascii_uppercase()) {
        return Err("Enter a three-letter currency code.");
    }
    Ok(currency)
}
async fn equities(
    api: &Api<'_>,
    kind: &str,
    fields: &Fields,
    credential: &Credential,
) -> Result<Value, &'static str> {
    let symbols = field(fields, "reference")?;
    let max = if kind == "stock" { 1 } else { 5 };
    let mut result = Vec::new();
    let mut points = Vec::new();
    let mut quote = None;
    for name in symbols
        .split([',', ' ', '\n'])
        .filter(|value| !value.is_empty())
        .take(max)
    {
        let symbol = name.to_ascii_uppercase();
        if symbol.len() > 20
            || !symbol
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'-' | b':'))
        {
            return Err("Enter a valid exchange ticker symbol.");
        }
        let data = api
            .data(api.client.get("https://www.alphavantage.co/query").query(&[
                ("function", "TIME_SERIES_DAILY"),
                ("symbol", symbol.as_str()),
                ("outputsize", "compact"),
                ("apikey", &credential.secret),
            ]))
            .await?;
        let Some(series) = data["Time Series (Daily)"].as_object() else {
            if data["Information"].is_string() || data["Note"].is_string() {
                api.connections.backoff(api.id, 900);
                return Err("Alpha Vantage limited this request or the key lacks access.");
            }
            return Err("Alpha Vantage returned no prices for this stock.");
        };
        let series = series
            .iter()
            .filter_map(|(date, row)| Some((date, number(&row["4. close"])?)))
            .collect::<BTreeMap<_, _>>();
        let close = series.values().next_back().copied().ok_or(INVALID)?;
        let delta = series
            .values()
            .rev()
            .nth(1)
            .filter(|value| **value != 0.0)
            .map(|value| (close - value) * 100.0 / value);
        result.push(item(symbol.clone(), format!("{close:.2}"), Value::Null));
        if quote.is_none() {
            points = series.values().rev().take(30).copied().collect::<Vec<_>>();
            points.reverse();
            quote = Some((symbol, close, delta));
        }
    }
    let (symbol, close, delta) = quote.ok_or(CONFIGURE)?;
    if kind == "stock" {
        Ok(json!({"value":close,"label":symbol,"points":points,"delta":delta}))
    } else {
        Ok(
            json!({"value":close,"label":format!("{symbol} · Watchlist"),"items":result,"delta":delta}),
        )
    }
}

pub async fn read(
    api: &Api<'_>,
    kind: &str,
    fields: &Fields,
    credential: &Credential,
) -> Result<Value, &'static str> {
    if matches!(kind, "stock" | "stocks-watchlist") {
        return equities(api, kind, fields, credential).await;
    }
    let currency = selected_currency(fields)?;
    let key = &credential.secret;
    let client = api.client;
    let day = Utc::now().date_naive();
    let cutoff = day - Days::days(59);
    let cutoff_epoch = cutoff
        .and_hms_opt(0, 0, 0)
        .ok_or(INVALID)?
        .and_utc()
        .timestamp();
    let (orders, name, truncated) = match kind {
        "stripe" | "stripe-chart" => {
            let mut rows = Vec::new();
            let mut cursor = String::new();
            let mut more = true;
            for _ in 0..5 {
                let mut query = client
                    .get("https://api.stripe.com/v1/charges")
                    .bearer_auth(key)
                    .query(&[
                        ("created[gte]", cutoff_epoch.to_string()),
                        ("limit", "100".into()),
                    ]);
                if !cursor.is_empty() {
                    query = query.query(&[("starting_after", cursor.as_str())]);
                }
                let data = api.data(query).await?;
                rows.extend(stripe(array(&data["data"]), &currency));
                more = data["has_more"] == true;
                if !more {
                    break;
                }
                cursor = array(&data["data"])
                    .last()
                    .and_then(|row| row["id"].as_str())
                    .ok_or(INVALID)?
                    .to_owned();
            }
            (rows, "Stripe", more)
        }
        "shopify" | "shopify-chart" => {
            let shop = credential.auxiliary.trim().to_ascii_lowercase();
            if !shop.ends_with(".myshopify.com")
                || !shop
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
            {
                return Err("Enter a valid *.myshopify.com shop in Connections.");
            }
            let url = format!("https://{shop}/admin/api/2026-10/graphql.json");
            let filter = format!(
                "created_at:>={cutoff} AND (financial_status:paid OR financial_status:partially_refunded OR financial_status:refunded)"
            );
            let mut orders = Vec::new();
            let mut cursor = None::<String>;
            let mut more = true;
            for _ in 0..5 {
                let data=api.data(client.post(&url).header("X-Shopify-Access-Token",key).json(&json!({
                    "query":"query($filter:String!,$after:String){orders(first:100,after:$after,query:$filter,sortKey:CREATED_AT){nodes{createdAt currentTotalPriceSet{shopMoney{amount currencyCode}}} pageInfo{hasNextPage endCursor}}}",
                    "variables":{"filter":filter,"after":cursor},
                }))).await?;
                let result = &data["data"]["orders"];
                orders.extend(array(&result["nodes"]).iter().filter_map(|row| {
                    let money = &row["currentTotalPriceSet"]["shopMoney"];
                    same_currency(&money["currencyCode"], &currency)
                        .then_some((iso(&row["createdAt"])?, number(&money["amount"])?))
                }));
                more = result["pageInfo"]["hasNextPage"] == true;
                if !more {
                    break;
                }
                cursor = Some(
                    result["pageInfo"]["endCursor"]
                        .as_str()
                        .ok_or(INVALID)?
                        .to_owned(),
                );
            }
            (orders, "Shopify", more)
        }
        "lemon" | "lemon-chart" => {
            let mut request = client
                .get("https://api.lemonsqueezy.com/v1/orders")
                .bearer_auth(key)
                .header("Accept", "application/vnd.api+json")
                .query(&[("page[size]", "100"), ("sort", "-created_at")]);
            if let Ok(store) = field(fields, "reference") {
                request = request.query(&[("filter[store_id]", store)]);
            }
            let data = api.data(request).await?;
            let items = array(&data["data"])
                .iter()
                .filter_map(|row| {
                    let row = &row["attributes"];
                    if !same_currency(&row["currency"], &currency)
                        || !matches!(
                            string(&row["status"]),
                            "paid" | "refunded" | "partial_refund"
                        )
                    {
                        return None;
                    }
                    let amount = number(&row["total"])?
                        - number(&row["refunded_amount"]).unwrap_or_default();
                    Some((iso(&row["created_at"])?, amount / money_places(&currency)))
                })
                .collect();
            (items, "Lemon Squeezy", data["links"]["next"].is_string())
        }
        "polar" | "polar-chart" => {
            let org = field(fields, "reference")?;
            let data = api
                .data(
                    client
                        .get("https://api.polar.sh/v1/orders/")
                        .bearer_auth(key)
                        .query(&[
                            ("organization_id", org),
                            ("limit", "100"),
                            ("sorting", "-created_at"),
                        ]),
                )
                .await?;
            let items = array(&data["items"])
                .iter()
                .filter_map(|row| {
                    if !same_currency(&row["currency"], &currency)
                        || !matches!(
                            string(&row["status"]),
                            "paid" | "refunded" | "partially_refunded"
                        )
                    {
                        return None;
                    }
                    let net =
                        number(&row["net_amount"]).or_else(|| number(&row["total_amount"]))?;
                    let refunded = number(&row["refunded_amount"]).unwrap_or_default();
                    Some((
                        iso(&row["created_at"])?,
                        (net - refunded) / money_places(&currency),
                    ))
                })
                .collect();
            (
                items,
                "Polar",
                data["pagination"]["max_page"].as_u64().unwrap_or_default() > 1,
            )
        }
        "paddle" | "paddle-chart" => {
            let start = format!("{cutoff}T00:00:00Z");
            let data = api
                .data(
                    client
                        .get("https://api.paddle.com/transactions")
                        .bearer_auth(key)
                        .query(&[
                            ("status", "completed"),
                            ("per_page", "100"),
                            ("include", "adjustments_totals"),
                            ("created_at[GTE]", start.as_str()),
                        ]),
                )
                .await?;
            let items = array(&data["data"])
                .iter()
                .filter_map(|row| {
                    if !same_currency(&row["currency_code"], &currency) {
                        return None;
                    }
                    let base = number(&row["details"]["totals"]["grand_total"])?;
                    let adjusted =
                        number(&row["details"]["adjusted_totals"]["grand_total"]).unwrap_or(base);
                    Some((iso(&row["created_at"])?, adjusted / money_places(&currency)))
                })
                .collect();
            (
                items,
                "Paddle",
                data["meta"]["pagination"]["has_more"] == true,
            )
        }
        _ => return Err(INVALID),
    };
    Ok(revenue_card(orders, &currency, name, truncated, day))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paid_charges_subtract_refunds_and_compare_periods() {
        let rows = json!([
            {"paid":true,"currency":"usd","created":1795996800i64,"amount":5100,"amount_refunded":100},
            {"paid":true,"currency":"usd","created":1793404800i64,"amount":2500,"amount_refunded":0},
            {"paid":false,"currency":"usd","created":1795996800i64,"amount":7000},
        ]);
        let day = DateTime::from_timestamp(1795996800, 0)
            .unwrap()
            .date_naive();
        let card = revenue_card(stripe(array(&rows), "USD"), "USD", "Stripe", false, day);
        assert_eq!(card["value"], 50.0);
        assert_eq!(card["delta"], 100.0);
    }
}
