//! What each command of the command line does, and the status it exits with: 0 when it did what
//! it was asked, 1 when it refused or failed, 2 when the configuration is refused.
//!
//! The server logs JSON lines to standard output. Every other command writes its answer to
//! standard output and its log to standard error; a command that issues a token writes the token
//! alone on standard output and the sentence about it on standard error, so a script can capture
//! the token and nothing else.
//!
//! Both logs keep `YW_LOG` as the level of yw's own lines, and write what the HTTP, TLS and
//! mail clients log only from a warning up: a client logs at debug what it sends, and the address
//! a Telegram bot is called at holds its token.

mod project;

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use tracing::Subscriber;
use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

use yw_app::token::SecretToken;
use yw_app::use_cases::{CreateMemberInput, InitProjectInput, NewMember, UseCases};
use yw_app::{AppError, Operator};
use yw_domain::config_names::{Ignored, ReadInPlace};
use yw_domain::ids::ThreadId;
use yw_domain::member::Role;
use yw_domain::project::ProjectSlug;
use yw_store_sqlite::SqliteStore;

use crate::adapters::{BroadcastNotifier, SystemClock};
use crate::cli::{
    AdminCommand, Cli, Command, MemberCommand, ProjectCommand, ThreadCommand, TokenCommand,
};
use crate::config::{Config, ignored_names};
use crate::database_file::DatabaseFile;
use crate::hold::{DatabaseHold, HoldError};
use crate::restore::restore;
use crate::serve::{ServeError, serve, shutdown_signal, use_cases};
use crate::snapshot::Snapshots;

use project::ImportKeys;

/// The crates whose own lines are written only from a warning up, whatever `YW_LOG` says: the
/// HTTP, TLS and mail clients, which log what they send at debug.
const CLIENT_TARGETS: [&str; 6] = ["reqwest", "hyper", "hyper_util", "h2", "rustls", "lettre"];

/// A command's outcome when it did not do what it was asked.
enum Failed {
    /// The configuration is refused (status 2).
    Config(String),
    /// The command refused or failed (status 1).
    Refused(String),
}

/// Runs the command `cli` names, reading the configuration through `lookup`.
///
/// Every command that reads the configuration opens the database file in use for the configured
/// one (see [`DatabaseFile::in_use`]), and logs once which file that is when it stands in for the
/// configured one. A restore writes where its command line says, whatever the configuration.
///
/// `read_in_place` are the older variable names the environment was read under, and `ignored`
/// the older names set beside new ones to other values: every command that reads the
/// configuration refuses an ignored name of where the data lives, and logs a warning for each
/// other one once its log is set up.
pub async fn run(
    cli: Cli,
    lookup: impl Fn(&str) -> Option<String>,
    read_in_place: &[ReadInPlace],
    ignored: &[Ignored],
) -> ExitCode {
    let configured = || {
        let warned = ignored_names(ignored).map_err(|error| Failed::Config(error.to_string()))?;
        let mut config =
            Config::from_lookup(&lookup).map_err(|error| Failed::Config(error.to_string()))?;
        let database = DatabaseFile::in_use(&config.database, Path::exists);
        config.database.clone_from(&database.served);
        let notices: Vec<String> = read_in_place
            .iter()
            .map(ToString::to_string)
            .chain(warned.iter().map(ToString::to_string))
            .collect();
        Ok::<_, Failed>((config, Notices { notices, database }))
    };
    let outcome = match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => match configured() {
            Ok((config, notices)) => serve_until_stopped(config, &notices).await,
            Err(failed) => Err(failed),
        },
        Command::Migrate => match configured() {
            Ok((config, notices)) => {
                log_to_stderr(config.log);
                notices.log();
                migrate(&config.database).await
            }
            Err(failed) => Err(failed),
        },
        Command::Admin(command) => match configured() {
            Ok((config, notices)) => {
                log_to_stderr(config.log);
                notices.log();
                admin(command, &config).await
            }
            Err(failed) => Err(failed),
        },
        Command::Restore(args) => {
            log_to_stderr(LevelFilter::INFO);
            restore_offline(&args.snapshot, &args.to).await
        }
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failed::Config(sentence)) => {
            eprintln!("yw-server: {sentence}.");
            ExitCode::from(2)
        }
        Err(Failed::Refused(sentence)) => {
            eprintln!("yw-server: {sentence}.");
            ExitCode::FAILURE
        }
    }
}

/// What a command logs about its configuration once its log is set up.
struct Notices {
    /// The sentences about the environment's variable names.
    notices: Vec<String>,
    /// The database file in use.
    database: DatabaseFile,
}

impl Notices {
    /// Logs each sentence about the environment's variable names as a warning, and which database
    /// file is served when it stands in for the configured one.
    fn log(&self) {
        for notice in &self.notices {
            tracing::warn!("{notice}");
        }
        self.database.announce();
    }
}

