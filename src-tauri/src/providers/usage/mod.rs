mod chatgpt;
mod claude;
mod codex;
mod gemini;

use crate::widgets::Fields;
use serde_json::{Value, json};

pub trait UsageProvider {
    fn read(&self, fields: &Fields) -> Result<Value, &'static str>;
}

fn manual(fields: &Fields, note: &str) -> Value {
    let read = |field: &str| {
        fields
            .get(field)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
            .map(|value| value.clamp(0.0, 100.0))
    };
    json!({"session":read("session"),"weekly":read("weekly"),"source":"Manual","note":note})
}

pub fn read(kind: &str, fields: &Fields) -> Result<Value, &'static str> {
    let provider: &dyn UsageProvider = match kind {
        "ai-codex" => &codex::Codex,
        "ai-chatgpt" => &chatgpt::ChatGpt,
        "ai-claude" => &claude::Claude,
        "ai-gemini" => &gemini::Gemini,
        _ => return Err("Unknown AI usage provider."),
    };
    provider.read(fields)
}
