//! Authenticated GitHub REST requests through the person's GitHub CLI.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::repo::RemoteUrl;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, NewPullRequest, PrState};

use crate::supervise::{CaptureError, NEVER, capture};
use crate::trees::Trees;

mod base;
mod ci;
mod issues;
mod publication;
pub use ci::CiJob;
pub use publication::{CheckedPrStatus, ObservedPull};
#[cfg(test)]
mod tests;

const HOST: &str = "github.com";
const TIME: Duration = Duration::from_secs(120);
const MAX_READ_ATTEMPTS: u32 = 3;
const MAX_PAGES: u32 = 10;
const POLL: Duration = Duration::from_millis(25);

/// GitHub through gh, optionally bound to a single push repository and base branch.
pub struct GhForge {
    program: PathBuf,
    checkout: PathBuf,
    target: Option<(String, BranchName)>,
    deadline: Option<Instant>,
    stop: Option<Arc<AtomicBool>>,
}

impl GhForge {
    /// Runs the program in the checkout to poll pull requests by their recorded references.
    pub fn new(program: &Path, checkout: &Path) -> Self {
        Self {
            program: program.to_path_buf(),
            checkout: checkout.to_path_buf(),
            target: None,
            deadline: None,
            stop: None,
        }
    }

    /// Resolves the repository from the effective push URL of the selected base's git remote.
    ///
    /// # Errors
    /// A forge error when the remote has no single supported GitHub push URL or valid base.
    pub fn for_base(program: &Path, trees: &Trees, base: &str) -> Result<Self, ForgeError> {
        let forge = Self::new(program, trees.checkout());
        let urls = trees.push_urls(base).map_err(|_| forge.target_error())?;
        let mut urls = urls.lines();
        let Some(url) = urls.next() else {
            return Err(forge.target_error());
        };
        if urls.next().is_some() {
            return Err(forge.target_error());
        }
        let repository = Self::push_repository(url).ok_or_else(|| forge.target_error())?;
        let base = trees.forge_branch(base).map_err(|_| forge.target_error())?;
        Self::for_repository(program, &forge.checkout, &repository, base)
    }

    pub(crate) fn push_repository(url: &str) -> Option<RemoteUrl> {
        // Git interprets unqualified paths as local files, even when they start with a host name.
        if !url
            .split_once(':')
            .is_some_and(|(host, _)| !host.contains('/'))
        {
            return None;
        }
        RemoteUrl::parse(url)
            .ok()
            .filter(|repo| repo.host() == HOST && repo.path().split('/').count() == 2)
    }

    /// Binds an explicit GitHub repository and base, for a caller with a known push destination.
    ///
    /// # Errors
    /// A forge error when the repository or base cannot name a GitHub pull request.
    pub fn for_repository(
        program: &Path,
        checkout: &Path,
        repository: &RemoteUrl,
        base: &str,
    ) -> Result<Self, ForgeError> {
        let mut forge = Self::new(program, checkout);
        if repository.host() != HOST || repository.path().split('/').count() != 2 {
            return Err(forge.target_error());
        }
        let base = BranchName::parse(base).map_err(|_| forge.target_error())?;
        forge.target = Some((repository.path().to_owned(), base));
        Ok(forge)
    }

    /// Shares a run deadline and stop flag across forge operations.
    #[must_use]
    pub fn with_budget(mut self, deadline: Instant, stop: Arc<AtomicBool>) -> Self {
        self.deadline = Some(deadline);
        self.stop = Some(stop);
        self
    }

