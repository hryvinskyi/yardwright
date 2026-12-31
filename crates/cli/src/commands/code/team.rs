//! The published graphs of the team: publishing a commit, restoring one, and asking about published
//! code.
//!
//! Everything here asks the server of the project. A question to the files of a checkout never waits for
//! it.

mod asking;
mod consent;
mod nearest;
mod order;
mod publish;
mod published;
mod remote;
mod repository;
mod restore;
mod upkeep;

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use tokio::runtime::{Builder, Runtime};
use tokio::time::sleep;
use yw_client::api::{CodeCatalogue, CodeRepository};
use yw_client::{Client, ClientError, ClientOptions};
use yw_code_model::names::RepositoryId;
use yw_code_model::publication::{Pointer, Target};
use yw_domain::radar::BranchName;
use yw_domain::settings::ProjectSettings;

use crate::commands::check::{Governed, settings_of};
use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};
use crate::output::Printer;

pub use asking::OpenGraph;
pub(super) use asking::{Whole, explore, impact};
pub(super) use publish::{Publishing, Went, publish};
pub(super) use published::{Published, Saving, saving, seen};
pub(super) use restore::{Outcome, Restoring, restore};
pub(super) use upkeep::{Publications, WentBack, back, catalog, publications};

/// How often a request is sent again that the server had no room for.
const MOST_WAITS: u32 = 30;

/// The longest wait before it is sent again, whatever the server says.
const LONGEST_WAIT: Duration = Duration::from_secs(20);

/// A connection to the server of the project for one command, asked from code that waits for each answer.
struct Team {
    runtime: Runtime,
    connection: Connection,
    settings: ProjectSettings,
    /// The same connection with the time that a pack needs.
    files: Client,
}

/// The repository of the checkout, with what is published of it.
struct Ours {
    entry: CodeRepository,
    /// Its id as the graph names repositories.
    name: RepositoryId,
    /// Its default branch.
    default: BranchName,
}

impl Team {
    fn connect(env: &HashMap<String, String>, printer: Printer) -> Result<Self, Failure> {
        let runtime = runtime()?;
        let context = context(env, printer, ClientOptions::for_person())?;
        let connection = runtime.block_on(context.connect())?;
        let settings = settings_of(&connection.me)?;
        let files = connection.client.separate(ClientOptions::for_files())?;
        Ok(Self {
            runtime,
            connection,
            settings,
            files,
        })
    }

    /// Waits for the answer to a request.
    fn answer<T>(&self, asked: impl Future<Output = T>) -> T {
        self.runtime.block_on(asked)
    }

    /// The same, where every refusal ends the command.
    fn wait<T>(&self, asked: impl Future<Output = Result<T, ClientError>>) -> Result<T, Failure> {
        let answered = self.answer(asked);
        answered.map_err(|error| self.connection.failed(error))
    }

    fn catalogue(&self) -> Result<CodeCatalogue, Failure> {
        self.wait(self.connection.client.code_catalogue())
    }

    /// The repository of the checkout. Its `origin` is held against the settings first.
    fn ours(&self) -> Result<Ours, Failure> {
        let governed = Governed::of(&self.connection, &self.connection.me)?;
        let id = governed.repo();
        let mut repositories = self.catalogue()?.repositories.into_iter();
        let entry = repositories
            .find(|one| one.repository == *id)
            .ok_or_else(|| {
                Failure::refused(
                    "no_code_graph",
                    format!(
                        "You neither read nor publish the code graph of {id}. A member publishes the branches of their live claims, and an admin says in the settings who reads it."
                    ),
                )
            })?;
        let name = RepositoryId::parse(id.as_str())
            .map_err(|error| Failure::config("unknown_repository", sentence(&error.to_string())))?;
        let default = entry.branch.name.clone();
        Ok(Ours {
            entry,
            name,
            default,
        })
    }
}

/// What a command starts from that asks the server.
fn context(
    env: &HashMap<String, String>,
    printer: Printer,
    options: ClientOptions,
) -> Result<Context, Failure> {
    let directory = std::env::current_dir()
        .map_err(|_| Failure::config("no_directory", "The current directory cannot be read."))?;
    Ok(Context::new(env.clone(), directory, printer, options))
}

fn runtime() -> Result<Runtime, Failure> {
    let runtime = Builder::new_current_thread().enable_all().build();
    runtime
        .map_err(|_| Failure::config("no_runtime", "The server cannot be asked on this machine."))
}

/// Asks, and asks again after the time that the server names while it has no room.
async fn patiently<T, F>(ask: impl Fn() -> F) -> Result<T, ClientError>
where
    F: Future<Output = Result<T, ClientError>>,
{
    let mut waited = 0;
    loop {
        let error = match ask().await {
            Ok(answer) => return Ok(answer),
            Err(error) => error,
        };
        if error.code() != "code_graph_busy" || waited == MOST_WAITS {
            return Err(error);
        }
        waited += 1;
        let named = error.details().and_then(|details| details.retry_after);
        let named = Duration::from_secs(named.unwrap_or(1).max(1));
        sleep(named.min(LONGEST_WAIT)).await;
    }
}

/// Where a target of the repository stands.
fn pointer<'c>(entry: &'c CodeRepository, target: &Target) -> Option<&'c Pointer> {
    entry.target(target).map(|target| &target.pointer)
}
