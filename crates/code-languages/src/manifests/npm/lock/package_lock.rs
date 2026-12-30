//! `package-lock.json`.

use super::{Unread, Versions};
use crate::json_stream::{Part, Stream};
use crate::manifests::npm::dependencies::package_in;

/// The formats that are known.
const FORMATS: [&str; 3] = ["1", "2", "3"];

/// The directory that packages are put into.
const INSTALLED: &str = "node_modules/";

/// What a table of the file is for.
enum Place {
    Whole,
    /// The packages by the directories that they stand in.
    ByDirectory,
    /// The packages by their names, as the first format has them.
    ByName,
    Package {
        name: Option<String>,
        version: Option<String>,
        is_by_name: bool,
    },
    Else,
}

pub(super) fn read(text: &str) -> Result<Versions, Unread> {
    let mut stream = Stream::new(text);
    let mut found = Versions::default();
    let mut above: Vec<Place> = Vec::new();
    let mut key = None;
    let mut format = None;
    loop {
        let part = stream.part();
        let part = part.map_err(|broken| Unread::Broken(broken, stream.span()))?;
        let Some(part) = part else { break };
        match part {
            Part::Key(own) => {
                key = Some(own);
                continue;
            }
            Part::Begin { .. } => {
                let own = place(above.last(), key.as_deref());
                above.push(own);
            }
            Part::End => {
                if let Some(Place::Package {
                    name: Some(name),
                    version: Some(version),
                    ..
                }) = above.pop()
                {
                    add(&mut found, &name, &version);
                }
            }
            Part::Text(text) => {
                if let Some(Place::Package { name, version, .. }) = above.last_mut() {
                    match key.as_deref() {
                        Some("version") => *version = Some(text.into_owned()),
                        // It stands there under another name than its own.
                        Some("name") if name.is_some() => *name = Some(text.into_owned()),
                        _ => {}
                    }
                }
            }
            Part::Other(own) => {
                if key.as_deref() == Some("lockfileVersion") && matches!(above.as_slice(), [_]) {
                    format = Some((own, stream.span()));
                }
            }
        }
        key = None;
    }
    match format {
        Some((format, _)) if FORMATS.contains(&format) => Ok(found),
        Some((_, at)) => Err(Unread::Format(at)),
        None => Err(Unread::Format(0..0)),
    }
}

/// What a table is for by the one that it stands in.
fn place(above: Option<&Place>, key: Option<&str>) -> Place {
    let package = |name: Option<&str>, is_by_name| Place::Package {
        name: name.map(str::to_owned),
        version: None,
        is_by_name,
    };
    match (above, key) {
        (None, _) => Place::Whole,
        (Some(Place::Whole), Some("packages")) => Place::ByDirectory,
        (
            Some(
                Place::Whole
                | Place::Package {
                    is_by_name: true, ..
                },
            ),
            Some("dependencies"),
        ) => Place::ByName,
        (Some(Place::ByName), key) => package(key, true),
        (Some(Place::ByDirectory), Some(directory)) => {
            let installed = directory.rsplit_once(INSTALLED);
            package(installed.map(|(_, name)| name), false)
        }
        (Some(_), _) => Place::Else,
    }
}

fn add(found: &mut Versions, name: &str, version: &str) {
    let aliased = version.strip_prefix("npm:");
    let whole = aliased.and_then(|own| Some((own, package_in(own)?)));
    match whole {
        Some((own, name)) => {
            let version = own.strip_prefix(name).unwrap_or_default();
            found.add(name, version.trim_start_matches('@'));
        }
        None => found.add(name, version),
    }
}
