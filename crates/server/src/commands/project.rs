//! `yw-server admin project`: a project written to a file for another server, read from one, and
//! served here again; how a project looks, its deletion, and taking that back.

use std::error::Error;
use std::fmt::Display;
use std::path::Path;
use std::sync::Arc;

use yw_app::AppError;
use yw_app::error::{ProjectRefused, utc_minute};
use yw_app::ports::{ArchiveError, TokenSealer};
use yw_app::use_cases::{
    ChangeProjectInput, ExportError, ExportProject, Exported, ImportError, ImportProject, Imported,
    ReopenError, ReopenProject, TokensDropped, UseCases,
};
use yw_domain::handle::Handle;
use yw_domain::project::{Ends, ProjectLook, ProjectSlug};
use yw_store_sqlite::{SqliteArchives, SqliteStore, is_export};
use yw_token_cipher::{OsNonces, XChaChaSealer};

use super::{Failed, operator};
use crate::adapters::{SystemClock, TimeIds};
use crate::cli::{
    ProjectCommand, ProjectExportArgs, ProjectImportArgs, ProjectReopenArgs, ProjectSetArgs,
};
use crate::token_key::{NamedBy, load};

/// What opens and encrypts the GitHub tokens of a project that comes to this server; by default
/// nothing does.
#[derive(Default)]
pub struct ImportKeys {
    /// Encrypts them under this server's key; `None` when it keeps no GitHub tokens.
    here: Option<Arc<dyn TokenSealer>>,
    /// Opens what the server the project comes from stored; `None` when its key was not given.
    source: Option<Arc<dyn TokenSealer>>,
}

impl ImportKeys {
    /// Reads this server's key from `own`, and the other server's from the file the command line
    /// names.
    ///
    /// # Errors
    /// [`Failed::Config`] for a key file that cannot be used, naming it and what named it.
    pub fn load(own: Option<&Path>, args: &ProjectImportArgs) -> Result<Self, Failed> {
        Ok(Self {
            here: sealer(own, NamedBy::Variable)?,
            source: sealer(args.source_key.as_deref(), NamedBy::SourceKeyOption)?,
        })
    }
}

/// The sealer under the key in `file`, when there is one.
fn sealer(file: Option<&Path>, named_by: NamedBy) -> Result<Option<Arc<dyn TokenSealer>>, Failed> {
    let key = file
        .map(|file| load(file, named_by))
        .transpose()
        .map_err(|error| Failed::Config(error.to_string()))?;
    Ok(key.map(|key| -> Arc<dyn TokenSealer> {
        Arc::new(XChaChaSealer::new(key, Arc::new(OsNonces)))
    }))
}

/// Refuses a file to import that is missing or no export, by what its header says. Whether an
/// export holds a project this version can import is looked at when it is imported.
///
/// # Errors
/// [`Failed::Refused`] with the sentence an import of the file has.
pub fn refuse_no_export(file: &Path) -> Result<(), Failed> {
    look_at(file).map_err(|error| refused(&ImportError::Archive(error), "the import failed"))
}

fn look_at(file: &Path) -> Result<(), ArchiveError> {
    if !file.is_file() {
        return Err(ArchiveError::NoFile(file.to_owned()));
    }
    match is_export(file) {
        Ok(true) => Ok(()),
        Ok(false) => Err(ArchiveError::NotAnExport(file.to_owned())),
        Err(error) => Err(ArchiveError::Io(file.to_owned(), error)),
    }
}

/// Runs `command` on the database at `database`, which `store` has open and `app` works on; `keys` are
/// those of an import.
///
/// # Errors
/// [`Failed::Refused`] with the sentence of the use case that refused or failed.
pub async fn run(
    command: ProjectCommand,
    keys: ImportKeys,
    database: &Path,
    store: Arc<SqliteStore>,
    app: &UseCases,
) -> Result<(), Failed> {
    match command {
        ProjectCommand::Export(args) => export(args, database, store).await,
        ProjectCommand::Import(args) => import(args, keys, database).await,
        ProjectCommand::Reopen(args) => reopen(args, store).await,
        ProjectCommand::Set(args) => set(args, app).await,
        ProjectCommand::Delete(args) if args.now => erase(&args.project, app).await,
        ProjectCommand::Delete(args) => delete(&args.project, app).await,
        ProjectCommand::Keep(args) => keep(&args.project, app).await,
    }
}

