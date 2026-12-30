//! The pull requests of a repository that a person picks from, and the base of one.

use serde::Deserialize;

use yw_domain::member::ExternalLogin;
use yw_domain::radar::{BranchName, is_no_branch};
use yw_domain::review::PrRef;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::run::starts::{PullsRest, Starts};
use yw_domain::tracker::TrackerRepo;
use yw_run::{
    ForgeBranch, ForgeError, HeadRepository, NamedPullError, NamedPullRequest, OpenPullRequests,
    PrState, PullRequest, PullRequests, RetargetError,
};

use super::pulls::{Pull, PullBranch};
use super::transport::{Budget, Response};
use super::{GhForge, HOST, MAX_PAGES};

impl PullRequests for GhForge {
    fn open_pull_requests(&self, sought: &str) -> Result<OpenPullRequests, ForgeError> {
        let budget = self.budget();
        let (listed, rest) = self.sought_among_open(budget, sought)?;
        Ok(OpenPullRequests {
            listed,
            rest,
            signed_in: self.signed_in(budget)?,
        })
    }

    fn named_pull_request(&self, named: &str) -> Result<NamedPullRequest, NamedPullError> {
        let (repo, _) = self.target()?;
        let reference = named_in(named, repo).ok_or(NamedPullError::Unnamed)?;
        if !reference.repo_path().eq_ignore_ascii_case(repo) {
            return Err(NamedPullError::Elsewhere {
                named: reference,
                repository: repo.to_owned(),
            });
        }
        let budget = self.budget();
        let number = reference.number();
        let endpoint = format!("repos/{repo}/pulls/{number}");
        let Some((shown, _)) = self.get_known::<ShownPull>(budget, &endpoint)? else {
            return Err(NamedPullError::Unknown(reference));
        };
        if !shown.pull.is(repo, number) {
            return Err(self.unreadable("it is about another pull request").into());
        }
        let state = self.standing(&shown.pull)?;
        let text = shown.body.clone().unwrap_or_default();
        let is_of_default = shown.is_of_default();
        Ok(NamedPullRequest {
            text,
            is_of_default,
            pull_request: self.told(shown, repo)?,
            state,
            signed_in: self.signed_in(budget)?,
        })
    }

    fn retarget(&self, pull_request: &PrRef, base: &BranchName) -> Result<(), RetargetError> {
        let now = self.pull(pull_request)?;
        if now.base.branch == base.as_str() {
            return Ok(());
        }
        match self.standing(&now)? {
            PrState::Open => {}
            PrState::Merged => return Err(RetargetError::Merged(pull_request.clone())),
            PrState::Closed => return Err(RetargetError::Closed(pull_request.clone())),
        }
        let (repo, number) = (pull_request.repo_path(), pull_request.number());
        let endpoint = format!("repos/{repo}/pulls/{number}");
        let fields = [format!("base={base}")];
        let output = self.answer(self.budget(), "PATCH", &endpoint, &fields, None)?;
        let reply = Response::parse(&output.stdout);
        let Some(reply) = reply.as_ref().filter(|r| output.success && r.status == 200) else {
            return Err(self.failed(reply.as_ref()).into());
        };
        let changed: Pull = self.decode(reply)?;
        if !changed.is(repo, number) || changed.base.branch != base.as_str() {
            return Err(self
                .unreadable("the changed pull request does not have the base asked for")
                .into());
        }
        Ok(())
    }
}

impl GhForge {
    /// Those of the open pull requests that `sought` finds, and what is open beside them. The search
    /// goes through what is listed: the one GitHub has does not tell a pull request's branches or
    /// commit, finds no part of a branch's name, and is granted far fewer requests.
    fn sought_among_open(
        &self,
        budget: Budget<'_>,
        sought: &str,
    ) -> Result<(Vec<PullRequest>, PullsRest), ForgeError> {
        const MOST: usize = Starts::MAX_PULLS;
        let (repo, _) = self.target()?;
        let mut listed: Vec<PullRequest> = Vec::new();
        for page in 1..=MAX_PAGES {
            let endpoint = format!(
                "repos/{repo}/pulls?state=open&sort=updated&direction=desc&per_page={MOST}&page={page}"
            );
            let (shown, more): (Vec<ShownPull>, _) = self.get(budget, &endpoint)?;
            for shown in shown {
                let pull = self.told(shown, repo)?;
                // One that changes while the pages are read moves the others on to the next page.
                let is_listed = listed.iter().any(|seen| seen.reference == pull.reference);
                if is_listed || !pull.is_sought_by(sought) {
                    continue;
                }
                if listed.len() == MOST {
                    return Ok((listed, PullsRest::More));
                }
                listed.push(pull);
            }
            if !more {
                return Ok((listed, PullsRest::Nothing));
            }
            if listed.len() == MOST {
                break;
            }
        }
        let rest = if sought.trim().is_empty() {
            PullsRest::More
        } else {
            PullsRest::NotLookedAt
        };
        Ok((listed, rest))
    }

