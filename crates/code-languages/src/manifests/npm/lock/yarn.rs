//! `yarn.lock` in both of its formats, by its lines.

use std::ops::RangeInclusive;

use super::{Unread, Versions, lines};
use crate::manifests::npm::dependencies::package_in;

/// The line by which the first format is known.
const FIRST: &str = "# yarn lockfile v1";

/// The entry that says which of the later formats it is, and those that are known.
const METADATA: &str = "__metadata:";
const LATER: RangeInclusive<u32> = 4..=8;

pub(super) fn read(text: &str) -> Result<Versions, Unread> {
    let mut found = Versions::default();
    let mut is_known = false;
    let mut is_metadata = false;
    let mut package = None;
    for (at, line) in lines(text) {
        if line == FIRST {
            is_known = true;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !line.starts_with(' ') {
            is_metadata = line == METADATA;
            package = if is_metadata { None } else { name_in(line) };
            if !is_known && !is_metadata {
                return Err(Unread::Format(at));
            }
            continue;
        }
        let Some(own) = line.strip_prefix("  version") else {
            continue;
        };
        let version = own.trim_start_matches(':').trim().trim_matches('"');
        if is_metadata {
            if !version.parse().is_ok_and(|own| LATER.contains(&own)) {
                return Err(Unread::Format(at));
            }
            is_known = true;
        } else if let Some(package) = package {
            found.add(package, version);
        }
    }
    if !is_known {
        return Err(Unread::Format(0..0));
    }
    Ok(found)
}

/// The package of an entry, which stands under everything that asks for it.
fn name_in(line: &str) -> Option<&str> {
    let own = line.trim_start_matches('"').trim_end_matches(':');
    let first = own.split('"').next()?.split(", ").next()?;
    let name = package_in(first)?;
    let range = first.strip_prefix(name)?.strip_prefix('@')?;
    // The name that code uses may be another one.
    let real = range.strip_prefix("npm:").and_then(package_in);
    Some(real.unwrap_or(name))
}
