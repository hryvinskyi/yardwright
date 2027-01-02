//! The server's operations through its binary and its library over real SQLite files: the admin
//! commands and the tokens they print, a project moved to another server, one deleted, snapshots and their
//! retention, the retention of records, the links to moved documents, restores and the hold that keeps them offline, migrations,
//! stopping on SIGTERM, what the log leaves out, and the file that the graphs of code are kept in.

#[cfg(test)]
mod library;
#[cfg(test)]
mod support;

#[cfg(test)]
mod admin;
#[cfg(test)]
mod files_beside;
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
mod relinking;
#[cfg(test)]
mod restore;
#[cfg(test)]
mod retention;
#[cfg(test)]
#[cfg(unix)]
mod shutdown;
#[cfg(test)]
mod snapshots;
