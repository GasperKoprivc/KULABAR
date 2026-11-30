use super::{UsageProvider, manual};
use crate::widgets::Fields;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub struct Codex;
const MISSING: &str =
    "Codex CLI is unavailable. Install it or select its codex.exe in the widget settings.";
const UNSUPPORTED: &str = "Codex returned no supported account rate-limit window. Its protocol or sign-in may have changed.";
const TIMEOUT: &str = "The local Codex App Server did not respond.";

struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn executable(setting: &str) -> Result<PathBuf, &'static str> {
    if !setting.is_empty() {
        let path = Path::new(setting);
        if path.is_absolute()
            && path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("codex.exe"))
            && path.is_file()
        {
            return Ok(path.into());
        }
        return Err(MISSING);
    }
    if let Some(path) = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|path| path.join(r"Programs\OpenAI\Codex\bin\codex.exe"))
        .filter(|path| path.is_file())
    {
        return Ok(path);
    }
    Ok("codex.exe".into())
}

fn send(input: &mut impl Write, value: Value) -> Result<(), &'static str> {
    serde_json::to_writer(&mut *input, &value).map_err(|_| TIMEOUT)?;
    input
        .write_all(b"\n")
        .and_then(|_| input.flush())
        .map_err(|_| TIMEOUT)
}
fn receive(messages: &Receiver<Value>, id: u64, deadline: Instant) -> Result<Value, &'static str> {
    loop {
        let payload = messages
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| TIMEOUT)?;
        if payload["id"] == id {
            if payload.get("error").is_some() {
                return Err(UNSUPPORTED);
            }
            return payload.get("result").cloned().ok_or(UNSUPPORTED);
        }
        if Instant::now() >= deadline {
            return Err(TIMEOUT);
        }
    }
}

fn current(path: &Path) -> Result<Value, &'static str> {
    let child = Command::new(path)
        .args(["app-server", "--listen", "stdio://"])
        .env_remove("OPENAI_API_KEY")
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MISSING)?;
    let mut process = Process(child);
    let mut input = process.0.stdin.take().ok_or(TIMEOUT)?;
    let output = process.0.stdout.take().ok_or(TIMEOUT)?;
    let (write, read) = mpsc::sync_channel(24);
    std::thread::Builder::new()
        .name("codex-usage-response".into())
        .spawn(move || {
            for line in BufReader::new(output.take(2_000_000))
                .lines()
                .map_while(Result::ok)
            {
                if let Ok(value) = serde_json::from_str(&line) {
                    if write.send(value).is_err() {
                        break;
                    }
                }
            }
        })
        .map_err(|_| TIMEOUT)?;
    let deadline = Instant::now() + Duration::from_secs(6);
    send(
        &mut input,
        json!({"id":1,"method":"initialize","params":{"clientInfo":{"name":"kulabar","title":"KULABAR","version":env!("CARGO_PKG_VERSION")}}}),
    )?;
    receive(&read, 1, deadline)?;
    send(&mut input, json!({"method":"initialized"}))?;
    send(
        &mut input,
        json!({"id":2,"method":"account/rateLimits/read"}),
    )?;
    parse(&receive(&read, 2, deadline)?)
}

fn percent(value: &Value) -> Option<f64> {
    value["usedPercent"]
        .as_f64()
        .filter(|reading| reading.is_finite())
        .map(|reading| reading.clamp(0.0, 100.0))
}
fn parse(response: &Value) -> Result<Value, &'static str> {
    let limits = response
        .pointer("/rateLimitsByLimitId/codex")
        .or_else(|| response.get("rateLimits"))
        .ok_or(UNSUPPORTED)?;
    let mut session = None;
    let mut weekly = None;
    let mut session_mins = None;
    let mut weekly_reset = None;
    let mut session_reset = None;
    for window in [&limits["primary"], &limits["secondary"]] {
        match window["windowDurationMins"].as_u64() {
            Some(minutes) if (10_020..=10_140).contains(&minutes) => {
                weekly = percent(window);
                weekly_reset = window["resetsAt"].as_u64();
            }
            Some(minutes) if (1..10_020).contains(&minutes) => {
                if percent(window).is_some() {
                    session = percent(window);
                    session_mins = Some(minutes);
                    session_reset = window["resetsAt"].as_u64();
                }
            }
            _ => {}
        }
    }
    if session.is_none() && weekly.is_none() {
        return Err(UNSUPPORTED);
    }
    Ok(
        json!({"session":session,"weekly":weekly,"sessionMinutes":session_mins,"weeklyReset":weekly_reset,
        "sessionReset":session_reset,"source":"Codex App Server"}),
    )
}

impl UsageProvider for Codex {
    fn read(&self, fields: &Fields) -> Result<Value, &'static str> {
        if fields.get("allowLocal").and_then(Value::as_bool) != Some(true) {
            return Ok(manual(
                fields,
                "Enable local Codex access in this widget's settings to read the signed-in CLI account, or enter values manually.",
            ));
        }
        let path = executable(
            fields
                .get("executable")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim(),
        )?;
        current(&path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classifies_windows_by_duration_even_without_a_session_bucket() {
        let fixture = include_str!("../../../../docs/fixtures/codex-rate-limits.json");
        let data: Value = serde_json::from_str(fixture).unwrap();
        let value = parse(&data).unwrap();
        assert_eq!(value["session"], 25.0);
        assert_eq!(value["weekly"], 75.0);
        let weekly = json!({"rateLimits":{"primary":{"usedPercent":17,"windowDurationMins":10080},"secondary":null}});
        let only = parse(&weekly).unwrap();
        assert!(only["session"].is_null());
        assert_eq!(only["weekly"], 17.0);
        assert!(parse(&json!({})).is_err());
    }
}