async fn serve_until_stopped(config: Config, notices: &Notices) -> Result<(), Failed> {
    logger(config.log, std::io::stdout).init();
    notices.log();
    serve(config, shutdown_signal())
        .await
        .map_err(|error| match error {
            ServeError::Channel(_) | ServeError::TokenKey(_) | ServeError::GitHub(_) => {
                Failed::Config(error.to_string())
            }
            ServeError::Held(_)
            | ServeError::Lock(_)
            | ServeError::Database(_)
            | ServeError::Bind(_)
            | ServeError::Serve(_) => {
                tracing::error!(error = ?error, "the server stopped");
                Failed::Refused(error.to_string())
            }
        })
}

async fn restore_offline(snapshot: &Path, target: &Path) -> Result<(), Failed> {
    let restored = restore(snapshot, target).await.map_err(|error| {
        tracing::warn!(cause = ?error, "the restore refused or failed");
        Failed::Refused(error.to_string())
    })?;
    println!(
        "Restored {} into {} ({} bytes). Start the server on it with YW_DATABASE={}.",
        snapshot.display(),
        restored.database.display(),
        restored.bytes,
        restored.database.display()
    );
    Ok(())
}

async fn migrate(database: &Path) -> Result<(), Failed> {
    let _hold = DatabaseHold::take(database).map_err(|error| match error {
        HoldError::Held { .. } => Failed::Refused(format!(
            "a running server, a restore or another migration holds {}; stop it first",
            database.display()
        )),
        HoldError::Io { .. } => Failed::Refused(error.to_string()),
    })?;
    let store = open_existing(database).await?;
    store.close().await;
    println!("The schema of {} is up to date.", database.display());
    Ok(())
}

/// Runs an admin command on the database. The key files of an import are read first and the file to
/// import is looked at, so one that cannot be used is refused before the database is opened or
/// made; no other command reads a key.
async fn admin(command: AdminCommand, config: &Config) -> Result<(), Failed> {
    let keys = if let AdminCommand::Project(ProjectCommand::Import(args)) = &command {
        let keys = ImportKeys::load(config.token_key.as_deref(), args)?;
        project::refuse_no_export(&args.file)?;
        keys
    } else {
        ImportKeys::default()
    };
    let store = match &command {
        AdminCommand::Init(_) => open(&config.database).await?,
        AdminCommand::Project(ProjectCommand::Import(_)) => {
            open_for_import(&config.database).await?
        }
        AdminCommand::Member(_)
        | AdminCommand::Token(_)
        | AdminCommand::Thread(_)
        | AdminCommand::Project(_)
        | AdminCommand::Snapshot => open_existing(&config.database).await?,
    };
    let done = admin_on(command, config, keys, &store).await;
    store.close().await;
    done
}

async fn admin_on(
    command: AdminCommand,
    config: &Config,
    keys: ImportKeys,
    store: &Arc<SqliteStore>,
) -> Result<(), Failed> {
    let app = use_cases(store.clone(), Arc::new(BroadcastNotifier::new(1)));
    match command {
        AdminCommand::Init(args) => {
            let created = app
                .init_project
                .execute(InitProjectInput {
                    slug: args.project,
                    admin: NewMember {
                        handle: args.admin,
                        display_name: args.name,
                        external_login: args.login,
                    },
                })
                .await
                .map_err(refused)?;
            show_token(
                &format!(
                    "Created the project '{}' with its admin '{}'.",
                    created.project.slug, created.admin.handle
                ),
                &created.token,
            );
        }
        AdminCommand::Member(MemberCommand::Add(args)) => {
            let operator = operator(&app, &args.project).await?;
            let created = app
                .create_member
                .execute(
                    &operator,
                    CreateMemberInput {
                        member: NewMember {
                            handle: args.handle,
                            display_name: args.name,
                            external_login: args.login,
                        },
                        role: Role::from(args.role),
                    },
                )
                .await
                .map_err(refused)?;
            show_token(
                &format!(
                    "Added '{}' to the project '{}'.",
                    created.member.handle, args.project
                ),
                &created.token,
            );
        }
        AdminCommand::Member(MemberCommand::Remove(args)) => {
            let operator = operator(&app, &args.project).await?;
            let removed = app
                .remove_member
                .execute(&operator, &args.handle)
                .await
                .map_err(refused)?;
            println!(
                "Removed '{}' from the project '{}': {} token(s) revoked, {} browser session(s) ended, {} claim(s) released, {} slot hold(s) ended, {} queue place(s) and {} offer(s) given up. Their messages stay.",
                removed.member.handle,
                args.project,
                removed.tokens_revoked,
                removed.ui_sessions_ended,
                removed.released.len(),
                removed.slots.held.len(),
                removed.slots.waited.len(),
                removed.slots.offered.len()
            );
        }
        AdminCommand::Thread(ThreadCommand::Delete(args)) => {
            let operator = operator(&app, &args.project).await?;
            let deleted = app
                .delete_thread
                .execute(&operator, ThreadId(args.thread))
                .await
                .map_err(refused)?;
            println!(
                "Deleted conversation {} of the project '{}' with its {} message(s).",
                deleted.thread, args.project, deleted.messages
            );
        }
        AdminCommand::Token(TokenCommand::Rotate(args)) => {
            let operator = operator(&app, &args.project).await?;
            let rotated = app
                .rotate_token
                .execute(&operator, &args.handle)
                .await
                .map_err(refused)?;
            show_token(
                &format!(
                    "Revoked every token of '{}' in the project '{}'.",
                    rotated.member.handle, args.project
                ),
                &rotated.token,
            );
        }
        AdminCommand::Project(command) => {
            project::run(command, keys, &config.database, store.clone(), &app).await?;
        }
        AdminCommand::Snapshot => {
            let Some(settings) = &config.snapshots else {
                return Err(Failed::Config(
                    "YW_SNAPSHOT_DIR is not set; set it to the directory snapshots are written into"
                        .to_owned(),
                ));
            };
            let snapshots = Snapshots::new(store.clone(), Arc::new(SystemClock), settings);
            let taken = snapshots.take().await.map_err(|error| {
                tracing::error!(error = %error, cause = ?error, "the snapshot failed");
                Failed::Refused(error.to_string())
            })?;
            println!(
                "Wrote {} ({} bytes in {} ms); deleted {} older snapshots.",
                taken.path.display(),
                taken.bytes,
                taken.duration.as_millis(),
                taken.removed
            );
        }
    }
    Ok(())
}

