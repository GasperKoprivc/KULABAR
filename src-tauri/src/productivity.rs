use crate::widgets::{Widget, WidgetLayout};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::Notify;

const DB_ERROR: &str = "The local productivity database is unavailable.";

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn active_ms() -> u64 {
    let mut value = 0;
    let _ = unsafe {
        windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut value)
    };
    value / 10_000
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Timer {
    end: Option<u64>,
    started: Option<u64>,
    remaining: Option<u64>,
    elapsed: u64,
    phase: String,
    completed: u64,
    laps: Vec<u64>,
}
impl Default for Timer {
    fn default() -> Self {
        Self {
            end: None,
            started: None,
            remaining: None,
            elapsed: 0,
            phase: "focus".into(),
            completed: 0,
            laps: Vec::new(),
        }
    }
}

fn setting(widget: &Widget, name: &str, default: u64) -> u64 {
    widget
        .fields
        .get(name)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 1.0)
        .map(|v| v.round() as u64)
        .unwrap_or(default)
}

fn duration(widget: &Widget, timer: &Timer) -> u64 {
    if widget.id == "pomodoro" {
        if timer.phase == "break" {
            setting(widget, "breakMinutes", 5) * 60_000
        } else {
            setting(widget, "focusMinutes", 25) * 60_000
        }
    } else {
        setting(widget, "seconds", 60) * 1_000
    }
}

fn complete(timer: &mut Timer, widget: &Widget, now: u64) -> bool {
    if timer.end.is_none_or(|end| end > now) {
        return false;
    }
    timer.end = None;
    timer.remaining = None;
    if widget.id == "pomodoro" {
        if timer.phase == "break" {
            timer.phase = "focus".into();
        } else {
            timer.completed += 1;
            timer.phase = if timer.completed >= setting(widget, "cycles", 4) {
                "done"
            } else {
                "break"
            }
            .into();
        }
    } else {
        timer.phase = "done".into();
        timer.remaining = Some(0);
    }
    true
}

fn modify(timer: &mut Timer, widget: &Widget, action: &str, now: u64) -> Result<(), &'static str> {
    if action == "reset" {
        *timer = Timer::default();
        return Ok(());
    }
    if widget.id == "stopwatch" {
        match action {
            "toggle" => {
                if let Some(start) = timer.started.take() {
                    timer.elapsed += now.saturating_sub(start);
                } else {
                    timer.started = Some(now);
                }
            }
            "lap" if timer.started.is_some() && timer.laps.len() < 30 => {
                timer
                    .laps
                    .push(timer.elapsed + now.saturating_sub(timer.started.unwrap_or(now)));
            }
            _ => return Err("This stopwatch action is unavailable."),
        }
    } else if action == "toggle" {
        if let Some(end) = timer.end.take() {
            timer.remaining = Some(end.saturating_sub(now));
        } else {
            if timer.phase == "done" {
                *timer = Timer::default();
            }
            let left = timer
                .remaining
                .take()
                .unwrap_or_else(|| duration(widget, timer));
            timer.end = Some(now.saturating_add(left));
        }
    } else {
        return Err("This timer action is unavailable.");
    }
    Ok(())
}

struct Activity {
    app: String,
    day: String,
    since: u64,
}
#[derive(Default)]
struct ScreenTime {
    enabled: bool,
    active: Option<Activity>,
}

pub struct Productivity {
    db: Mutex<Connection>,
    screen: Mutex<ScreenTime>,
    notify: Notify,
}

impl Productivity {
    pub fn open(file: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let db = Connection::open(file)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS timers (widget INTEGER PRIMARY KEY, state TEXT NOT NULL, deadline INTEGER);
            CREATE TABLE IF NOT EXISTS screen_time (day TEXT NOT NULL, app TEXT NOT NULL, duration INTEGER NOT NULL, PRIMARY KEY(day,app));")?;
        Ok(Self {
            db: Mutex::new(db),
            screen: Mutex::default(),
            notify: Notify::new(),
        })
    }

