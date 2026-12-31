use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use yw_domain::review::PrRef;
use yw_run::{CiCheck, CiStanding, ForgeError, PublicationTarget};

use super::transport::Response;
use super::{CheckedPrStatus, GhForge, MAX_PAGES};
use crate::checks::last_lines;

/// One of GitHub's checks on a commit, with the job behind it when GitHub Actions ran it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiJob {
    /// The check as a run judges it.
    pub check: CiCheck,
    /// The job whose log says what it did.
    pub job: Option<u64>,
    /// The workflow run it belongs to, whose failed jobs can run again.
    pub workflow: Option<u64>,
}

/// What GitHub made of a request to run jobs again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rerun {
    /// It took it.
    Taken,
    /// It did not, or was never asked.
    Refused,
    /// It may have: the request left, and no answer says so.
    Unknown,
}

#[derive(Deserialize)]
struct CheckRuns {
    check_runs: Vec<CheckRun>,
}

#[derive(Deserialize)]
struct CheckRun {
    id: u64,
    name: String,
    status: String,
    conclusion: Option<String>,
    details_url: Option<String>,
    app: Option<App>,
}

#[derive(Deserialize)]
struct App {
    slug: Option<String>,
}

#[derive(Deserialize)]
struct CombinedStatus {
    statuses: Vec<CommitStatus>,
}

#[derive(Deserialize)]
struct CommitStatus {
    context: String,
    state: String,
}

impl CheckRun {
    fn standing(&self) -> CiStanding {
        match (self.status.as_str(), self.conclusion.as_deref()) {
            ("completed", Some("success")) => CiStanding::Passed,
            ("completed", Some("neutral" | "skipped")) => CiStanding::Skipped,
            ("completed", Some("failure" | "timed_out")) => CiStanding::Refused,
            ("completed", Some("cancelled")) => CiStanding::Cancelled,
            ("completed", _) => CiStanding::Interrupted,
            _ => CiStanding::Running,
        }
    }

    fn into_job(self) -> CiJob {
        let actions = self
            .app
            .as_ref()
            .is_some_and(|app| app.slug.as_deref() == Some("github-actions"));
        let workflow = self
            .details_url
            .as_deref()
            .filter(|_| actions)
            .and_then(|url| url.split_once("/actions/runs/"))
            .and_then(|(_, rest)| rest.split('/').next())
            .and_then(|run| run.parse().ok());
        CiJob {
            job: actions.then_some(self.id),
            workflow,
            check: CiCheck {
                standing: self.standing(),
                name: self.name,
            },
        }
    }
}

impl CommitStatus {
    fn into_job(self) -> CiJob {
        CiJob {
            check: CiCheck {
                standing: match self.state.as_str() {
                    "success" => CiStanding::Passed,
                    "failure" => CiStanding::Refused,
                    "error" => CiStanding::Interrupted,
                    _ => CiStanding::Running,
                },
                name: self.context,
            },
            job: None,
            workflow: None,
        }
    }
}

impl GhForge {
    /// Every check GitHub knows on the published commit, the latest run of each.
    ///
    /// # Errors
    /// A forge error when they cannot all be read.
    pub fn ci(&self, target: &PublicationTarget) -> Result<Vec<CiJob>, ForgeError> {
        let commit = format!("repos/{}/commits/{}", target.repository, target.head);
        let runs: Vec<CheckRuns> =
            self.every_page(&format!("{commit}/check-runs?filter=latest&"))?;
        let combined: Vec<CombinedStatus> = self.every_page(&format!("{commit}/status?"))?;
        let runs = runs.into_iter().flat_map(|page| page.check_runs);
        let statuses = combined.into_iter().flat_map(|page| page.statuses);
        Ok(runs
            .map(CheckRun::into_job)
            .chain(statuses.map(CommitStatus::into_job))
            .collect())
    }

    /// Reads every page of `endpoint`, which ends where the page is asked for.
    fn every_page<T: serde::de::DeserializeOwned>(
        &self,
        endpoint: &str,
    ) -> Result<Vec<T>, ForgeError> {
        let budget = self.budget();
        let mut pages = Vec::new();
        for page in 1..=MAX_PAGES {
            let (read, more) = self.get(budget, &format!("{endpoint}per_page=100&page={page}"))?;
            pages.push(read);
            if !more {
                return Ok(pages);
            }
        }
        Err(self.unreadable("commit checks exceeded their page limit"))
    }

