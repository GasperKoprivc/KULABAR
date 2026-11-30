use super::{UsageProvider, manual};
use crate::widgets::Fields;
use serde_json::Value;

pub struct ChatGpt;
impl UsageProvider for ChatGpt {
    fn read(&self, fields: &Fields) -> Result<Value, &'static str> {
        Ok(manual(
            fields,
            "ChatGPT does not publish its account usage windows through a supported local or public API. Enter the percentages from ChatGPT.",
        ))
    }
}
