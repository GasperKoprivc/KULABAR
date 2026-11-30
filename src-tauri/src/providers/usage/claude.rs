use super::{UsageProvider, manual};
use crate::widgets::Fields;
use serde_json::Value;

pub struct Claude;
impl UsageProvider for Claude {
    fn read(&self, fields: &Fields) -> Result<Value, &'static str> {
        Ok(manual(
            fields,
            "Use Claude Code /usage to see the plan usage bars. KULABAR does not use Claude's private account endpoint.",
        ))
    }
}