    fn timer_from(db: &Connection, key: u32) -> Result<Timer, &'static str> {
        let state: Option<String> = db
            .query_row("SELECT state FROM timers WHERE widget=?1", [key], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| DB_ERROR)?;
        Ok(state
            .and_then(|value| serde_json::from_str(&value).ok())
            .unwrap_or_default())
    }

    fn save_timer(db: &Connection, key: u32, timer: &Timer) -> Result<(), &'static str> {
        let state = serde_json::to_string(timer).map_err(|_| DB_ERROR)?;
        db.execute(
            "INSERT INTO timers(widget,state,deadline) VALUES (?1,?2,?3)
            ON CONFLICT(widget) DO UPDATE SET state=excluded.state, deadline=excluded.deadline",
            params![key, state, timer.end.map(|end| end as i64)],
        )
        .map_err(|_| DB_ERROR)?;
        Ok(())
    }

    pub fn timer(&self, key: u32) -> Result<Timer, &'static str> {
        let db = self.db.lock().map_err(|_| DB_ERROR)?;
        Self::timer_from(&db, key)
    }

    fn update_timer(&self, widget: &Widget, action: &str) -> Result<(Timer, bool), &'static str> {
        let db = self.db.lock().map_err(|_| DB_ERROR)?;
        let mut timer = Self::timer_from(&db, widget.key)?;
        let now = now_ms();
        let completed = complete(&mut timer, widget, now);
        modify(&mut timer, widget, action, now)?;
        Self::save_timer(&db, widget.key, &timer)?;
        self.notify.notify_one();
        Ok((timer, completed))
    }

    fn next(&self) -> Option<(u32, u64)> {
        let db = self.db.lock().ok()?;
        db.query_row("SELECT widget,deadline FROM timers WHERE deadline IS NOT NULL ORDER BY deadline LIMIT 1",[],
            |row|Ok((row.get(0)?,row.get::<_, i64>(1)?.max(0) as u64))).optional().ok().flatten()
    }

    fn expire(&self, widget: &Widget) -> Result<Option<Timer>, &'static str> {
        let db = self.db.lock().map_err(|_| DB_ERROR)?;
        let mut timer = Self::timer_from(&db, widget.key)?;
        if !complete(&mut timer, widget, now_ms()) {
            return Ok(None);
        }
        Self::save_timer(&db, widget.key, &timer)?;
        Ok(Some(timer))
    }

    pub fn remove(&self, key: u32) {
        if let Ok(db) = self.db.lock() {
            let _ = db.execute("DELETE FROM timers WHERE widget=?1", [key]);
        }
        self.notify.notify_one();
    }

    pub fn enable_screen_time(&self, enabled: bool) {
        let Ok(mut state) = self.screen.lock() else {
            return;
        };
        state.enabled = enabled;
        if !enabled {
            if let Some(activity) = state.active.take() {
                self.save_activity(&activity, active_ms());
            }
        }
    }

    fn save_activity(&self, activity: &Activity, end: u64) {
        let elapsed = end.saturating_sub(activity.since);
        if elapsed == 0 {
            return;
        }
        if let Ok(db) = self.db.lock() {
            let _ = db.execute(
                "INSERT INTO screen_time(day,app,duration) VALUES(?1,?2,?3)
                ON CONFLICT(day,app) DO UPDATE SET duration=duration+excluded.duration",
                params![activity.day, activity.app, elapsed as i64],
            );
        }
    }

    pub fn foreground(&self, app: Option<String>) {
        let Ok(mut state) = self.screen.lock() else {
            return;
        };
        if !state.enabled {
            return;
        }
        let day = chrono::Local::now().format("%Y-%m-%d").to_string();
        if state.active.as_ref().map(|item| (&item.app, &item.day))
            == app.as_ref().map(|name| (name, &day))
        {
            return;
        }
        let now = active_ms();
        if let Some(activity) = state.active.take() {
            self.save_activity(&activity, now);
        }
        state.active = app.map(|app| Activity {
            app,
            day,
            since: now,
        });
    }

    pub fn screen_time(&self) -> Result<Value, &'static str> {
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let state = self.screen.lock().map_err(|_| DB_ERROR)?;
        let db = self.db.lock().map_err(|_| DB_ERROR)?;
        let mut statement = db
            .prepare("SELECT app,duration FROM screen_time WHERE day=?1")
            .map_err(|_| DB_ERROR)?;
        let mut apps: std::collections::HashMap<String, u64> = statement
            .query_map([&today], |row| {
                Ok((row.get(0)?, row.get::<_, i64>(1)?.max(0) as u64))
            })
            .map_err(|_| DB_ERROR)?
            .filter_map(Result::ok)
            .collect();
        if let Some(activity) = state.active.as_ref().filter(|item| item.day == today) {
            *apps.entry(activity.app.clone()).or_default() +=
                active_ms().saturating_sub(activity.since);
        }
        let mut apps: Vec<_> = apps.into_iter().collect();
        apps.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        let total = apps.iter().map(|item| item.1).sum::<u64>();
        let apps: Vec<_> = apps
            .into_iter()
            .take(12)
            .map(|(name, milliseconds)| json!({"name":name,"milliseconds":milliseconds}))
            .collect();
        Ok(json!({"total":total,"apps":apps,"enabled":state.enabled}))
    }
}

