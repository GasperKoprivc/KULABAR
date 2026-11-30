use serde_json::{Value, json};

pub fn parse_forecast(value: Value) -> Result<Value, &'static str> {
    let Some(current) = value.get("current") else {
        return Err("Weather response has no current conditions.");
    };
    if current["temperature_2m"].as_f64().is_none() || current["weather_code"].as_u64().is_none() {
        return Err("Weather response is incomplete.");
    }
    Ok(json!({
        "current": current,
        "daily": value["daily"],
        "hourly": value["hourly"],
        "timezone": value["timezone"],
        "units": value["current_units"],
    }))
}

pub async fn forecast(
    client: &reqwest::Client,
    latitude: f64,
    longitude: f64,
) -> Result<Value, &'static str> {
    let query = [
        ("latitude", latitude.to_string()), ("longitude", longitude.to_string()),
        ("timezone", "auto".into()), ("forecast_days", "7".into()),
        ("current", "temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,weather_code,wind_speed_10m,wind_direction_10m".into()),
        ("hourly", "temperature_2m,weather_code,precipitation_probability".into()),
        ("daily", "weather_code,temperature_2m_max,temperature_2m_min,sunrise,sunset,uv_index_max".into()),
    ];
    let response = client
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&query)
        .send()
        .await
        .map_err(|_| "Weather is offline.")?
        .error_for_status()
        .map_err(|_| "Weather service is unavailable.")?;
    parse_forecast(
        response
            .json()
            .await
            .map_err(|_| "Weather returned unreadable data.")?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_preserves_forecast_and_rejects_missing_readings() {
        let fixture = include_str!("../../../docs/fixtures/open-meteo-forecast.json");
        let data = parse_forecast(serde_json::from_str(fixture).unwrap()).unwrap();
        assert!(data["current"]["temperature_2m"].is_number());
        assert!(data["daily"]["temperature_2m_max"][0].is_number());
        assert!(parse_forecast(json!({"current": {"weather_code": 0}})).is_err());
    }
}