/// Writes a project to a file, and says who can do what with it from now on.
async fn export(
    args: ProjectExportArgs,
    database: &Path,
    store: Arc<SqliteStore>,
) -> Result<(), Failed> {
    let archives = Arc::new(SqliteArchives::new(database));
    let exported = ExportProject::new(store, Arc::new(SystemClock), archives)
        .execute(&args.project, &args.to, args.moved_to)
        .await
        .map_err(|error| refused(&error, "the export failed"))?;
    let Exported { moved, bytes } = exported;
    println!(
        "Wrote the project '{}' to {} ({bytes} bytes). On the other server, yw-server admin project import reads it.",
        args.project,
        args.to.display()
    );
    match moved.to {
        Some(address) => println!(
            "From now on the project can only be read here. A member who changes something is told that it moved to {address}."
        ),
        None => println!(
            "From now on the project can only be read here. A member who changes something is told that it moved to another server, but not where. To add the address, export it again to another file, with --moved-to and the address of that server."
        ),
    }
    println!(
        "The file holds the project's conversations, the notes members wrote about their runs, and its members' tokens, the yw tokens hashed and the GitHub tokens encrypted. Hand it over like a secret, and delete it once it is imported."
    );
    Ok(())
}

/// Reads a project from a file into the database, and says what its members do next.
async fn import(args: ProjectImportArgs, keys: ImportKeys, database: &Path) -> Result<(), Failed> {
    let archives = Arc::new(SqliteArchives::new(database));
    let imported = ImportProject::new(archives, Arc::new(TimeIds::default()), keys.here)
        .execute(&args.file, args.named, keys.source)
        .await
        .map_err(|error| refused(&error, "the import failed"))?;
    let Imported {
        project,
        members,
        items,
        resealed,
        ask_again,
        dropped_because,
    } = imported;
    println!(
        "Imported the project '{}' with {} and {}.",
        project.slug,
        counted(members, "member"),
        counted(items, "item")
    );
    println!(
        "In each repository of the project, set server to the address of this server and project to \"{}\" in .yw.toml, and commit it. Each member then runs yw login there with the yw token they have. Until a checkout has the new address, the edits made in it are not coordinated.",
        project.slug
    );
    if resealed > 0 {
        println!(
            "Encrypted {} again under the key of this server.",
            counted(resealed, "GitHub token")
        );
    }
    if let Some(reason) = dropped_because {
        let handles: Vec<&str> = ask_again.iter().map(Handle::as_str).collect();
        println!(
            "The GitHub tokens of these members were not kept: {}. The reason: {}. Each of them stores theirs again with yw tracker token set.",
            handles.join(", "),
            reason.sentence()
        );
    }
    println!(
        "Notification channels do not move. A member who had one sets it again with yw notify slack, yw notify telegram or yw notify email."
    );
    Ok(())
}

/// Serves a project here again, says when it is erased if it was to be deleted before it moved, and
/// warns of the files it was exported to.
async fn reopen(args: ProjectReopenArgs, store: Arc<SqliteStore>) -> Result<(), Failed> {
    let project = &args.project;
    let ends = ReopenProject::new(store)
        .execute(project)
        .await
        .map_err(|error| refused(&error, "the project could not be reopened"))?;
    match ends {
        None => {
            println!("The project '{project}' is served here again, and its members can change it.")
        }
        Some(ends) => println!(
            "The project '{project}' is served here again, and is still to be deleted: on {} it is erased, and until then it can only be read. To keep it, run yw-server admin project keep {project}.",
            utc_minute(ends.at)
        ),
    }
    println!(
        "The files it was exported to must not be imported any more: two servers would then each change a board of their own for the same work. Delete them."
    );
    Ok(())
}