fn publish(app: &AppHandle, key: u32, state: &Timer) {
    let _ = app.emit("timer-changed", json!({"key":key,"state":state}));
}
fn toast(app: &AppHandle, widget: &Widget) {
    let title = if widget.id == "pomodoro" {
        "Focus interval finished"
    } else {
        "Timer finished"
    };
    let _ = app
        .notification()
        .builder()
        .title("KULABAR")
        .body(title)
        .show();
}
pub fn watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<Productivity>();
        loop {
            let wake = state.notify.notified();
            if let Some((key, deadline)) = state.next() {
                let wait = deadline.saturating_sub(now_ms());
                if wait > 0 {
                    tokio::select! {
                        _ = wake => {},
                        _ = tokio::time::sleep(Duration::from_millis(wait.min(60_000))) => {},
                    }
                    continue;
                }
                if let Ok(widget) = app.state::<WidgetLayout>().item(key) {
                    match state.expire(&widget) {
                        Ok(Some(timer)) => {
                            publish(&app, key, &timer);
                            toast(&app, &widget);
                        }
                        Ok(None) => {}
                        Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
                    }
                } else {
                    state.remove(key);
                }
            } else {
                wake.await;
            }
        }
    });
}

#[tauri::command]
pub fn timer_action(
    app: AppHandle,
    state: State<'_, Productivity>,
    layout: State<'_, WidgetLayout>,
    key: u32,
    action: String,
) -> Result<Timer, String> {
    let widget = layout.item(key)?;
    if !matches!(widget.id.as_str(), "pomodoro" | "timer" | "stopwatch") {
        return Err("This widget has no timer.".into());
    }
    let (timer, completed) = state
        .update_timer(&widget, &action)
        .map_err(str::to_owned)?;
    publish(&app, key, &timer);
    if completed {
        toast(&app, &widget);
    }
    Ok(timer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;
    #[test]
    fn absolute_deadline_survives_serialization_and_late_resume() {
        let widget = Widget {
            key: 8,
            id: "timer".into(),
            size: 2,
            fields: Map::new(),
        };
        let mut timer = Timer::default();
        modify(&mut timer, &widget, "toggle", 10_000).unwrap();
        let saved = serde_json::to_string(&timer).unwrap();
        let mut restarted = serde_json::from_str(&saved).unwrap();
        assert!(!complete(&mut restarted, &widget, 69_999));
        assert!(complete(&mut restarted, &widget, 90_000));
        assert_eq!(restarted.remaining, Some(0));
    }
}
