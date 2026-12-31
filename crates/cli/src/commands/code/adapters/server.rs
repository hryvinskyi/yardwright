//! A language server. It reads the files of the checkout from the disk, and is told the text of each file
//! that it is asked about.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use yw_code_graph::ports::{About, AdapterFault, AskedAt, RunningAdapter};
use yw_code_model::adapter::{
    FetchedFile, FileAsked, Located, Operation, StatedLocation, StatedPlace,
};
use yw_code_model::names::{Language, RelativePath};
use yw_code_model::place::{Encoding, Place};

use super::host::{Hello, Launch};
use super::process::{Listener, Process};

/// How often something that a server put off is asked again.
const MOST_AGAIN: usize = 2;

/// How long is waited before that.
const PAUSE: Duration = Duration::from_millis(100);

/// How long a server is quiet once it has read the checkout. Between two steps of that it says nothing
/// for a moment too.
const QUIET: Duration = Duration::from_millis(700);

/// The protocol: the files changed while it was at work.
const CONTENT_MODIFIED: i64 = -32_801;

/// The protocol: the server gave the work up.
const SERVER_CANCELLED: i64 = -32_802;

/// A server that was greeted.
pub(super) struct Server {
    process: Process,
    timeout: Duration,
    root: PathBuf,
    encoding: Encoding,
    opened: BTreeSet<RelativePath>,
    works: Works,
}

/// What a server says that it is at work on.
#[derive(Default)]
struct Works {
    open: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Told {
    method: String,
    #[serde(default)]
    params: Value,
}

impl Listener for Works {
    fn question(&mut self, method: &str, params: &Value) -> Value {
        match method {
            // It has no settings for any of the parts that the server asks for.
            "workspace/configuration" => {
                let parts = params.get("items").and_then(Value::as_array);
                Value::Array(vec![Value::Null; parts.map_or(0, Vec::len)])
            }
            "workspace/applyEdit" => json!({"applied": false}),
            _ => Value::Null,
        }
    }

    fn notice(&mut self, message: &[u8]) {
        let Ok(told) = serde_json::from_slice::<Told>(message) else {
            return;
        };
        if told.method != "$/progress" {
            return;
        }
        let work = told.params.get("token").map(Value::to_string);
        let kind = told.params.pointer("/value/kind").and_then(Value::as_str);
        match (work, kind) {
            (Some(work), Some("begin")) => {
                self.open.insert(work);
            }
            (Some(work), Some("end")) => {
                self.open.remove(&work);
            }
            _ => {}
        }
    }
}

impl Server {
    /// Greets a server and waits until it has read the checkout, as far as it says so.
    pub(super) fn greet(
        mut process: Process,
        launch: &Launch<'_>,
        about: &About<'_>,
    ) -> Result<(Self, Hello), AdapterFault> {
        let until = Instant::now() + launch.start;
        let mut works = Works::default();
        let root = uri(about.root);
        let name = about.root.file_name().map(|name| name.to_string_lossy());
        let links = json!({"linkSupport": true});
        let hello = json!({
            "processId": std::process::id(),
            "clientInfo": {
                "name": env!("CARGO_PKG_NAME"), "version": env!("CARGO_PKG_VERSION"),
            },
            "rootUri": root,
            "workspaceFolders": [{"uri": root, "name": name}],
            "initializationOptions": launch.initialization,
            "capabilities": {
                "general": {"positionEncodings": ["utf-8", "utf-16", "utf-32"]},
                "window": {"workDoneProgress": true},
                "workspace": {"configuration": true, "workspaceFolders": true},
                "textDocument": {
                    "definition": links, "implementation": links, "references": {},
                },
            },
        });
        let answer = process.ask("initialize", &hello, launch.start, &mut works)?;
        let answer = answer.map_err(|fault| {
            AdapterFault::broken(format!("it answered with the error {}", fault.code))
        })?;
        let can = answer.get("capabilities").unwrap_or(&Value::Null);
        let encoding = match can.get("positionEncoding").and_then(Value::as_str) {
            Some("utf-8") => Encoding::Utf8,
            None | Some("utf-16") => Encoding::Utf16,
            Some("utf-32") => Encoding::Utf32,
            Some(_) => return Err(AdapterFault::broken("it counts columns in no known unit")),
        };
        let does = |key: &str| {
            let capability = can.get(key).unwrap_or(&Value::Null);
            !matches!(capability, Value::Null | Value::Bool(false))
        };
        let operations = [
            (Operation::Definition, "definitionProvider"),
            (Operation::References, "referencesProvider"),
            (Operation::Implementations, "implementationProvider"),
        ];
        let operations = operations.into_iter().filter(|(_, key)| does(key));
        let version = answer
            .pointer("/serverInfo/version")
            .and_then(Value::as_str);
        let hello = Hello {
            // One that does not say its version has only its file to be known by.
            version: version.map_or_else(
                || format!("{:.12}", launch.digest.to_string()),
                str::to_owned,
            ),
            operations: operations.map(|(operation, _)| operation).collect(),
            languages: None,
        };
        let mut server = Self {
            process,
            timeout: launch.timeout,
            root: about.root.to_owned(),
            encoding,
            opened: BTreeSet::new(),
            works,
        };
        server.process.tell("initialized", &json!({}));
        if !launch.granted.is_empty() {
            server.wait_until_quiet(until, launch.start)?;
        }
        server.process.look();
        Ok((server, hello))
    }