/// Gives a project the name and the colour that were asked for, and leaves the other as it is.
async fn set(args: ProjectSetArgs, app: &UseCases) -> Result<(), Failed> {
    let failed = |error: AppError| refused(&error, "the project could not be changed");
    let operator = operator(app, &args.project).await?;
    let was = app.change_project.look(&operator).await.map_err(failed)?;
    let to = ProjectLook {
        name: args.name.map_or_else(|| was.name.clone(), |name| name.0),
        colour: args.colour.unwrap_or(was.colour),
    };
    let input = ChangeProjectInput { was, to };
    let look = app.change_project.execute(&operator, input).await;
    let ProjectLook { name, colour } = look.map_err(failed)?;
    let named = match name {
        Some(name) => format!("is called {name}"),
        None => "has no name of its own".to_owned(),
    };
    println!(
        "The project '{}' {named}, and its colour is {}.",
        args.project,
        colour.as_str()
    );
    Ok(())
}

/// Begins the time after which a project is erased, and says what goes with it.
async fn delete(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
    let failed = |error: AppError| refused(&error, "the project could not be deleted");
    let operator = operator(app, project).await?;
    let ends = app.end_project.begin(&operator, project).await;
    let ends = ends.map_err(failed)?;
    let stake = app.ending_facts.execute(&operator).await.map_err(failed)?;
    let people = match stake.people {
        1 => "1 person".to_owned(),
        more => format!("{more} people"),
    };
    println!(
        "The project '{project}' is to be deleted, with {people} and {} in it. On {} it is erased, and until then it can only be read.",
        counted(stake.items, "item"),
        utc_minute(ends.at)
    );
    println!("To keep it, run yw-server admin project keep {project}.");
    Ok(())
}

/// Erases a project without waiting for its time.
async fn erase(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
    let failed = |error: AppError| refused(&error, "the project could not be erased");
    let operator = operator(app, project).await?;
    app.end_project.at_once(&operator).await.map_err(failed)?;
    let erased = app.erase_ended.erase(operator.project()).await;
    if !erased.map_err(failed)? {
        return Err(Failed::Refused(format!(
            "the project '{project}' was kept meanwhile, so it was not erased"
        )));
    }
    println!("Erased the project '{project}'. Its slug is free again.");
    println!(
        "The snapshots taken before still hold it, with its conversations and its members' tokens, until they are deleted. The database file keeps its size."
    );
    Ok(())
}

/// Takes the deletion of a project back.
async fn keep(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
    let operator = operator(app, project).await?;
    let kept = app.end_project.keep(&operator).await;
    kept.map_err(|error| refused(&error, "the project could not be kept"))?;
    println!(
        "The project '{project}' is not to be deleted. Unless it moved to another server, its members can change it again."
    );
    Ok(())
}

/// A reason a use case gives, with what the operator can do about it on this command line.
trait Advised: Error + 'static {
    /// The commands, options and variables that help; `None` when the reason says all there is.
    fn advice(&self) -> Option<String>;

    /// The reason, followed by the advice when there is some.
    fn sentence(&self) -> String {
        match self.advice() {
            Some(advice) => format!("{self}; {advice}"),
            None => self.to_string(),
        }
    }
}

impl Advised for AppError {
    fn advice(&self) -> Option<String> {
        if let Self::Project(ProjectRefused::InUse { slug }) = self {
            return Some(format!(
                "run yw-server admin project delete {slug} first, which leaves {} days to keep it",
                Ends::LASTS.whole_days()
            ));
        }
        None
    }
}

impl Advised for ArchiveError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::NotAnExport(_) => Some(
                "yw-server admin project export writes one, and a snapshot is restored with yw-server restore"
                    .to_owned(),
            ),
            Self::TargetExists(_)
            | Self::NoFile(_)
            | Self::Newer(_)
            | Self::Unclassified { .. }
            | Self::Io(..)
            | Self::Store(..) => None,
        }
    }
}