    /// The end of what a job printed up to its last error; none when GitHub does not give it.
    pub fn ci_log(&self, target: &PublicationTarget, job: u64) -> Option<String> {
        let endpoint = format!("repos/{}/actions/jobs/{job}/logs", target.repository);
        let mut command = self.request("GET", &endpoint);
        // Without it, newer versions of gh print nothing of a log that holds colours.
        command.arg("--allow-escape-sequences");
        let output = match self.sent(command, self.budget(), "GET", None) {
            Ok(output) if output.success => output,
            _ => self
                .answer(self.budget(), "GET", &endpoint, &[], None)
                .ok()?,
        };
        let reply =
            Response::parse(&output.stdout).filter(|r| output.success && r.status == 200)?;
        Some(failed_part(&String::from_utf8_lossy(reply.body)))
    }

    /// Runs the failed and the cancelled jobs of a workflow run again, on the same commit.
    pub fn rerun_failed(&self, target: &PublicationTarget, workflow: u64) -> Rerun {
        let endpoint = format!(
            "repos/{}/actions/runs/{workflow}/rerun-failed-jobs",
            target.repository
        );
        let status = self
            .answer(self.budget(), "POST", &endpoint, &[], None)
            .map(|output| Response::parse(&output.stdout).map(|reply| reply.status));
        let answer = match &status {
            Ok(Some(201)) => Rerun::Taken,
            // GitHub refuses jobs that run already with 403, and with 408 it ran out of time over them.
            Ok(Some(403 | 408)) => Rerun::Unknown,
            Ok(Some(400..=499)) | Err(ForgeError::NotDispatched(_)) => Rerun::Refused,
            Ok(Some(_) | None)
            | Err(
                ForgeError::NotRun { .. }
                | ForgeError::OutOfTime(_)
                | ForgeError::RetryAfter { .. }
                | ForgeError::CreateRefused { .. }
                | ForgeError::Refused { .. }
                | ForgeError::Retargeted { .. }
                | ForgeError::Unreadable { .. },
            ) => Rerun::Unknown,
        };
        if answer != Rerun::Taken {
            tracing::debug!(?status, workflow, "the jobs may not run again");
        }
        answer
    }

    /// Whether every job of a workflow run has ended.
    ///
    /// # Errors
    /// A forge error when GitHub does not say.
    pub fn is_over(&self, target: &PublicationTarget, workflow: u64) -> Result<bool, ForgeError> {
        #[derive(Deserialize)]
        struct WorkflowRun {
            status: String,
        }
        let endpoint = format!("repos/{}/actions/runs/{workflow}", target.repository);
        let (run, _): (WorkflowRun, _) = self.get(self.budget(), &endpoint)?;
        Ok(run.status == "completed")
    }

