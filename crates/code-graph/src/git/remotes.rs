//! The names that a repository has elsewhere.

#[cfg(test)]
#[path = "remotes_tests.rs"]
mod tests;

use std::collections::BTreeSet;

use super::{Repo, text};

impl Repo {
    /// The host and the path of each remote, as in `example.com/acme/widgets`. Empty when there is none
    /// with a host, or when Git does not tell.
    pub(crate) fn remotes(&self) -> BTreeSet<String> {
        let form = ["config", "--get-regexp", r"^remote\..*\.url$"];
        let told = text(&self.root, &form).unwrap_or_default();
        // Each line is the key and the address, with a space between them.
        let addresses = told.lines().filter_map(|line| line.split_once(' '));
        addresses
            .filter_map(|(_, address)| host_and_path(address))
            .collect()
    }
}

/// The host and the path of an address, without who signs in, the port and the ending of Git. None for
/// a directory of this machine.
fn host_and_path(address: &str) -> Option<String> {
    let (host, path) = match address.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        // The short form `user@host:path`. A slash before the colon makes it a directory, and one
        // letter there is a drive.
        None => address
            .split_once(':')
            .filter(|(host, _)| !host.contains('/') && host.len() > 1)?,
    };
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if host.is_empty() || path.is_empty() {
        return None;
    }
    Some(format!("{}/{path}", host.to_ascii_lowercase()))
}