    fn budget(&self) -> Budget<'_> {
        let limit = Instant::now() + TIME;
        Budget {
            deadline: self.deadline.map_or(limit, |deadline| deadline.min(limit)),
            stop: self.stop.as_deref().unwrap_or(&NEVER),
        }
    }

    fn not_run(&self, source: io::Error) -> ForgeError {
        ForgeError::NotRun {
            program: "gh".to_owned(),
            source,
        }
    }

    fn refused(&self, said: impl Into<String>) -> ForgeError {
        ForgeError::Refused {
            program: "gh".to_owned(),
            said: said.into(),
        }
    }

    fn unreadable(&self, reason: &str) -> ForgeError {
        ForgeError::Unreadable {
            program: "gh".to_owned(),
            answer: reason.to_owned(),
        }
    }

    fn target_error(&self) -> ForgeError {
        self.refused("configure one GitHub push URL and a valid base for the selected remote")
    }

    /// The repository resolved from the selected push destination.
    ///
    /// # Errors
    /// A forge error if no destination has been selected.
    pub fn target(&self) -> Result<(&str, &str), ForgeError> {
        self.target
            .as_ref()
            .map(|(repo, base)| (repo.as_str(), base.as_str()))
            .ok_or_else(|| self.target_error())
    }

    fn answer(
        &self,
        budget: Budget<'_>,
        method: &str,
        endpoint: &str,
        fields: &[String],
        json: Option<&[u8]>,
    ) -> Result<Output, ForgeError> {
        let mut command = self.request(method, endpoint);
        for field in fields {
            command.args(["--raw-field", field]);
        }
        if json.is_some() {
            command.args(["--input", "-"]);
        }
        self.sent(command, budget, method, json)
    }

    fn request(&self, method: &str, endpoint: &str) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args([
                "api",
                "--method",
                method,
                "--hostname",
                HOST,
                "--include",
                endpoint,
            ])
            .current_dir(&self.checkout)
            .env("GH_PROMPT_DISABLED", "1")
            .env("GH_NO_UPDATE_NOTIFIER", "1")
            .env("NO_COLOR", "1")
            .env_remove("GH_DEBUG")
            .env_remove("GH_FORCE_TTY");
        command
    }

    fn sent(
        &self,
        command: Command,
        budget: Budget<'_>,
        method: &str,
        json: Option<&[u8]>,
    ) -> Result<Output, ForgeError> {
        let output = capture(command, json, budget.deadline, budget.stop).map_err(|failure| {
            let error = match failure.error {
                CaptureError::Io(error) => self.not_run(error),
                CaptureError::OutOfTime => ForgeError::OutOfTime("gh".to_owned()),
                CaptureError::Stopped => self.refused("forge request stopped"),
                CaptureError::TooLarge => self.unreadable("response exceeded its size limit"),
            };
            if method == "POST" && !failure.started {
                ForgeError::NotDispatched(Box::new(error))
            } else {
                error
            }
        })?;
        Ok(Output {
            success: output.status.success(),
            stdout: output.stdout,
            stderr: output.stderr,
        })
    }

    fn get<T: serde::de::DeserializeOwned>(
        &self,
        budget: Budget<'_>,
        endpoint: &str,
    ) -> Result<(T, bool), ForgeError> {
        self.get_known(budget, endpoint)?
            .ok_or_else(|| self.no_access(404))
    }

    /// Reads as [`Self::get`] does; none where GitHub answers that there is no such thing.
    fn get_known<T: serde::de::DeserializeOwned>(
        &self,
        budget: Budget<'_>,
        endpoint: &str,
    ) -> Result<Option<(T, bool)>, ForgeError> {
        for attempt in 1..=MAX_READ_ATTEMPTS {
            let output = self.answer(budget, "GET", endpoint, &[], None)?;
            let response = Response::parse(&output.stdout);
            if output.success
                && let Some(reply) = response.as_ref().filter(|r| r.status == 200)
            {
                return Ok(Some((self.decode(reply)?, reply.has_next())));
            }
            if response.as_ref().is_some_and(|reply| reply.status == 404) {
                return Ok(None);
            }
            if let Some(delay) = output.retry_delay(response.as_ref(), attempt) {
                if attempt == MAX_READ_ATTEMPTS || delay >= budget.remaining()? {
                    return Err(ForgeError::RetryAfter {
                        status: response.as_ref().map(|reply| reply.status),
                        seconds: whole_seconds(delay),
                    });
                }
                budget.wait(delay)?;
            } else {
                return Err(self.failed(response.as_ref()));
            }
        }
        Err(self.refused("temporary GitHub failure, please retry the read"))
    }

    fn no_access(&self, status: u16) -> ForgeError {
        self.refused(format!(
            "GitHub returned HTTP {status}. Check gh authentication and repository access"
        ))
    }

    fn failed(&self, response: Option<&Response<'_>>) -> ForgeError {
        match response {
            Some(r) if matches!(r.status, 401 | 403 | 404) => self.no_access(r.status),
            Some(r) if r.status >= 300 => {
                self.refused(format!("GitHub returned HTTP {}", r.status))
            }
            Some(_) => self.unreadable("unexpected GitHub response"),
            None => self.refused(
                "GitHub sent no readable HTTP status. Check gh authentication and connectivity",
            ),
        }
    }

    fn decode<T: serde::de::DeserializeOwned>(
        &self,
        response: &Response<'_>,
    ) -> Result<T, ForgeError> {
        serde_json::from_slice(response.body)
            .map_err(|_| self.unreadable("invalid GitHub response JSON"))
    }

    fn reference(&self, repo: &str, number: u64) -> Result<PrRef, ForgeError> {
        PrRef::parse(&format!("{repo}#{number}"))
            .map_err(|_| self.unreadable("invalid pull request reference"))
    }
}

