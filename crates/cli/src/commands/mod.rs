//! The commands. Each one reads its arguments, makes the calls it needs through the client, and
//! prints the answer; none decides what the server decides.

pub mod admin;
mod at_rest;
#[cfg(unix)]
pub mod candidate;
pub mod check;
pub mod code;
#[cfg(unix)]
pub mod compare;
mod consent;
pub mod doctor;
#[cfg(unix)]
pub mod extension;
#[cfg(unix)]
pub mod extension_host;
pub mod feedback;
pub mod files;
#[cfg(unix)]
mod fresh;
pub mod graph;
pub mod hook;
#[cfg(unix)]
pub mod init;
pub mod item;
mod items_table;
pub mod kb;
#[cfg(unix)]
mod kept;
mod kept_code;
pub mod labels;
#[cfg(unix)]
mod lock;
pub mod login;
pub mod messages;
pub mod news;
pub mod notes;
pub mod notify;
pub mod open;
mod paging;
pub mod ratchet;
pub mod run;
#[cfg(unix)]
mod said;
pub mod secret;
mod secret_input;
pub mod self_update;
pub mod slot;
#[cfg(unix)]
mod stop_signals;
pub mod sync;
pub mod tracker;
#[cfg(unix)]
mod trees_root;
pub mod try_out;
pub mod work;
#[cfg(unix)]
mod work_dir;
pub mod worktree;

use crate::cli::Command;
use crate::context::Context;
use crate::failure::Failure;

/// Runs a command.
///
/// # Errors
/// The command's [`Failure`].
pub async fn run(command: Command, ctx: &Context) -> Result<(), Failure> {
    match command {
        Command::Login(args) => login::login(args, ctx).await,
        Command::Whoami => login::whoami(ctx).await,
        Command::Open(args) => open::open(args, ctx).await,
        Command::Try(args) => try_out::try_out(args, ctx).await,
        Command::Status => work::status(ctx).await,
        Command::Items(args) => work::items(args, ctx).await,
        Command::Ready(args) => graph::ready(args, ctx).await,
        Command::Item(args) => item::show(args, ctx).await,
        Command::Edit(args) => item::edit(args, ctx).await,
        Command::Move(args) => item::move_item(args, ctx).await,
        Command::Hold(args) => item::hold(args, ctx).await,
        Command::Lift(args) => item::lift(args, ctx).await,
        Command::Note(args) => notes::note(args, ctx).await,
        Command::React(args) => notes::react(args, ctx).await,
        Command::File(command) => files::run(command, ctx).await,
        Command::Kb(command) => kb::run(command, ctx).await,
        Command::Follow(args) => news::follow(args, ctx).await,
        Command::Unfollow(args) => news::unfollow(args, ctx).await,
        Command::News(args) => news::news(args, ctx).await,
        Command::Label(args) => labels::label(args, ctx).await,
        Command::Stage(args) => item::stage(args, ctx).await,
        Command::Qa(args) => item::qa(args, ctx).await,
        Command::Drop(args) => item::drop(args, ctx).await,
        Command::Publish(args) => item::publish(args, ctx).await,
        Command::Link(args) => item::link(args, ctx).await,
        Command::Unlink(args) => item::unlink(args, ctx).await,
        Command::History(args) => item::history(args, ctx).await,
        Command::Dep(command) => graph::dep(command, ctx).await,
        Command::New(args) => work::new(*args, ctx).await,
        Command::Search(args) => work::search(args, ctx).await,
        Command::Claim(args) => work::claim(*args, ctx).await,
        Command::Takeover(args) => work::take_over(args, ctx).await,
        Command::Release(args) => work::release(args, ctx).await,
        Command::Done(args) => work::done(args, ctx).await,
        Command::Grant(args) => work::grant(args, ctx).await,
        Command::AskGrant(args) => work::ask_grant(args, ctx).await,
        Command::RevokeGrant(args) => work::revoke_grant(args, ctx).await,
        Command::Check(args) => check::check(args, ctx).await,
        Command::Send(args) => messages::send(args, ctx).await,
        Command::Inbox(args) => messages::inbox(args, ctx).await,
        Command::Ack(args) => messages::ack(args, ctx).await,
        Command::Escalate(args) => messages::escalate(args, ctx).await,
        Command::Notify(args) => notify::run(args, ctx).await,
        Command::Feedback(command) => feedback::feedback(command, ctx).await,
        Command::Thread(args) => messages::thread(args, ctx).await,
        Command::Read(args) => messages::read(args, ctx).await,
        Command::Slot(command) => slot::run(command, ctx).await,
        Command::Tracker(command) => tracker::run(command, ctx).await,
        Command::Worktree(command) => worktree::run(command, ctx).await,
        #[cfg(unix)]
        Command::Run(args) => run::run(*args, ctx).await,
        #[cfg(unix)]
        Command::Candidate(command) => candidate::run(command, ctx).await,
        #[cfg(unix)]
        Command::Compare(command) => compare::run(command, ctx),
        #[cfg(not(unix))]
        Command::Run(_) => Err(not_here("yw run")),
        #[cfg(not(unix))]
        Command::Candidate(_) => Err(not_here("yw candidate")),
        #[cfg(not(unix))]
        Command::Compare(_) => Err(not_here("yw compare")),
        Command::Sync(args) => sync::sync(args, ctx).await,
        Command::Mcp(args) => crate::mcp::serve(args, ctx).await,
        Command::SelfUpdate(args) => self_update::self_update(args, ctx).await,
        Command::Admin(command) => admin::run(command, ctx).await,
    }
}

/// That `command` does nothing on this system.
#[cfg(not(unix))]
pub fn not_here(command: &str) -> Failure {
    Failure::config(
        "unsupported",
        format!("{command} works on macOS and Linux."),
    )
}