impl Advised for ExportError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::Archive(error) => error.advice(),
            Self::StillMoved { slug, .. } => {
                Some(format!("run yw-server admin project reopen {slug}"))
            }
            // Another server may serve it, from a file of an earlier export.
            Self::MovedBefore { slug, .. } => Some(format!(
                "export it again, or, only when no server imported any file of it, make it writable with yw-server admin project reopen {slug}"
            )),
            Self::Ends { slug, .. } => {
                Some(format!("yw-server admin project keep {slug} takes it back"))
            }
            Self::NoProject(_)
            | Self::Unsent { .. }
            | Self::PassRunning { .. }
            | Self::Overtaken
            | Self::Store(_) => None,
        }
    }
}

impl Advised for ImportError {
    fn advice(&self) -> Option<String> {
        match self {
            Self::Archive(error) => error.advice(),
            Self::SlugTaken { .. } => Some("import it under another name with --as".to_owned()),
            Self::WrongKey => Some(
                "give --source-key the key file that server used, or, when its key was changed after the tokens were stored, leave --source-key out and have the members store their tokens again"
                    .to_owned(),
            ),
            Self::AlreadyHere { .. } | Self::Seal(_) | Self::Store(_) => None,
        }
    }
}

impl Advised for ReopenError {
    fn advice(&self) -> Option<String> {
        None
    }
}

impl Advised for TokensDropped {
    fn advice(&self) -> Option<String> {
        let named_by = match self {
            Self::NoSourceKey | Self::OtherKey => "--source-key names the file of that key",
            Self::NoKeyHere => "YW_TOKEN_KEY_FILE names the file of its key",
            Self::NoKeys => {
                "--source-key names the file of the first, and YW_TOKEN_KEY_FILE that of the second"
            }
        };
        Some(named_by.to_owned())
    }
}

/// The refusal of a command: its sentence for the operator. One that another failure lies under
/// is logged as `failed` with all of its causes, since the sentence does not name each of them.
fn refused(error: &impl Advised, failed: &str) -> Failed {
    if error.source().is_some() {
        tracing::error!(cause = ?error, "{failed}");
    }
    Failed::Refused(error.sentence())
}

/// `count` of `what`, a noun whose plural ends in an s.
fn counted<N: Display + PartialEq + From<u8>>(count: N, what: &str) -> String {
    if count == N::from(1) {
        format!("1 {what}")
    } else {
        format!("{count} {what}s")
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use yw_app::ports::StoreError;
    use yw_domain::project::ProjectSlug;

    use super::*;

    /// What standard error says of a command refused with `error`.
    fn said(error: &impl Advised) -> String {
        match refused(error, "the command failed") {
            Failed::Refused(sentence) | Failed::Config(sentence) => sentence,
        }
    }

    fn assert_names(sentence: &str, parts: &[&str]) {
        for part in parts {
            assert!(sentence.contains(part), "'{part}' is not in: {sentence}");
        }
    }

    #[test]
    fn a_failed_export_of_a_project_left_frozen_names_the_command_that_reopens_it() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        let failed = || {
            let full = io::Error::other("no space left on device");
            Box::new(ExportError::Archive(ArchiveError::Io(
                "widgets.yw".into(),
                full,
            )))
        };
        let reopen = "yw-server admin project reopen widgets";
        let froze = ExportError::StillMoved {
            slug: slug.clone(),
            failed: failed(),
            kept: StoreError::Backend("the disk is full".into()),
        };
        assert_names(&said(&froze), &[reopen]);
        let before = ExportError::MovedBefore {
            slug,
            failed: failed(),
        };
        assert_names(
            &said(&before),
            &["export it again", "only when no server imported", reopen],
        );
    }

    #[test]
    fn a_key_that_opens_no_token_is_refused_with_the_option_that_gives_another() {
        assert_names(
            &said(&ImportError::WrongKey),
            &["give --source-key", "leave --source-key out"],
        );
    }

    #[test]
    fn tokens_dropped_for_want_of_a_key_here_are_said_to_be_with_the_variable_that_names_it() {
        assert_names(&TokensDropped::NoKeyHere.sentence(), &["YW_TOKEN_KEY_FILE"]);
        assert_names(
            &TokensDropped::NoKeys.sentence(),
            &["--source-key", "YW_TOKEN_KEY_FILE"],
        );
    }
}
