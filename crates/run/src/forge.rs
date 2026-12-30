//! Where a run's pull request lives, and what its text says.

use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::label::as_it_reads;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::story::plain_line;
use yw_domain::tracker::TrackerRepo;

/// The forge a repository's pull requests live on, as the person signed in to it.
pub trait Forge {
    /// The open pull request whose head is `branch`, if there is one.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError>;

    /// Opens a pull request.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge did not say it opened one, which does not mean it did not.
    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError>;

    /// Where a pull request stands.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError>;
}

/// The pull requests of a repository that no run has to have opened, as the person signed in to its
/// forge finds and changes them.
pub trait PullRequests {
    /// The open ones that `sought` finds, or all of them where it is empty: at most
    /// [`OpenPullRequests::MOST`], the last changed first.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn open_pull_requests(&self, sought: &str) -> Result<OpenPullRequests, ForgeError>;

    /// The one a person names by its number or its address, whether it is open or not.
    ///
    /// # Errors
    /// [`NamedPullError`] when they name none of the repository, or the forge cannot say.
    fn named_pull_request(&self, named: &str) -> Result<NamedPullRequest, NamedPullError>;

    /// Makes `base` the branch a pull request goes into. One that goes into it already is left as it
    /// is, also when it is no longer open, so what was cut short is done by asking again.
    ///
    /// # Errors
    /// [`RetargetError`] when it is no longer open, or the forge did not say that it changed it, which
    /// does not mean it did not.
    fn retarget(&self, pull_request: &PrRef, base: &BranchName) -> Result<(), RetargetError>;
}

/// A pull request as its forge shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequest {
    /// Where it is.
    pub reference: PrRef,
    /// Its title, on one line and without control characters. Characters that a reader would not see
    /// are left in it.
    pub title: String,
    /// Who opened it; nobody once their account is deleted.
    pub author: Option<ExternalLogin>,
    /// The branch it brings in.
    pub head: ForgeBranch,
    /// Where that branch is.
    pub head_repository: HeadRepository,
    /// The commit that branch is at.
    pub commit: CommitSha,
    /// The branch it goes into.
    pub base: ForgeBranch,
    /// Whether it is a draft.
    pub draft: bool,
}

impl PullRequest {
    /// Whether its branch is in another repository than the one it goes into.
    pub const fn is_from_a_fork(&self) -> bool {
        match self.head_repository {
            HeadRepository::Own => false,
            HeadRepository::Fork(_) | HeadRepository::Gone => true,
        }
    }

    /// Whether the account `login` opened it.
    pub fn is_by(&self, login: &ExternalLogin) -> bool {
        self.author
            .as_ref()
            .is_some_and(|author| author.is_same_as(login))
    }

    /// Whether `sought` is its number, or a part of its title, its author or its branch as those
    /// read. Nothing is a part of everything.
    pub fn is_sought_by(&self, sought: &str) -> bool {
        let sought = as_it_reads(sought);
        let number = sought.strip_prefix('#').unwrap_or(&sought);
        let author = self.author.as_ref().map_or("", ExternalLogin::as_str);
        number == self.reference.number().to_string()
            || [&self.title, author, self.head.as_str()]
                .iter()
                .any(|text| as_it_reads(&plain_line(text)).contains(&sought))
    }
}

/// A branch as a forge names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ForgeBranch {
    /// Git takes the name for a branch.
    Named(BranchName),
    /// Git would not, or would take it for something else, so no work can start from it. The name is on
    /// one line and without control characters, to be shown and nothing else.
    Unfit(String),
}

impl ForgeBranch {
    /// Its name, to be shown.
    pub fn as_str(&self) -> &str {
        match self {
            Self::Named(name) => name.as_str(),
            Self::Unfit(name) => name,
        }
    }
}

/// The repository that the branch of a pull request is in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadRepository {
    /// The one the pull request goes into.
    Own,
    /// Another one.
    Fork(TrackerRepo),
    /// Another one that was deleted, or that the forge does not show.
    Gone,
}