async fn operator(app: &UseCases, project: &ProjectSlug) -> Result<Operator, Failed> {
    app.operate_project.execute(project).await.map_err(refused)
}

/// Opens the database, creating it when it does not exist.
async fn open(database: &Path) -> Result<Arc<SqliteStore>, Failed> {
    SqliteStore::open(database)
        .await
        .map(Arc::new)
        .map_err(|error| {
            tracing::error!(cause = ?error, "the database could not be opened");
            Failed::Refused(format!(
                "the database {} could not be opened",
                database.display()
            ))
        })
}

/// Opens the database a project is imported into, creating it when it does not exist and saying so:
/// a server that runs already has another one, and a project imported here would not reach it.
async fn open_for_import(database: &Path) -> Result<Arc<SqliteStore>, Failed> {
    let is_new = !database.is_file();
    let store = open(database).await?;
    if is_new {
        eprintln!(
            "There was no database at {}, so a new one was made there. YW_DATABASE names the database to import into: a server that is running already uses another one. If the project is meant for that server, import the file again with YW_DATABASE set as it is there.",
            database.display()
        );
    }
    Ok(store)
}

/// Opens the database, refusing when there is none: only creating or importing a project creates
/// the file.
async fn open_existing(database: &Path) -> Result<Arc<SqliteStore>, Failed> {
    if !database.is_file() {
        return Err(Failed::Refused(format!(
            "there is no database at {}; create it with admin init, or check YW_DATABASE",
            database.display()
        )));
    }
    open(database).await
}

fn refused(error: AppError) -> Failed {
    if matches!(error, AppError::Store(_)) {
        tracing::error!(cause = ?error, "the store failed");
    }
    Failed::Refused(error.to_string())
}

fn show_token(sentence: &str, token: &SecretToken) {
    eprintln!(
        "{sentence} The token follows on standard output, shown this once; hand it over through a password manager."
    );
    println!("{}", token.expose());
}

fn log_to_stderr(level: LevelFilter) {
    logger(level, std::io::stderr).init();
}

/// The log of every command: JSON lines into `writer`, yw's own up to `level`, and those of the
/// HTTP, TLS and mail clients up to a warning at most.
pub fn logger<W>(level: LevelFilter, writer: W) -> impl Subscriber + Send + Sync + 'static
where
    W: for<'w> MakeWriter<'w> + Send + Sync + 'static,
{
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_current_span(false)
                .with_span_list(false)
                .with_writer(writer),
        )
        .with(log_targets(level))
}

/// The level of each target: `level` for all, and no more than a warning for the clients'.
fn log_targets(level: LevelFilter) -> Targets {
    let clients = level.min(LevelFilter::WARN);
    Targets::new()
        .with_default(level)
        .with_targets(CLIENT_TARGETS.map(|target| (target, clients)))
}

#[cfg(test)]
mod tests {
    use tracing::Level;

    use super::*;

    #[test]
    fn a_quieter_level_than_a_warning_quiets_the_clients_as_much() {
        for level in [LevelFilter::ERROR, LevelFilter::OFF] {
            let targets = log_targets(level);
            assert!(
                !targets.would_enable("reqwest::connect", &Level::WARN),
                "{level}"
            );
            assert_eq!(
                targets.would_enable("reqwest::connect", &Level::ERROR),
                targets.would_enable("yw_server::serve", &Level::ERROR),
                "{level}"
            );
        }
    }
}
