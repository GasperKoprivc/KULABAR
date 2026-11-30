use chrono::{DateTime, Duration, Utc};
use ical::{IcalParser, parser::ical::component::IcalEvent, property::Property};
use rrule::{RRuleSet, Tz};
use serde_json::{Value, json};
use std::{collections::HashSet, io::Cursor, path::Path};

fn prop<'a>(event: &'a IcalEvent, name: &str) -> Option<&'a Property> {
    event
        .properties
        .iter()
        .find(|property| property.name == name)
}
fn text<'a>(event: &'a IcalEvent, name: &str) -> Option<&'a str> {
    prop(event, name).and_then(|property| property.value.as_deref())
}
fn zone(property: &Property) -> Option<&str> {
    property
        .params
        .as_ref()?
        .iter()
        .find(|(name, _)| name == "TZID")?
        .1
        .first()
        .map(String::as_str)
}
fn date_value(value: &str) -> String {
    if value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{value}T000000")
    } else {
        value.into()
    }
}
fn line(name: &str, property: &Property, fallback_zone: Option<&str>) -> Option<String> {
    let value = property.value.as_deref()?;
    let zone = if value.ends_with('Z') {
        None
    } else {
        zone(property).or(fallback_zone)
    };
    let values = value
        .split(',')
        .map(date_value)
        .collect::<Vec<_>>()
        .join(",");
    Some(if let Some(zone) = zone {
        format!("{name};TZID={zone}:{values}")
    } else {
        format!("{name}:{values}")
    })
}
fn datetime(property: &Property, fallback_zone: Option<&str>) -> Option<DateTime<Tz>> {
    Some(
        *(line("DTSTART", property, fallback_zone)? + "\nRRULE:FREQ=DAILY;COUNT=1")
            .parse::<RRuleSet>()
            .ok()?
            .get_dt_start(),
    )
}
fn unescape(value: &str) -> String {
    value
        .replace("\\N", "\n")
        .replace("\\n", "\n")
        .replace("\\,", ",")
        .replace("\\;", ";")
        .replace("\\\\", "\\")
}
fn event_duration(event: &IcalEvent, start: DateTime<Tz>, all_day: bool) -> Duration {
    if let Some(end) = prop(event, "DTEND")
        .and_then(|property| datetime(property, prop(event, "DTSTART").and_then(zone)))
    {
        return (end - start).max(Duration::zero());
    }
    if all_day {
        Duration::days(1)
    } else {
        Duration::zero()
    }
}

pub fn parse(
    source: &[u8],
    from: DateTime<Utc>,
    until: DateTime<Utc>,
) -> Result<Value, &'static str> {
    let mut events = Vec::new();
    for calendar in IcalParser::new(Cursor::new(source)) {
        events.extend(calendar.map_err(|_| "The ICS calendar is invalid.")?.events);
        if events.len() > 25_000 {
            return Err("This calendar contains too many events.");
        }
    }
    let displaced: HashSet<_> = events
        .iter()
        .filter_map(|event| {
            let uid = text(event, "UID")?;
            let property = prop(event, "RECURRENCE-ID")?;
            let original = datetime(property, prop(event, "DTSTART").and_then(zone))?.timestamp();
            Some((uid, original))
        })
        .collect();
    let mut output = Vec::new();
    for event in &events {
        if text(event, "STATUS") == Some("CANCELLED") {
            continue;
        }
        let Some(start_property) = prop(event, "DTSTART") else {
            continue;
        };
        let Some(start) = datetime(start_property, None) else {
            continue;
        };
        let all_day = start_property
            .value
            .as_ref()
            .is_some_and(|value| value.len() == 8);
        let duration = event_duration(event, start, all_day).min(Duration::days(366));
        let title = unescape(text(event, "SUMMARY").unwrap_or("Untitled event"));
        let uid = text(event, "UID").unwrap_or_default();
        let recurring = prop(event, "RRULE").is_some() || prop(event, "RDATE").is_some();
        let mut occurrences = vec![start];
        if recurring {
            let Some(mut rules) = line("DTSTART", start_property, None) else {
                continue;
            };
            for property in &event.properties {
                if property.name == "RRULE" {
                    if let Some(value) = &property.value {
                        rules.push_str(&format!("\nRRULE:{value}"));
                    }
                } else if matches!(property.name.as_str(), "RDATE" | "EXDATE") {
                    if let Some(value) = line(&property.name, property, zone(start_property)) {
                        rules.push('\n');
                        rules.push_str(&value);
                    }
                }
            }
            if let Ok(set) = rules.parse::<RRuleSet>() {
                occurrences = set
                    .after((from - duration - Duration::seconds(1)).with_timezone(&Tz::UTC))
                    .before(until.with_timezone(&Tz::UTC))
                    .all(512)
                    .dates;
                if prop(event, "RRULE").is_none() && !set_excluded(event, start_property, start) {
                    occurrences.push(start);
                }
            }
        }
        occurrences.sort_unstable();
        occurrences.dedup();
        for at in occurrences {
            if at >= until || at + duration < from {
                continue;
            }
            if prop(event, "RECURRENCE-ID").is_none() && displaced.contains(&(uid, at.timestamp()))
            {
                continue;
            }
            output.push((at.timestamp(),json!({
                "title":title,"start":at.to_rfc3339(),"end":(at+duration).to_rfc3339(),"allDay":all_day,
                "location":text(event,"LOCATION").map(unescape),
            })));
        }
    }
    output.sort_unstable_by_key(|item| item.0);
    let items: Vec<_> = output
        .into_iter()
        .take(400)
        .map(|(_, value)| value)
        .collect();
    Ok(json!({"items":items}))
}

fn set_excluded(event: &IcalEvent, start_property: &Property, start: DateTime<Tz>) -> bool {
    event
        .properties
        .iter()
        .filter(|p| p.name == "EXDATE")
        .any(|p| {
            p.value
                .as_deref()
                .unwrap_or_default()
                .split(',')
                .any(|value| {
                    let mut property = p.clone();
                    property.value = Some(value.into());
                    datetime(&property, zone(start_property)) == Some(start)
                })
        })
}

pub fn read(path: &str) -> Result<Value, &'static str> {
    if path.is_empty() {
        return Ok(json!({"items":[],"configured":false}));
    }
    let path = Path::new(path);
    if !path.is_absolute()
        || path
            .extension()
            .is_none_or(|ext| !ext.eq_ignore_ascii_case("ics"))
    {
        return Err("Choose an absolute path to an .ics file.");
    }
    let metadata = std::fs::metadata(path).map_err(|_| "The calendar file is unavailable.")?;
    if metadata.len() > 5_000_000 {
        return Err("The calendar file exceeds 5 MB.");
    }
    let source = std::fs::read(path).map_err(|_| "The calendar file could not be read.")?;
    let now = Utc::now();
    let mut value = parse(&source, now - Duration::days(1), now + Duration::days(14))?;
    value["configured"] = json!(true);
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recurring_calendar_respects_exdates_and_moved_occurrences() {
        let from = DateTime::parse_from_rfc3339("2026-11-29T00:00:00Z")
            .unwrap()
            .to_utc();
        let reading = parse(
            include_bytes!("../../../docs/fixtures/recurring-calendar.ics"),
            from,
            from + Duration::days(9),
        )
        .unwrap();
        let items = reading["items"].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert!(items.iter().any(|item| item["title"] == "Moved meeting"));
        assert!(
            !items
                .iter()
                .any(|item| item["start"].as_str().unwrap().starts_with("2026-12-01"))
        );
    }
}
