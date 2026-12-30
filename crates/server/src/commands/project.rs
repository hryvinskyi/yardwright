//! `yw-server admin project`: a project written to a file for another server, read from one, and
//! served here again; how a project looks, its deletion, and taking that back.

mod deletion;
mod refusals;

use std::fmt::Display;
use std::path::Path;
use std::sync::Arc;

use yw_app::AppError;
use yw_app::ports::{ArchiveError, Clock, TokenSealer};
use yw_app::use_cases::{
    ChangeProjectInput, ExportProject, Exported, ImportError, ImportProject, Imported,
    ReopenProject, UseCases,
};
use yw_app::utc_text::utc_minute;
use yw_domain::handle::Handle;
use yw_domain::project::ProjectLook;
use yw_store_sqlite::{SqliteArchives, SqliteStore, is_export};
use yw_token_cipher::{OsNonces, XChaChaSealer};

use super::{Failed, operator};
use crate::adapters::{SystemClock, TimeIds};
use crate::cli::{
    ProjectCommand, ProjectExportArgs, ProjectImportArgs, ProjectReopenArgs, ProjectSetArgs,
};
use crate::token_key::{NamedBy, load};
use deletion::{delete, erase, keep};
use refusals::{Advised, refused};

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

/// Serves a project here again, says what is left of its time if it is to be deleted, and warns of the
/// files it was exported to.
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
        Some(ends) => {
            let at = utc_minute(ends.at);
            let left = if ends.is_over(SystemClock.now()) {
                format!(
                    "its time ran out on {at}, so nobody can open it, and the next daily pass erases it"
                )
            } else {
                format!("on {at} it is erased, and until then it can only be read")
            };
            println!(
                "The project '{project}' is served here again, and is still to be deleted: {left}. To keep it, run yw-server admin project keep {project}."
            );
        }
    }
    let delete = match ends {
        None => "Delete them.",
        Some(_) => {
            "Delete them once the project is kept: until then they may be the only copy that stays."
        }
    };
    println!(
        "The files it was exported to must not be imported any more: two servers would then each change a board of their own for the same work. {delete}"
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

/// `count` of `what`, a noun whose plural ends in an s.
fn counted<N: Display + PartialEq + From<u8>>(count: N, what: &str) -> String {
    if count == N::from(1) {
        format!("1 {what}")
    } else {
        format!("{count} {what}s")
    }
}
