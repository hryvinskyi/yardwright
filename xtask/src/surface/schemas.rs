//! The JSON Schemas of what the authors of extensions write and read, out of the types that yw itself reads
//! and writes it by.

use std::collections::BTreeMap;

use serde_json::Value;
use yw_extension::schema::{
    check_answer, check_request, discover_answer, discover_request, manifest,
};
use yw_extension_stand::schema as cases;

/// Each file in [`SCHEMAS`] with what it is to hold.
///
/// [`SCHEMAS`]: super::SCHEMAS
pub(super) fn rendered() -> Vec<(&'static str, String)> {
    let schemas = [
        ("docs/schemas/extension.schema.json", manifest()),
        ("docs/schemas/check-request.schema.json", check_request()),
        ("docs/schemas/check-answer.schema.json", check_answer()),
        (
            "docs/schemas/discover-request.schema.json",
            discover_request(),
        ),
        (
            "docs/schemas/discover-answer.schema.json",
            discover_answer(),
        ),
        ("docs/schemas/cases.schema.json", cases()),
    ];
    let rendered = schemas.map(|(file, schema)| (file, format!("{:#}\n", sorted(schema))));
    rendered.into()
}

/// The same with the keys of each object by the alphabet. Whether a JSON object keeps the order in which it was
/// made is up to what else is built together with this.
fn sorted(value: Value) -> Value {
    match value {
        Value::Object(keys) => {
            let keys: BTreeMap<String, Value> = keys
                .into_iter()
                .map(|(key, value)| (key, sorted(value)))
                .collect();
            Value::Object(keys.into_iter().collect())
        }
        Value::Array(values) => Value::Array(values.into_iter().map(sorted).collect()),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => value,
    }
}