    fn wait_until_quiet(&mut self, until: Instant, limit: Duration) -> Result<(), AdapterFault> {
        loop {
            let quiet = (Instant::now() + QUIET).min(until);
            let was_at_work = !self.works.open.is_empty();
            // An answer that comes now belongs to nothing that was asked.
            let _ = self.process.next(quiet, &mut self.works)?;
            if !was_at_work && self.works.open.is_empty() && Instant::now() >= quiet {
                return Ok(());
            }
            if Instant::now() >= until {
                return Err(AdapterFault::silent(format!(
                    "it is still at work on the checkout after {} ms: start_ms in its entry gives it longer",
                    limit.as_millis()
                )));
            }
        }
    }

    fn open(&mut self, at: &AskedAt<'_>) {
        let path = &at.place.path;
        if !self.opened.insert(path.clone()) {
            return;
        }
        let file = json!({"textDocument": {
            "uri": uri(&self.root.join(path.as_str())), "languageId": language_id(at.language, path),
            "version": 1, "text": at.text,
        }});
        self.process.tell("textDocument/didOpen", &file);
    }

    /// The path of a file from the root; the name as the server gave it when it is none of the checkout.
    fn path(&self, uri: &str) -> String {
        let file = uri.strip_prefix("file://").and_then(decoded);
        let path = file.as_deref().map(Path::new);
        let path = path.and_then(|path| path.strip_prefix(&self.root).ok());
        let path = path.and_then(Path::to_str);
        path.map_or_else(|| uri.to_owned(), str::to_owned)
    }

    /// A place of an answer, which is a location or a link to one.
    fn stated(&self, one: &Value) -> Option<StatedLocation> {
        let (uri, start) = match one.get("targetUri") {
            Some(uri) => (uri, one.pointer("/targetSelectionRange/start")?),
            None => (one.get("uri")?, one.pointer("/range/start")?),
        };
        let number = |key: &str| {
            let number = start.get(key).and_then(Value::as_u64);
            u32::try_from(number?).ok()?.checked_add(1)
        };
        Some(StatedLocation {
            path: self.path(uri.as_str()?),
            digest: None,
            at: StatedPlace::LineAndColumn {
                place: Place {
                    line: number("line")?,
                    column: number("character")?,
                },
                encoding: self.encoding,
            },
        })
    }
}

impl RunningAdapter for Server {
    fn facts(&mut self, _file: &FileAsked) -> Result<FetchedFile, AdapterFault> {
        Err(AdapterFault::refused("a language server gives no facts"))
    }