    /// Says `text` on the open pull request, unless the person signed in has said exactly that
    /// there already: an earlier attempt may have succeeded without its answer arriving.
    ///
    /// # Errors
    /// A forge error when the pull request is not open at the published commit, is a draft, or the
    /// comment cannot be confirmed.
    pub fn comment_once(
        &self,
        target: &PublicationTarget,
        pull: &PrRef,
        text: &str,
    ) -> Result<(), ForgeError> {
        #[derive(Deserialize)]
        struct User {
            login: String,
        }
        #[derive(Deserialize)]
        struct Comment {
            body: Option<String>,
            user: Option<User>,
        }
        let observed = self.observe(target, pull)?;
        if observed.status != CheckedPrStatus::Open || observed.head != target.head {
            return Err(self.refused("the pull request is no longer open at the checked commit"));
        }
        if observed.draft {
            return Err(self.refused("the pull request is a draft"));
        }
        let budget = self.budget();
        let me = self.signed_in(budget)?;
        let said = |comment: &Comment| {
            comment.body.as_deref().map(str::trim) == Some(text)
                && comment
                    .user
                    .as_ref()
                    .is_some_and(|user| user.login == me.as_str())
        };
        let comments = format!(
            "repos/{}/issues/{}/comments",
            target.repository,
            pull.number()
        );
        let mut read_all = false;
        for page in 1..=MAX_PAGES {
            let endpoint = format!("{comments}?per_page=100&page={page}");
            let (listed, more): (Vec<Comment>, _) = self.get(budget, &endpoint)?;
            if listed.iter().any(said) {
                return Ok(());
            }
            if !more {
                read_all = true;
                break;
            }
        }
        if !read_all {
            return Err(self.unreadable("pull request comments exceeded their page limit"));
        }
        let body = serde_json::json!({ "body": text }).to_string();
        let output = self.answer(budget, "POST", &comments, &[], Some(body.as_bytes()))?;
        let reply = Response::parse(&output.stdout);
        let Some(reply) = reply.as_ref().filter(|r| output.success && r.status == 201) else {
            return Err(self.failed(reply.as_ref()));
        };
        let comment: Comment = self.decode(reply)?;
        if !said(&comment) {
            return Err(self.unreadable("the created comment did not match the request"));
        }
        Ok(())
    }
}

/// A job's log up to its last error, without the time each line starts with and without colours.
/// What follows the last error is the runner cleaning up.
fn failed_part(log: &str) -> String {
    const ERROR: &str = "##[error]";
    let lines: Vec<String> = log
        .lines()
        .map(|line| {
            let line = without_colours(line);
            match line.split_once(' ') {
                Some((time, rest)) if OffsetDateTime::parse(time, &Rfc3339).is_ok() => {
                    rest.to_owned()
                }
                _ => line,
            }
        })
        .collect();
    let end = lines
        .iter()
        .rposition(|line| line.starts_with(ERROR))
        .map_or(lines.len(), |last| last + 1);
    last_lines(lines[..end].join("\n").as_bytes())
}

/// `line` without its terminal control sequences.
fn without_colours(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            plain.push(c);
        } else if chars.next() == Some('[') {
            chars.by_ref().find(|c| ('@'..='~').contains(c));
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_job_is_told_by_what_led_to_its_last_error() {
        let log = "2026-01-02T03:04:05.1234567Z ##[group]Run tests\n\
             2026-01-02T03:04:06.1234567Z \u{1b}[31mrefund of zero is charged\u{1b}[0m\n\
             2026-01-02T03:04:07.1234567Z ##[error]Process completed with exit code 1.\n\
             2026-01-02T03:04:08.1234567Z Post job cleanup.\n";
        assert_eq!(
            failed_part(log),
            "##[group]Run tests\nrefund of zero is charged\n\
             ##[error]Process completed with exit code 1."
        );
    }

    #[test]
    fn a_check_that_never_judged_the_commit_is_not_a_refusal() {
        for (status, conclusion, standing) in [
            ("queued", None, CiStanding::Running),
            ("in_progress", None, CiStanding::Running),
            ("completed", Some("success"), CiStanding::Passed),
            ("completed", Some("neutral"), CiStanding::Skipped),
            ("completed", Some("skipped"), CiStanding::Skipped),
            ("completed", Some("failure"), CiStanding::Refused),
            ("completed", Some("timed_out"), CiStanding::Refused),
            ("completed", Some("cancelled"), CiStanding::Cancelled),
            (
                "completed",
                Some("action_required"),
                CiStanding::Interrupted,
            ),
            ("completed", Some("stale"), CiStanding::Interrupted),
            (
                "completed",
                Some("startup_failure"),
                CiStanding::Interrupted,
            ),
        ] {
            let run: CheckRun = serde_json::from_value(serde_json::json!({
                "id": 9, "name": "tests", "status": status, "conclusion": conclusion,
                "details_url": "https://github.com/acme/widgets/actions/runs/31/job/9",
                "app": {"slug": "github-actions"}
            }))
            .unwrap();
            let job = run.into_job();
            assert_eq!(job.check.standing, standing, "{status} {conclusion:?}");
            assert_eq!((job.job, job.workflow), (Some(9), Some(31)));
        }
    }
}