impl Forge for GhForge {
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError> {
        let (repo, base) = self.target()?;
        let (owner, _) = repo.split_once('/').ok_or_else(|| self.target_error())?;
        let head = query_value(&format!("{owner}:{branch}"));
        let base_filter = query_value(base);
        let budget = self.budget();
        let mut found = None;
        for page in 1..=MAX_PAGES {
            // Keep the request on the original authenticated endpoint even when a Link is supplied.
            let endpoint = format!(
                "repos/{repo}/pulls?state=open&head={head}&base={base_filter}&per_page=100&page={page}"
            );
            let (pulls, more): (Vec<Pull>, _) = self.get(budget, &endpoint)?;
            for pull in pulls {
                if pull.matches(repo, base, branch.as_str()) && pull.state() == Some(PrState::Open)
                {
                    let reference = self.reference(repo, pull.number)?;
                    if found.as_ref().is_some_and(|seen| seen != &reference) {
                        return Err(self
                            .refused("multiple open pull requests match the same base and head"));
                    }
                    found = Some(reference);
                }
            }
            if !more {
                return Ok(found);
            }
        }
        Err(self.unreadable("pull request search exceeded its page limit"))
    }

    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError> {
        let pull = self.create(request)?;
        self.reference(self.target()?.0, pull.number)
    }

    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError> {
        self.pull(pull_request)?
            .state()
            .ok_or_else(|| self.unreadable("unrecognized pull request state"))
    }
}

impl GhForge {
    fn create(&self, request: &NewPullRequest<'_>) -> Result<Pull, ForgeError> {
        let (repo, base) = self.target()?;
        if base != request.base {
            return Err(self.target_error());
        }
        let endpoint = format!("repos/{repo}/pulls");
        let fields = [
            format!("head={}", request.head),
            format!("base={base}"),
            format!("title={}", request.title),
            format!("body={}", request.body),
        ];
        let mut command = self.request("POST", &endpoint);
        for field in &fields {
            command.args(["--raw-field", field]);
        }
        if request.draft {
            command.args(["--field", "draft=true"]);
        }
        let output = self.sent(command, self.budget(), "POST", None)?;
        let response = Response::parse(&output.stdout);
        if let Some(reply) = response
            .as_ref()
            .filter(|reply| matches!(reply.status, 401 | 403 | 404 | 422 | 429))
        {
            return Err(ForgeError::CreateRefused {
                status: reply.status,
                retry_after: reply.retry_delay(1, SystemTime::now()).map(whole_seconds),
            });
        }
        let Some(reply) = response
            .as_ref()
            .filter(|r| output.success && r.status == 201)
        else {
            return Err(self.failed(response.as_ref()));
        };
        let pull: Pull = self.decode(reply)?;
        if !pull.matches(repo, base, request.head.as_str()) || pull.state() != Some(PrState::Open) {
            return Err(
                self.unreadable("created pull request did not match the requested base and head")
            );
        }
        Ok(pull)
    }

    fn pull(&self, pull_request: &PrRef) -> Result<Pull, ForgeError> {
        let repo = pull_request.repo_path();
        let number = pull_request.number();
        if repo.split('/').count() != 2 {
            return Err(self.unreadable("invalid GitHub pull request repository"));
        }
        let endpoint = format!("repos/{repo}/pulls/{number}");
        let (pull, _): (Pull, _) = self.get(self.budget(), &endpoint)?;
        if pull.number != number || !pull.base.in_repository(repo) {
            return Err(
                self.unreadable("pull request response did not match the requested reference")
            );
        }
        Ok(pull)
    }
}

#[derive(Clone, Copy)]
struct Budget<'a> {
    deadline: Instant,
    stop: &'a AtomicBool,
}

impl Budget<'_> {
    fn remaining(self) -> Result<Duration, ForgeError> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(ForgeError::Refused {
                program: "gh".to_owned(),
                said: "forge request stopped".to_owned(),
            });
        }
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| ForgeError::OutOfTime("gh".to_owned()))
    }

    fn wait(self, delay: Duration) -> Result<(), ForgeError> {
        let until = Instant::now() + delay;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            std::thread::sleep(left.min(POLL).min(self.remaining()?));
        }
        Ok(())
    }
}

fn whole_seconds(duration: Duration) -> u64 {
    duration
        .as_secs()
        .saturating_add(u64::from(duration.subsec_nanos() != 0))
}

struct Output {
    success: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Output {
    fn retry_delay(&self, response: Option<&Response<'_>>, attempt: u32) -> Option<Duration> {
        if let Some(response) = response {
            return response.retry_delay(attempt, SystemTime::now());
        }
        let stderr = String::from_utf8_lossy(&self.stderr);
        let temporary = [
            "connection reset by peer",
            "i/o timeout",
            "unexpected EOF",
            "TLS handshake timeout",
        ];
        (!self.success && temporary.iter().any(|message| stderr.contains(message)))
            .then(|| backoff(attempt))
    }
}

struct Response<'a> {
    status: u16,
    headers: &'a str,
    body: &'a [u8],
}