    /// The account that `gh` is signed in to.
    pub(super) fn signed_in(&self, budget: Budget<'_>) -> Result<ExternalLogin, ForgeError> {
        let (account, _): (Account, _) = self.get(budget, "user")?;
        Ok(account.login)
    }

    fn standing(&self, pull: &Pull) -> Result<PrState, ForgeError> {
        pull.state()
            .ok_or_else(|| self.unreadable("unrecognized pull request state"))
    }

    fn told(&self, shown: ShownPull, repo: &str) -> Result<PullRequest, ForgeError> {
        shown
            .read(repo)
            .ok_or_else(|| self.unreadable("invalid GitHub pull request"))
    }
}

#[derive(Deserialize)]
struct Account {
    login: ExternalLogin,
}

/// A pull request as GitHub shows it, with what a person knows it by.
#[derive(Deserialize)]
pub(super) struct ShownPull {
    title: String,
    /// Nothing for one without a text.
    body: Option<String>,
    /// Nobody once the account is deleted.
    user: Option<Account>,
    #[serde(flatten)]
    pull: Pull,
}

impl ShownPull {
    /// Whether its branch is named as the default one of the repository it goes into.
    fn is_of_default(&self) -> bool {
        let into = self.pull.base.repo.as_ref();
        let default = into.and_then(|repo| repo.default_branch.as_ref());
        default == Some(&self.pull.head.branch)
    }

    /// It as one of `repo`; none when GitHub left out its commit or names it as nothing is named.
    pub(super) fn read(self, repo: &str) -> Option<PullRequest> {
        let head = self.pull.head;
        let head_repository = match &head.repo {
            None => HeadRepository::Gone,
            Some(_) if head.in_repository(repo) => HeadRepository::Own,
            Some(fork) => HeadRepository::Fork(TrackerRepo::parse(&fork.full_name).ok()?),
        };
        Some(PullRequest {
            reference: PrRef::parse(&format!("{repo}#{}", self.pull.number)).ok()?,
            title: ForeignLine::of(&self.title),
            author: self.user.map(|user| user.login),
            head_repository,
            commit: head.sha.clone()?,
            head: head.named(),
            base: self.pull.base.named(),
            draft: self.pull.draft,
        })
    }
}

impl PullBranch {
    fn named(self) -> ForgeBranch {
        match BranchName::parse(&self.branch) {
            Ok(name) if !is_no_branch(name.as_str()) => ForgeBranch::Named(name),
            Ok(_) | Err(_) => ForgeBranch::Unfit(ForeignLine::of(&self.branch)),
        }
    }
}

/// The pull request that a person names: by its number alone, as one of `repo`, or with its
/// repository, also by the address of any of its pages.
pub(super) fn named_in(named: &str, repo: &str) -> Option<PrRef> {
    let named = named.trim();
    let number = named.strip_prefix('#').unwrap_or(named);
    let full = if number.bytes().all(|byte| byte.is_ascii_digit()) {
        format!("{repo}#{number}")
    } else {
        addressed(named).unwrap_or_else(|| named.to_owned())
    };
    PrRef::parse(&full).ok()
}

/// The pull request whose page on GitHub `address` is, as it is written with its repository.
fn addressed(address: &str) -> Option<String> {
    let page = address.strip_prefix("https://").unwrap_or(address);
    let path = page.strip_prefix(HOST)?.strip_prefix('/')?;
    let path = path.split(['?', '#']).next()?;
    let mut parts = path.split('/');
    let (owner, name) = (parts.next()?, parts.next()?);
    let number = parts
        .next()
        .filter(|kind| *kind == "pull")
        .and(parts.next())?;
    Some(format!("{owner}/{name}#{number}"))
}