/// Open pull requests of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPullRequests {
    /// The last changed first.
    pub listed: Vec<PullRequest>,
    /// What is open beside them.
    pub rest: Rest,
    /// The account that asked.
    pub signed_in: ExternalLogin,
}

impl OpenPullRequests {
    /// The most that are listed at once.
    pub const MOST: usize = 50;
}

/// What is open beside the pull requests of a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rest {
    /// None that was sought.
    Nothing,
    /// At least one more that was sought.
    More,
    /// Some that nobody looked at, so whether any of them was sought is not known.
    NotLookedAt,
}

/// A pull request a person named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedPullRequest {
    /// It.
    pub pull_request: PullRequest,
    /// Where it stands.
    pub state: PrState,
    /// The account that asked.
    pub signed_in: ExternalLogin,
}

/// Why there is no pull request by the name a person gave.
#[derive(Debug, Error)]
pub enum NamedPullError {
    /// The name is neither a number nor an address.
    #[error("name a pull request by its number or its address, such as 42 or acme/widgets#42")]
    Unnamed,
    /// It is one of another repository.
    #[error("{named} is not a pull request of {repository}")]
    Elsewhere {
        /// What they named.
        named: PrRef,
        /// The repository they were to name one of.
        repository: String,
    },
    /// The forge knows none, or does not show it to this account.
    #[error("there is no pull request {0}, or the account signed in here may not see it")]
    Unknown(PrRef),
    /// The forge gave no answer.
    #[error(transparent)]
    Forge(#[from] ForgeError),
}

/// Why the base of a pull request was not changed.
#[derive(Debug, Error)]
pub enum RetargetError {
    /// It was merged.
    #[error("{0} was merged, so its base cannot be changed")]
    Merged(PrRef),
    /// It was closed without a merge.
    #[error("{0} was closed, so its base cannot be changed")]
    Closed(PrRef),
    /// The forge did not confirm the change.
    #[error(transparent)]
    Forge(#[from] ForgeError),
}

/// A pull request to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPullRequest<'a> {
    /// The branch it brings in.
    pub head: &'a BranchName,
    /// The branch it goes into.
    pub base: &'a str,
    /// Its title.
    pub title: &'a str,
    /// Its text.
    pub body: &'a str,
    /// Whether it opens as a draft.
    pub draft: bool,
}

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// It waits for a person.
    Open,
    /// It was merged.
    Merged,
    /// It was closed without a merge.
    Closed,
}

/// Why the forge gave no answer.
#[derive(Debug, Error)]
pub enum ForgeError {
    /// Its program could not be run.
    #[error("{program} could not be run: {source}")]
    NotRun {
        /// The program.
        program: String,
        /// Why.
        source: std::io::Error,
    },
    /// It did not answer in time.
    #[error("{0} did not answer in time")]
    OutOfTime(String),
    /// The client did not start the process that would send a forge write.
    #[error("the forge request was not dispatched: {0}")]
    NotDispatched(Box<ForgeError>),
    /// A temporary read failure exhausted the current retry budget.
    #[error("temporary GitHub failure, please retry after at least {seconds} seconds")]
    RetryAfter {
        /// The last HTTP response status, if available.
        status: Option<u16>,
        /// The minimum delay before another attempt.
        seconds: u64,
    },
    /// GitHub definitively rejected a pull request creation attempt.
    #[error("GitHub returned HTTP {status} before creating the pull request")]
    CreateRefused {
        /// An HTTP status that confirms the request made no change.
        status: u16,
        /// The minimum delay before retrying after a rate limit.
        retry_after: Option<u64>,
    },
    /// It refused.
    #[error("{program} refused: {said}")]
    Refused {
        /// The program.
        program: String,
        /// What it said.
        said: String,
    },
    /// The pull request no longer joins the branches it was published with.
    #[error("{0} refused: the pull request does not match the publication branches")]
    Retargeted(String),
    /// Its answer could not be read.
    #[error("{program} gave an answer that cannot be read: {answer}")]
    Unreadable {
        /// The program.
        program: String,
        /// The answer.
        answer: String,
    },
}