    fn locate(&mut self, operation: Operation, at: AskedAt<'_>) -> Result<Located, AdapterFault> {
        let method = match operation {
            Operation::Definition => "textDocument/definition",
            Operation::References => "textDocument/references",
            Operation::Implementations => "textDocument/implementation",
            Operation::Facts | Operation::Consumers | Operation::Overview => {
                let refused = format!("a language server cannot be asked for {operation}");
                return Err(AdapterFault::refused(refused));
            }
        };
        self.open(&at);
        let character = column(&at, self.encoding)
            .ok_or_else(|| AdapterFault::refused("the place is not in the text"))?;
        let mut asked = json!({
            "textDocument": {"uri": uri(&self.root.join(at.place.path.as_str()))},
            "position": {"line": at.place.place.line.saturating_sub(1), "character": character},
        });
        if operation == Operation::References {
            asked["context"] = json!({"includeDeclaration": false});
        }
        let mut again = 0;
        let answer = loop {
            let works = &mut self.works;
            match self.process.ask(method, &asked, self.timeout, works)? {
                Ok(answer) => break answer,
                Err(fault)
                    if [CONTENT_MODIFIED, SERVER_CANCELLED].contains(&fault.code)
                        && again < MOST_AGAIN =>
                {
                    again += 1;
                    thread::sleep(PAUSE);
                }
                Err(fault) => {
                    let refused = format!("it answered with the error {}", fault.code);
                    return Err(AdapterFault::refused(refused));
                }
            }
        };
        let places = match answer {
            Value::Null => Vec::new(),
            Value::Array(places) => places,
            place @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                vec![place]
            }
        };
        let read: Option<Vec<_>> = places.iter().map(|one| self.stated(one)).collect();
        let locations = read
            .ok_or_else(|| AdapterFault::refused("its answer has not the form of the protocol"))?;
        Ok(Located {
            revision: None,
            locations,
        })
    }

    fn overview(&mut self, _question: &str) -> Result<String, AdapterFault> {
        Err(AdapterFault::refused("a language server gives no overview"))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.process.say_farewell(Some("exit"), &mut self.works);
    }
}

/// How many units stand before a place in its line.
fn column(at: &AskedAt<'_>, encoding: Encoding) -> Option<usize> {
    let end = usize::try_from(at.place.span.start).ok()?;
    let bytes = usize::try_from(at.place.place.column.checked_sub(1)?).ok()?;
    let before = at.text.get(end.checked_sub(bytes)?..end)?;
    Some(match encoding {
        Encoding::Utf8 => before.len(),
        Encoding::Utf16 => before.encode_utf16().count(),
        Encoding::Utf32 => before.chars().count(),
    })
}

/// The name that the protocol has for the language of a file.
fn language_id<'a>(language: &'a Language, path: &RelativePath) -> &'a str {
    let ending = path.file_name().rsplit_once('.').map(|(_, ending)| ending);
    match ending {
        Some("tsx") => "typescriptreact",
        Some("jsx") => "javascriptreact",
        _ => language.as_str(),
    }
}

/// The URI of a file. Every byte that is not plain is written by its number.
fn uri(path: &Path) -> String {
    let mut uri = "file://".to_owned();
    for byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(byte) {
            uri.push(char::from(*byte));
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// The text behind the numbers of a URI; none when it is none.
fn decoded(uri: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = uri.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' {
            let mut digit = || char::from(rest.next()?).to_digit(16);
            let (high, low) = (digit()?, digit()?);
            u8::try_from(high * 16 + low).ok()?
        } else {
            byte
        });
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use yw_code_model::adapter::AskedPlace;
    use yw_code_model::digest::Digest;
    use yw_code_model::place::Span;

    use super::*;

    #[test]
    fn a_column_is_counted_in_the_unit_that_the_server_chose() {
        // The globe is four bytes, two units of UTF-16 and one character.
        let text = "one\n🌍 send";
        let place = AskedPlace {
            path: RelativePath::parse("one.php").unwrap(),
            digest: Digest::of(text.as_bytes()),
            span: Span { start: 9, end: 13 },
            place: Place { line: 2, column: 6 },
            qualified: None,
        };
        let at = AskedAt {
            place: &place,
            language: &Language::parse("php").unwrap(),
            text,
        };
        for (encoding, units) in [
            (Encoding::Utf8, 5),
            (Encoding::Utf16, 3),
            (Encoding::Utf32, 2),
        ] {
            assert_eq!(column(&at, encoding), Some(units), "{encoding:?}");
        }
    }
}
