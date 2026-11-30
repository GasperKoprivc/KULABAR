use super::{UsageProvider, manual};
use crate::widgets::Fields;
use serde_json::Value;

pub struct Gemini;
impl UsageProvider for Gemini {
    fn read(&self, fields: &Fields) -> Result<Value, &'static str> {
        Ok(manual(
            fields,
            "Use Gemini CLI /stats model for quota information. A supported session-and-weekly subscription API is unavailable.",
        ))
    }
}