impl<'a> Response<'a> {
    fn parse(bytes: &'a [u8]) -> Option<Self> {
        let mut lines = bytes.split_inclusive(|&byte| byte == b'\n');
        let status_line = std::str::from_utf8(lines.next()?).ok()?;
        let mut status_parts = status_line.split_whitespace();
        if !status_parts.next()?.starts_with("HTTP/") {
            return None;
        }
        let status = status_parts.next()?.parse().ok()?;
        let mut headers_end = status_line.len();
        for line in lines {
            if matches!(line, b"\r\n" | b"\n") {
                return Some(Self {
                    status,
                    headers: std::str::from_utf8(&bytes[status_line.len()..headers_end]).ok()?,
                    body: &bytes[headers_end + line.len()..],
                });
            }
            headers_end += line.len();
        }
        None
    }

    fn header(&self, key: &str) -> Option<&str> {
        self.headers.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case(key).then(|| value.trim())
        })
    }

    fn has_next(&self) -> bool {
        self.header("link").is_some_and(|link| {
            link.split(',').any(|entry| {
                entry
                    .split(';')
                    .skip(1)
                    .any(|parameter| parameter.trim() == "rel=\"next\"")
            })
        })
    }

    fn retry_delay(&self, attempt: u32, now: SystemTime) -> Option<Duration> {
        let retry_after = self.header("retry-after").and_then(|value| {
            value
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    let retry = httpdate::parse_http_date(value).ok()?;
                    Some(retry.duration_since(now).unwrap_or_default())
                })
        });
        let exhausted = self.header("x-ratelimit-remaining") == Some("0");
        let reset = self.header("x-ratelimit-reset").and_then(|value| {
            let epoch = value.parse::<u64>().ok()?;
            let reset = UNIX_EPOCH.checked_add(Duration::from_secs(epoch))?;
            Some(reset.duration_since(now).unwrap_or_default())
        });
        let rate_limited = self.status == 429
            || (self.status == 403 && (exhausted || retry_after.is_some() || self.rate_message()));
        if rate_limited {
            let reset = if exhausted { reset } else { None };
            return Some(match retry_after.max(reset) {
                Some(delay) => delay.max(backoff(attempt)),
                None => Duration::from_secs(60) * (1 << (attempt - 1)),
            });
        }
        matches!(self.status, 408 | 500 | 502..=504)
            .then(|| retry_after.unwrap_or_default().max(backoff(attempt)))
    }

    fn rate_message(&self) -> bool {
        #[derive(Deserialize)]
        struct ErrorMessage {
            message: String,
        }
        serde_json::from_slice::<ErrorMessage>(self.body)
            .is_ok_and(|error| error.message.to_ascii_lowercase().contains("rate limit"))
    }
}

fn backoff(attempt: u32) -> Duration {
    Duration::from_secs(1 << (attempt - 1))
}

#[derive(Deserialize)]
struct Pull {
    number: u64,
    state: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    merged_at: Option<String>,
    base: PullBranch,
    head: PullBranch,
    #[serde(default)]
    draft: bool,
}

impl Pull {
    fn state(&self) -> Option<PrState> {
        self.checked_status().map(CheckedPrStatus::state)
    }

    fn checked_status(&self) -> Option<CheckedPrStatus> {
        match (self.state.as_str(), self.merged_at.as_deref()) {
            ("open", None) => Some(CheckedPrStatus::Open),
            ("closed", None) => Some(CheckedPrStatus::Closed),
            ("closed", Some(time)) => OffsetDateTime::parse(time, &Rfc3339)
                .ok()
                .map(CheckedPrStatus::Merged),
            _ => None,
        }
    }

    fn matches(&self, repo: &str, base: &str, head: &str) -> bool {
        self.base.branch == base
            && self.head.branch == head
            && self.base.in_repository(repo)
            && self.head.in_repository(repo)
    }
}

#[derive(Deserialize)]
struct PullBranch {
    #[serde(rename = "ref")]
    branch: String,
    sha: Option<CommitSha>,
    repo: Option<PullRepository>,
}

impl PullBranch {
    fn in_repository(&self, path: &str) -> bool {
        self.repo
            .as_ref()
            .is_some_and(|repo| repo.full_name.eq_ignore_ascii_case(path))
    }
}

#[derive(Deserialize)]
struct PullRepository {
    full_name: String,
}

fn query_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    const HEX: &[u8] = b"0123456789ABCDEF";
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push('%');
            encoded.push(char::from(HEX[usize::from(byte >> 4)]));
            encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    encoded
}
