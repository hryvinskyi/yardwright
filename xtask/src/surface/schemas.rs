//! The JSON Schemas of what the authors of extensions write and read, out of the types that yw itself reads
//! and writes it by.

use std::collections::BTreeMap;

use serde_json::Value;
use yw_extension::schema::{
    check_answer, check_request, discover_answer, discover_request, execute_answer,
    execute_request, manifest, provide_answer, provide_request, release_answer, release_request,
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
        (
            "docs/schemas/provide-request.schema.json",
            provide_request(),
        ),
        ("docs/schemas/provide-answer.schema.json", provide_answer()),
        (
            "docs/schemas/execute-request.schema.json",
            execute_request(),
        ),
        ("docs/schemas/execute-answer.schema.json", execute_answer()),
        (
            "docs/schemas/release-request.schema.json",
            release_request(),
        ),
        ("docs/schemas/release-answer.schema.json", release_answer()),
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
