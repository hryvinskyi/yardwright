//! Deletes a project after some days or at once, and keeps one that was to be deleted.

use yw_app::AppError;
use yw_app::use_cases::UseCases;
use yw_app::utc_text::utc_minute;
use yw_domain::project::ProjectSlug;

use super::{counted, refused};
use crate::commands::{Failed, operator};

/// Begins the time after which a project is erased, and says what goes with it.
pub(super) async fn delete(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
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
pub(super) async fn erase(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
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
pub(super) async fn keep(project: &ProjectSlug, app: &UseCases) -> Result<(), Failed> {
    let operator = operator(app, project).await?;
    let kept = app.end_project.keep(&operator).await;
    kept.map_err(|error| refused(&error, "the project could not be kept"))?;
    println!(
        "The project '{project}' is not to be deleted. Unless it moved to another server, its members can change it again."
    );
    Ok(())
}
