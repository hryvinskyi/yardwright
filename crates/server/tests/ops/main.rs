//! The server's operations through its binary and its library over real SQLite files: the admin
//! commands and the tokens they print, a project moved to another server, one deleted, snapshots and their
//! retention, the retention of records, restores and the hold that keeps them offline, migrations,
//! stopping on SIGTERM, and what the log leaves out.

#[cfg(test)]
mod support;

#[cfg(test)]
mod admin;
#[cfg(test)]
mod indexing;
#[cfg(test)]
mod logs;
#[cfg(test)]
#[cfg(feature = "embed")]
mod meaning;
#[cfg(test)]
mod project_end;
#[cfg(test)]
mod project_move;
#[cfg(test)]
mod restore;
#[cfg(test)]
mod retention;
#[cfg(test)]
#[cfg(unix)]
mod shutdown;
#[cfg(test)]
mod snapshots;
