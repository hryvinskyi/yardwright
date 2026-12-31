//! What is published, what is on its way, and the way back to an earlier generation.

use std::collections::HashMap;

use serde::Serialize;
use yw_client::api::{CodePublication, CodeRepository, GoBackRequest};
use yw_code_model::digest::Digest;
use yw_code_model::publication::{Pointer, Target};
use yw_domain::radar::BranchName;
use yw_domain::repo::RepoId;
use yw_secret::model::shown;

use super::Team;
use super::repository::known_as;
use crate::commands::check::Governed;
use crate::commands::code::telling;
use crate::failure::Failure;
use crate::output::Printer;

/// The publications of a repository that have not ended.
#[derive(Debug, Serialize)]
pub struct Publications {
    pub repository: RepoId,
    pub publications: Vec<CodePublication>,
}

/// A target that stands at an earlier generation now.
#[derive(Debug, Serialize)]
pub struct WentBack {
    pub repository: RepoId,
    pub target: Target,
    /// Where it stood before.
    pub before: Pointer,
    pub now: Pointer,
}

/// Tells what is published of every repository that is open to the caller.
///
/// # Errors
/// A [`Failure`] when the server does not say so.
pub fn catalog(env: &HashMap<String, String>, printer: Printer) -> Result<(), Failure> {
    let catalogue = Team::connect(env, printer)?.catalogue()?;
    printer.show_foreign(&catalogue, || telling::catalogue(&catalogue));
    Ok(())
}

/// Tells which publications of a repository have not ended, or gives one of them up first.
///
/// # Errors
/// A [`Failure`] when the server does not say so, or does not give it up.
pub fn publications(
    repo: Option<&str>,
    given_up: Option<&Digest>,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let team = Team::connect(env, printer)?;
    let mut entry = team.meant(repo)?;
    if let Some(id) = given_up {
        let client = &team.connection.client;
        team.wait(client.give_up_code_publication(&entry.repository, id))?;
        entry = team.meant(repo)?;
    }
    let told = Publications {
        repository: entry.repository,
        publications: entry.publications,
    };
    printer.show_foreign(&told, || telling::publications(&told));
    Ok(())
}

/// Makes a branch stand at an earlier generation.
///
/// # Errors
/// A [`Failure`] when nothing is published of it, or the server refuses.
pub fn back(
    repo: Option<&str>,
    branch: &BranchName,
    generation: u64,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let team = Team::connect(env, printer)?;
    let entry = team.meant(repo)?;
    let target = Target::Branch(branch.to_string());
    let Some(before) = entry.target(&target).map(|target| &target.pointer) else {
        return Err(Failure::refused(
            "no_snapshot",
            format!(
                "Nothing is published of {} in {}.",
                shown(branch.as_str()),
                entry.repository
            ),
        ));
    };
    let request = GoBackRequest {
        target: target.clone(),
        expected: before.clone(),
        to: generation,
    };
    let client = &team.connection.client;
    let now = team.wait(client.go_back(&entry.repository, &request))?;
    let told = WentBack {
        repository: entry.repository.clone(),
        target,
        before: before.clone(),
        now,
    };
    printer.show_foreign(&told, || telling::went_back(&told));
    Ok(())
}

impl Team {
    /// The repository that a text names, or else that of the checkout, as the catalogue tells it now.
    fn meant(&self, named: Option<&str>) -> Result<CodeRepository, Failure> {
        let catalogue = self.catalogue()?;
        let named = match named {
            Some(named) => named.to_owned(),
            None => Governed::of(&self.connection, &self.connection.me)?
                .repo()
                .to_string(),
        };
        known_as(&named, &catalogue, &self.settings).cloned()
    }
}
