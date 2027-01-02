//! The forms of the contract as JSON Schemas, for the editor or the program of whoever writes by it. A rule
//! that a form does not show is in the words of its keys.

use schemars::JsonSchema;
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

use crate::asked::Answered;
use crate::check::CheckRequest;
use crate::discovery::DiscoverRequest;
use crate::environment::{ExecuteRequest, ProvideRequest, ReleaseRequest};
use crate::manifest::{CONTRACT, Described};
use crate::protocol::{Answering, Request, VERSION};

/// The schema of a manifest, as TOML has it.
pub fn manifest() -> Value {
    let mut schema = of_written::<Described>();
    schema["properties"]["contract"] = json!({
        "description": "The number of the rules that the file is written by.",
        "type": "integer",
        "const": CONTRACT,
    });
    if let Some(Value::Array(required)) = schema.get_mut("required") {
        required.push(json!("contract"));
    }
    schema
}

/// The schema of the line that a check reads.
pub fn check_request() -> Value {
    request::<CheckRequest<'static>>("Request to a check")
}

/// The schema of the line that a check prints.
pub fn check_answer() -> Value {
    answer::<CheckRequest<'static>>("Answer of a check")
}

/// The schema of the line that is read by what looks at a project.
pub fn discover_request() -> Value {
    request::<DiscoverRequest<'static>>("Request to look at a project")
}

/// The schema of the line that is printed by what looks at a project.
pub fn discover_answer() -> Value {
    answer::<DiscoverRequest<'static>>("Answer to a look at a project")
}

/// The schema of the line that is read by what makes a place ready.
pub fn provide_request() -> Value {
    request::<ProvideRequest<'static>>("Request for a place to run commands in")
}

/// The schema of the line that is printed by what makes a place ready.
pub fn provide_answer() -> Value {
    answer::<ProvideRequest<'static>>("Answer to a request for a place")
}

/// The schema of the line that is read by what runs a command in a place.
pub fn execute_request() -> Value {
    request::<ExecuteRequest<'static>>("Request to run a command in a place")
}

/// The schema of the line that is printed by what runs a command in a place.
pub fn execute_answer() -> Value {
    answer::<ExecuteRequest<'static>>("Answer to a request to run a command")
}

/// The schema of the line that is read by what gives a place up.
pub fn release_request() -> Value {
    request::<ReleaseRequest<'static>>("Request to give a place up")
}

/// The schema of the line that is printed by what gives a place up.
pub fn release_answer() -> Value {
    answer::<ReleaseRequest<'static>>("Answer to a request to give a place up")
}

fn request<R: Answering + JsonSchema + 'static>(title: &str) -> Value {
    let settings = SchemaSettings::draft2020_12().for_serialize();
    let schema = settings.into_generator();
    let schema = schema.into_root_schema_for::<Request<'static, R>>();
    let mut schema = schema.to_value();
    in_one_line(&mut schema);
    is_always(&mut schema, "jsonrpc", VERSION);
    is_always(&mut schema, "method", R::OPERATION.name());
    schema["title"] = json!(title);
    schema
}

fn answer<R: Answering<Written: JsonSchema>>(title: &str) -> Value {
    let mut schema = of_written::<Answered<'static, R::Written>>();
    is_always(&mut schema, "jsonrpc", VERSION);
    schema["title"] = json!(title);
    schema
}

/// The schema of a form that people and their programs write. What they leave out is not there, and nothing is
/// ever null.
pub fn of_written<T: JsonSchema>() -> Value {
    let settings = SchemaSettings::draft2020_12().for_deserialize();
    let schema = settings.into_generator().into_root_schema_for::<T>();
    let mut schema = schema.to_value();
    in_one_line(&mut schema);
    drop_null(&mut schema);
    schema
}

/// Joins the lines of the descriptions in `schema`, which end where those of the code do.
fn in_one_line(schema: &mut Value) {
    match schema {
        Value::Object(keys) => {
            if let Some(Value::String(words)) = keys.get_mut("description") {
                *words = words.replace('\n', " ");
            }
            keys.values_mut().for_each(in_one_line);
        }
        Value::Array(values) => values.iter_mut().for_each(in_one_line),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

/// Notes in the `schema` that the `key` has this value and no other.
fn is_always(schema: &mut Value, key: &str, value: &str) {
    if let Some(key) = schema.pointer_mut(&format!("/properties/{key}")) {
        key["const"] = json!(value);
    }
}

/// Takes out of `schema` that a value can be null.
fn drop_null(schema: &mut Value) {
    let null = json!("null");
    match schema {
        Value::Object(keys) => {
            if keys.get("default") == Some(&Value::Null) {
                keys.remove("default");
            }
            if let Some(Value::Array(types)) = keys.get_mut("type") {
                types.retain(|kind| *kind != null);
                if let [only] = types.as_slice() {
                    let only = only.clone();
                    keys.insert("type".to_owned(), only);
                }
            }
            if let Some(Value::Array(forms)) = keys.get_mut("anyOf") {
                forms.retain(|form| form.get("type") != Some(&null));
                if let [Value::Object(only)] = forms.as_slice() {
                    let only = only.clone();
                    keys.remove("anyOf");
                    keys.extend(only);
                }
            }
            keys.values_mut().for_each(drop_null);
        }
        Value::Array(values) => values.iter_mut().for_each(drop_null),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}
