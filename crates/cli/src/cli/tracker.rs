//! `yw tracker` as clap reads it.

use std::path::PathBuf;

use clap::{Args, Subcommand};

/// `yw tracker`.
#[derive(Debug, Subcommand)]
pub enum TrackerCommand {
    /// Your GitHub token, which yw acts on GitHub with in your name.
    #[command(subcommand)]
    Token(TrackerTokenCommand),
    /// Show where the project's writes to GitHub stand: how many wait, run, are done or need a
    /// person, the tokens GitHub asked yw to slow down for, when the last passes ended, what they
    /// could not read, how far the forge has read each repository's pull requests, and the
    /// blocked and failed writes with their ids and reasons.
    Status,
    /// File a comment on an issue or a pull request, posted in your name. The same --key posts it
    /// once however often you file it, so a command run again after a lost answer is safe.
    Comment(TrackerCommentArgs),
    /// Queue a blocked or failed write again, with every attempt back: one of your own, or, as an
    /// admin, anyone's. One blocked because its author left the project is written with your
    /// token from then on. Issue label attestations cannot be transferred.
    Retry(TrackerActionArgs),
    /// Drop a write that has not been made, so it never is: one of your own, or, as an admin,
    /// anyone's.
    Cancel(TrackerActionArgs),
}

/// `yw tracker comment`.
#[derive(Debug, Args)]
pub struct TrackerCommentArgs {
    /// The repository, `owner/name`, as the tracker settings list it.
    #[arg(long)]
    pub repo: String,
    /// The issue's or pull request's number.
    #[arg(long)]
    pub number: u64,
    /// The key the comment is filed under: up to 100 letters, digits and `._:/#-`.
    #[arg(long)]
    pub key: String,
    /// The file holding the comment, or `-` to read it from standard input.
    #[arg(long, value_name = "FILE")]
    pub body_file: PathBuf,
}

/// `yw tracker retry` and `yw tracker cancel`.
#[derive(Debug, Args)]
pub struct TrackerActionArgs {
    /// The write's id, as `yw tracker status` lists it.
    pub id: u64,
}

/// `yw tracker token`.
#[derive(Debug, Subcommand)]
pub enum TrackerTokenCommand {
    /// Store your GitHub token: pasted at the prompt (not shown), piped in on standard input, or
    /// with --from-gh taken from `gh auth token`. Never give it as an argument. GitHub is asked
    /// whose it is first; it needs the repo and project scopes.
    Set(TrackerTokenSetArgs),
    /// Delete your GitHub token for this project from this yw server, which finishes the call or
    /// the reading it has already begun and then does nothing on GitHub in your name for the project
    /// unless you store one again.
    Clear,
    /// Show whose your stored token is, its scopes, and whether yw can use it.
    Status(TrackerTokenStatusArgs),
}

/// `yw tracker token set`.
#[derive(Debug, Args)]
pub struct TrackerTokenSetArgs {
    /// Take the token gh is signed in with (`gh auth token`) instead of reading it.
    #[arg(long)]
    pub from_gh: bool,
}

/// `yw tracker token status`.
#[derive(Debug, Args)]
pub struct TrackerTokenStatusArgs {
    /// Show every member's token instead of yours (admins only).
    #[arg(long)]
    pub all: bool,
}
