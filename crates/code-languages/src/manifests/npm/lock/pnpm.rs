//! `pnpm-lock.yaml`, by its lines: the file is written by a tool that always writes it the same way.

use std::ops::RangeInclusive;

use super::{Unread, Versions, lines};

/// The first and the last format that is known, by the number before the dot.
const FORMATS: RangeInclusive<u32> = 5..=9;

/// The last format that parts a name from its version by `/`.
const LAST_WITH_SLASHES: u32 = 5;

pub(super) fn read(text: &str) -> Result<Versions, Unread> {
    let mut found = Versions::default();
    let mut format = None;
    let mut is_inside = false;
    for (at, line) in lines(text) {
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("lockfileVersion:") {
            let own = rest.trim().trim_matches(['\'', '"']);
            let first = own.split('.').next().and_then(|own| own.parse().ok());
            let known = first.filter(|own| FORMATS.contains(own));
            format = Some(known.ok_or(Unread::Format(at))?);
            continue;
        }
        if !line.starts_with(' ') {
            is_inside = line == "packages:";
            continue;
        }
        let key = line.strip_prefix("  ").filter(|own| !own.starts_with(' '));
        if let (Some(key), Some(format), true) = (key, format, is_inside)
            && let Some((name, version)) = package(key, format)
        {
            found.add(name, version);
        }
    }
    if format.is_none() {
        return Err(Unread::Format(0..0));
    }
    Ok(found)
}

/// The name and the version in the key of a package.
fn package(key: &str, format: u32) -> Option<(&str, &str)> {
    let own = match key.strip_prefix('\'') {
        Some(quoted) => quoted.split('\'').next()?,
        None => key.split(": ").next()?.trim_end_matches(':'),
    };
    let own = own.strip_prefix('/').unwrap_or(own);
    // What stands behind is of the packages that it was put together with.
    let own = own.split('(').next()?;
    if format <= LAST_WITH_SLASHES {
        let (name, version) = own.rsplit_once('/')?;
        return Some((name, version.split('_').next()?));
    }
    own.rsplit_once('@')
}
