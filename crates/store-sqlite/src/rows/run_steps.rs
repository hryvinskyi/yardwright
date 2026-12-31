//! The steps managed runs did.

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;

use yw_app::ports::{RunStepRows, StepPage, StepsOf, StoreResult};
use yw_domain::ids::ProjectId;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::step::{RunStep, StepId, StepLine};
use yw_domain::run::turns::TurnNumber;
use yw_domain::run::{HelperNews, HelperWord, RunKey};

use crate::SqliteTx;
use crate::codec::{Fields, from_name, int, json, nanos};

const STEPS: &str = "run_steps";

/// The statement that reads a page of a run's steps from one end, those of the session `?7` or of all. A
/// step without a session is of the first one.
macro_rules! step_page {
    ($order:literal) => {
        concat!(
            "SELECT seq, at, agent, session, turn, body FROM run_steps \
             WHERE project_id = ?1 AND run = ?2 \
             AND CASE WHEN ?3 IS NULL THEN agent IS NULL ELSE agent = ?3 OR helper = ?3 END \
             AND (?7 IS NULL OR COALESCE(session, 1) = ?7) \
             AND seq > ?4 AND (?5 IS NULL OR seq < ?5) \
             ORDER BY seq ",
            $order,
            " LIMIT ?6"
        )
    };
}

fn session(f: &Fields<'_>) -> StoreResult<Option<SessionNumber>> {
    let Some(number) = f.opt_number("session")? else {
        return Ok(None);
    };
    let number = u32::try_from(number).map_err(|error| f.bad("session", error))?;
    SessionNumber::new(number)
        .map(Some)
        .map_err(|error| f.bad("session", error))
}

fn turn(f: &Fields<'_>) -> StoreResult<Option<TurnNumber>> {
    let Some(number) = f.opt_number("turn")? else {
        return Ok(None);
    };
    let number = u32::try_from(number).map_err(|error| f.bad("turn", error))?;
    TurnNumber::new(number)
        .map(Some)
        .map_err(|error| f.bad("turn", error))
}

fn step(row: &SqliteRow) -> StoreResult<RunStep> {
    let f = Fields::of(row, STEPS);
    Ok(RunStep {
        seq: f.number("seq")?,
        at: f.time("at")?,
        agent: f.opt_parse("agent", StepId::parse)?,
        session: session(&f)?,
        turn: turn(&f)?,
        body: f.json("body")?,
    })
}

/// What a step says of a helper: how it ended, or, in one without an end, that it was started.
fn helper_word(row: &SqliteRow) -> StoreResult<HelperWord> {
    let f = Fields::of(row, STEPS);
    let news = match f.opt_parse("state", from_name)? {
        Some(end) => HelperNews::Ended(end),
        None => HelperNews::Started {
            role: f.parse("role", StepLine::parse)?,
            title: f.parse("title", StepLine::parse)?,
            session: session(&f)?.unwrap_or(SessionNumber::FIRST),
        },
    };
    Ok(HelperWord {
        helper: f.parse("helper", StepId::parse)?,
        news,
    })
}

#[async_trait]
impl RunStepRows for SqliteTx {
    async fn add_run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        steps: &[RunStep],
    ) -> StoreResult<()> {
        for step in steps {
            let statement = sqlx::query(
                "INSERT INTO run_steps (project_id, run, seq, at, agent, helper, body, session, turn) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )
            .bind(int(project.get())?)
            .bind(run.as_str())
            .bind(int(step.seq)?)
            .bind(nanos(step.at)?)
            .bind(step.agent.as_ref().map(StepId::as_str))
            .bind(step.body.helper().map(StepId::as_str))
            .bind(json(&step.body)?)
            .bind(step.session.map(|number| i64::from(number.get())))
            .bind(step.turn.map(|number| i64::from(number.get())));
            self.run(statement).await?;
        }
        Ok(())
    }

    async fn run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        whose: &StepsOf,
        session: Option<SessionNumber>,
        page: StepPage,
        most: u32,
    ) -> StoreResult<Vec<RunStep>> {
        let helper = match whose {
            StepsOf::Agent => None,
            StepsOf::Helper(helper) => Some(helper.as_str()),
        };
        let (after, before) = match page {
            StepPage::Last => (0, None),
            StepPage::Before(seq) => (0, Some(int(seq)?)),
            StepPage::After(seq) => (int(seq)?, None),
        };
        let statement = sqlx::query(match page {
            StepPage::After(_) => step_page!("ASC"),
            StepPage::Last | StepPage::Before(_) => step_page!("DESC"),
        })
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(helper)
        .bind(after)
        .bind(before)
        .bind(i64::from(most))
        .bind(session.map(|number| i64::from(number.get())));
        let mut steps = self
            .all(statement)
            .await?
            .iter()
            .map(step)
            .collect::<StoreResult<Vec<_>>>()?;
        steps.sort_by_key(|step| step.seq);
        Ok(steps)
    }

    async fn run_helper_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        session: Option<SessionNumber>,
    ) -> StoreResult<Vec<HelperWord>> {
        // The primary key gives the same order, and SQLite would walk every step of the run by it.
        let statement = sqlx::query(
            "SELECT helper, body ->> '$.role' AS role, body ->> '$.title' AS title, \
             body ->> '$.state' AS state, session FROM run_steps INDEXED BY run_steps_of_helpers \
             WHERE project_id = ?1 AND run = ?2 AND helper IS NOT NULL \
             AND (?3 IS NULL OR COALESCE(session, 1) = ?3) ORDER BY seq",
        )
        .bind(int(project.get())?)
        .bind(run.as_str())
        .bind(session.map(|number| i64::from(number.get())));
        self.all(statement).await?.iter().map(helper_word).collect()
    }
}
