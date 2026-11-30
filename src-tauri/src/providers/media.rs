use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::Mutex;
use windows::{
    Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Playback,
    },
    Storage::Streams::DataReader,
};

const UNAVAILABLE: &str = "Windows media controls are unavailable.";
type AlbumArt = Option<(String, Option<String>)>;
static ART: Mutex<AlbumArt> = Mutex::new(None);

fn artwork(id: String, properties: &Properties) -> Option<String> {
    let mut saved = ART.lock().ok()?;
    if let Some((old, data)) = &*saved {
        if old == &id {
            return data.clone();
        }
    }
    let load = || -> Option<String> {
        let stream = properties
            .Thumbnail()
            .ok()?
            .OpenReadAsync()
            .ok()?
            .join()
            .ok()?;
        let size = u32::try_from(stream.Size().ok()?).ok()?.min(1_500_000);
        if size == 0 || stream.Size().ok()? != u64::from(size) {
            return None;
        }
        let input = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input).ok()?;
        let count = reader.LoadAsync(size).ok()?.join().ok()?;
        let mut image = vec![0; count as usize];
        reader.ReadBytes(&mut image).ok()?;
        let mime = if image.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if image.starts_with(b"\xff\xd8\xff") {
            "image/jpeg"
        } else {
            return None;
        };
        Some(format!("data:{mime};base64,{}", STANDARD.encode(image)))
    };
    let result = load();
    *saved = Some((id, result.clone()));
    result
}
fn session() -> Result<Option<Session>, &'static str> {
    let manager = Manager::RequestAsync()
        .and_then(|operation| operation.join())
        .map_err(|_| UNAVAILABLE)?;
    Ok(manager.GetCurrentSession().ok())
}
pub fn read() -> Result<Value, &'static str> {
    let _apartment = super::controls::winrt_apartment()?;
    let Some(session) = session()? else {
        return Ok(json!({"active":false}));
    };
    let info = session.GetPlaybackInfo().map_err(|_| UNAVAILABLE)?;
    let properties = session
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.join())
        .map_err(|_| UNAVAILABLE)?;
    let title = properties
        .Title()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let artist = properties
        .Artist()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let source = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let thumbnail = artwork(format!("{source}\u{1f}{title}\u{1f}{artist}"), &properties);
    let playing = info.PlaybackStatus().ok() == Some(Playback::Playing);
    let timeline = session.GetTimelineProperties().ok();
    let mut position = timeline
        .as_ref()
        .and_then(|timeline| timeline.Position().ok())
        .map(|time| time.Duration as f64 / 10_000_000.0);
    if playing {
        if let Some(at) = timeline
            .as_ref()
            .and_then(|timeline| timeline.LastUpdatedTime().ok())
        {
            let wall = at.UniversalTime / 10_000 - 11_644_473_600_000;
            let elapsed = (crate::productivity::now_ms() as i64).saturating_sub(wall);
            if (0..300_000).contains(&elapsed) {
                position = position.map(|position| position + elapsed as f64 / 1000.0);
            }
        }
    }
    let length = timeline
        .as_ref()
        .and_then(|timeline| timeline.EndTime().ok())
        .map(|time| time.Duration as f64 / 10_000_000.0);
    Ok(
        json!({"active":true, "title":title, "artist":artist,"source":source,"playing":playing,"thumbnail":thumbnail,
        "position":position,"length":length}),
    )
}
pub fn control(action: &str) -> Result<Value, &'static str> {
    let _apartment = super::controls::winrt_apartment()?;
    let session = session()?.ok_or("There is no active media session.")?;
    let operation = match action {
        "toggle" => session.TryTogglePlayPauseAsync(),
        "previous" => session.TrySkipPreviousAsync(),
        "next" => session.TrySkipNextAsync(),
        _ => return Err("Unknown media action."),
    }
    .map_err(|_| UNAVAILABLE)?;
    if !operation.join().map_err(|_| UNAVAILABLE)? {
        return Err("This media player did not accept the command.");
    }
    read()
}
