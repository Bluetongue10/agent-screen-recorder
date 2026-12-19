use serde_json::Value;

use crate::model::{Manifest, Transcript};

pub fn manifest_schema() -> Value {
    serde_json::to_value(schemars::schema_for!(Manifest)).expect("schema serializes")
}

pub fn transcript_schema() -> Value {
    serde_json::to_value(schemars::schema_for!(Transcript)).expect("schema serializes")
}

/// Pretty JSON with a trailing newline, as committed under `schema/`.
pub fn to_pretty(v: &Value) -> String {
    let mut s = serde_json::to_string_pretty(v).expect("json serializes");
    s.push('\n');
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn committed(name: &str) -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schema/").to_string() + name;
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
    }

    #[test]
    fn committed_schemas_match_generated() {
        assert_eq!(committed("manifest.schema.json"), to_pretty(&manifest_schema()), "run `showtell schema manifest > schema/manifest.schema.json`");
        assert_eq!(committed("transcript.schema.json"), to_pretty(&transcript_schema()), "run `showtell schema transcript > schema/transcript.schema.json`");
    }
}
