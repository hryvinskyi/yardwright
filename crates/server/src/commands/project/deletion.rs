//! Deletes a project after some days or at once, and keeps one that was to be deleted.

use time::OffsetDateTime;

use yw_app::AppError;
use yw_app::ports::Clock;
use yw_app::use_cases::UseCases;
use yw_app::utc_text::utc_minute;
use yw_domain::project::{Ends, ProjectSlug};

use super::{counted, refused};
use crate::adapters::SystemClock;
use crate::commands::{Failed, operator};

/// What is left of the time of a project that is to be deleted, and how to keep it for as long as that
/// can be done.
pub(super) fn time_left(project: &ProjectSlug, ends: &Ends, now: OffsetDateTime) -> String {
    if !ends.may_be_taken_back() {
        return "Its erasing began, so it cannot be kept any more. The next daily pass goes on with it."
            .to_owned();
    }
    let at = utc_minute(ends.at);
    let left = if ends.is_over(now) {
        format!(
            "Its time ran out on {at}, so nobody can open it, and the next daily pass erases it."
        )
    } else {
        format!("On {at} it is erased, and until then it can only be read.")
    };
    format!("{left}\nTo keep it, run yw-server admin project keep {project}.")
}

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
        "The project '{project}' is to be deleted, with {people} and {} in it. {}",
        counted(stake.items, "item"),
        time_left(project, &ends, SystemClock.now())
    );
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

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;

    #[test]
    fn what_is_left_of_a_project_names_the_way_to_keep_it_until_its_erasing_begins() {
        let project = ProjectSlug::parse("widgets").unwrap();
        let begun = OffsetDateTime::UNIX_EPOCH;
        let asked = Ends::begun(begun, None);
        let erasing = Ends {
            erasing_since: Some(asked.at),
            ..asked
        };
        let to_keep = "\nTo keep it, run yw-server admin project keep widgets.";
        let last_moment = asked.at - Duration::SECOND;
        assert_eq!(
            time_left(&project, &asked, last_moment),
            format!(
                "On 1970-01-08 00:00 UTC it is erased, and until then it can only be read.{to_keep}"
            )
        );
        assert_eq!(
            time_left(&project, &asked, asked.at),
            format!(
                "Its time ran out on 1970-01-08 00:00 UTC, so nobody can open it, and the next daily pass erases it.{to_keep}"
            )
        );
        assert_eq!(
            time_left(&project, &erasing, asked.at),
            "Its erasing began, so it cannot be kept any more. The next daily pass goes on with it."
        );
    }
}
