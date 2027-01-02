//! The `yw` binary against the real server router on an ephemeral port: each command's output
//! and exit status, the nearest `.yw.toml` of a nested checkout, a configuration copied into the
//! wrong clone, a range of commits checked in a real git repository, and a server that cannot be
//! reached. Every variable the binary reads is set on the child process.

#[cfg(test)]
mod support;

#[cfg(test)]
mod admin;
#[cfg(test)]
#[cfg(unix)]
mod candidate;
#[cfg(test)]
mod check;
#[cfg(test)]
mod checkouts;
#[cfg(test)]
mod code;
#[cfg(test)]
mod code_team;
#[cfg(test)]
mod config_files;
#[cfg(test)]
mod edits;
#[cfg(test)]
#[cfg(unix)]
mod extension;
#[cfg(test)]
#[cfg(unix)]
mod extension_cases;
#[cfg(test)]
#[cfg(unix)]
mod extension_host;
#[cfg(test)]
mod failures;
#[cfg(test)]
mod files;
#[cfg(test)]
mod hook;
#[cfg(test)]
#[cfg(unix)]
mod init;
#[cfg(test)]
#[cfg(unix)]
mod init_readers;
#[cfg(test)]
mod invitations;
#[cfg(test)]
mod kb;
#[cfg(test)]
mod labels;
#[cfg(test)]
mod login;
#[cfg(test)]
mod mcp;
#[cfg(test)]
mod messages;
#[cfg(test)]
#[cfg(unix)]
mod newer_journal;
#[cfg(test)]
mod notes;
#[cfg(test)]
mod notify;
#[cfg(test)]
mod older_name;
#[cfg(test)]
#[cfg(unix)]
mod open;
#[cfg(test)]
#[cfg(unix)]
mod pipelines;
#[cfg(test)]
mod project;
#[cfg(test)]
#[cfg(unix)]
mod proposals;
#[cfg(test)]
mod push;
#[cfg(test)]
mod ratchet;
#[cfg(test)]
mod report;
#[cfg(test)]
#[cfg(unix)]
mod reset_state;
#[cfg(test)]
#[cfg(unix)]
mod run_tell;
#[cfg(test)]
mod shell;
#[cfg(test)]
mod slots;
#[cfg(test)]
mod tracker;
#[cfg(test)]
#[cfg(unix)]
mod try_out;
#[cfg(test)]
mod versions;
#[cfg(test)]
mod work;
#[cfg(test)]
#[cfg(unix)]
mod worktrees;
