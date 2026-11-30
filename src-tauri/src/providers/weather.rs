use serde::{Deserialize, Serialize};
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

pub fn parse_air(value: Value) -> Result<Value, &'static str> {
    let Some(current) = value.get("current") else {
        return Err("Air quality response has no current conditions.");
    };
    if !current["european_aqi"].is_number() && !current["us_aqi"].is_number() {
        return Err("The selected place has no current air quality reading.");
    }
    Ok(json!({ "current": current, "timezone": value["timezone"] }))
}

pub async fn air(
    client: &reqwest::Client,
    latitude: f64,
    longitude: f64,
) -> Result<Value, &'static str> {
    let response = client
        .get("https://air-quality-api.open-meteo.com/v1/air-quality")
        .query(&[
            ("latitude", latitude.to_string()),
            ("longitude", longitude.to_string()),
            ("timezone", "auto".into()),
            ("current", "european_aqi,us_aqi,pm2_5,pm10".into()),
        ])
        .send()
        .await
        .map_err(|_| "Air quality is offline.")?
        .error_for_status()
        .map_err(|_| "Air quality service is unavailable.")?;
    parse_air(
        response
            .json()
            .await
            .map_err(|_| "Air quality returned unreadable data.")?,
    )
}

#[derive(Deserialize, Serialize)]
pub struct Place {
    id: u64,
    name: String,
    latitude: f64,
    longitude: f64,
    admin1: Option<String>,
    country: Option<String>,
}

#[derive(Deserialize)]
struct Geocoding {
    #[serde(default)]
    results: Vec<Place>,
}

pub async fn geocode(client: &reqwest::Client, query: &str) -> Result<Vec<Place>, &'static str> {
    let query = query.trim();
    if !(2..=120).contains(&query.chars().count()) {
        return Err("Enter a city name between 2 and 120 characters.");
    }
    let response = client
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[
            ("name", query),
            ("count", "8"),
            ("language", "en"),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|_| "City search is offline.")?
        .error_for_status()
        .map_err(|_| "City search is unavailable.")?;
    let data: Geocoding = response
        .json()
        .await
        .map_err(|_| "City search returned unreadable data.")?;
    Ok(data.results)
}

#[cfg(test)]
mod geodata_tests {
    use super::*;

    #[test]
    fn recorded_air_and_places_have_the_expected_readings() {
        let air = include_str!("../../../docs/fixtures/open-meteo-air.json");
        let data = parse_air(serde_json::from_str(air).unwrap()).unwrap();
        assert!(data["current"]["european_aqi"].is_number());
        let places: Geocoding = serde_json::from_str(include_str!(
            "../../../docs/fixtures/open-meteo-geocoding.json"
        ))
        .unwrap();
        assert!(places.results.iter().any(|place| place.name == "Ljubljana"));
        assert!(parse_air(json!({"current":null})).is_err());
    }
}
