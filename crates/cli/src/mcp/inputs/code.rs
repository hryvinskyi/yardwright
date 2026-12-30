//! What `yw_explore` and `yw_impact` take, and which question that is: one to the files of the checkout,
//! or one to the published code of a repository.

use std::time::Duration;

use rmcp::schemars::{self, JsonSchema};
use serde::Deserialize;

use yw_client::api::{ExploreCode, ImpactOfBranch};
use yw_code_graph::{Limits, View};
use yw_code_model::answer::Continuation;
use yw_code_model::snapshot::Revision;
use yw_domain::radar::BranchName;

use super::invalid;
use crate::commands::code::{HEAD, LocalAsk};
use crate::failure::Failure;

/// The size of one part of an answer, unless the agent says otherwise. The code of the first
/// definitions comes on top.
const USUAL: Limits = Limits {
    depth: 2,
    limit: 16,
    bytes: 32 * 1024,
};

/// How long a question to the files of the checkout is worked on.
const MOST_TIME: Duration = Duration::from_secs(3);

/// `yw_explore`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExploreInput {
    /// A name such as `Transport::send`, a place as `path:line:byte-column`, or a question that contains
    /// them. Several names are told with the ways between them. A sentence without a name, such as
    /// `where is a refund rounded`, leads to the definitions whose names fit it best: ask for one of them
    /// by its place.
    pub query: String,
    /// Ask about the published code of this repository, by its id or the end of its address. Without it
    /// the files of the checkout you work in answer.
    #[serde(default)]
    pub repo: Option<String>,
    /// With `repo`: a published branch. Without it the default branch.
    #[serde(default)]
    pub branch: Option<String>,
    /// A commit in the place of the files as they are now: any name that Git has for it. With `repo` the
    /// full name of a published commit.
    #[serde(default)]
    pub revision: Option<String>,
    /// Without `repo`: read the staging area in the place of the working files.
    #[serde(default)]
    pub staged: bool,
    /// With `repo`: `all` goes on into every other repository that you read, at its default branch.
    /// `web@<commit>,docs@<commit>` does the same, and reads these two at these published commits.
    #[serde(default)]
    pub across: Option<String>,
    /// How many steps away links are followed, from 0 to 8 (2 unless given).
    #[serde(default)]
    pub depth: Option<u32>,
    /// How many definitions one part of the answer holds, from 1 to 200 (16 unless given).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Without `repo`: ask the programs that a person allowed on this machine about what the code leaves
    /// open.
    #[serde(default)]
    pub verify: bool,
    /// Go on where an answer ended: its `more`, with every other field as it was.
    #[serde(default, rename = "continue")]
    pub more: Option<String>,
}

/// `yw_impact`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImpactInput {
    /// What to compare with: any name that Git has for a commit (HEAD unless given). With `repo` the full
    /// name of a published commit; without it the one that the branch was published with as its base.
    #[serde(default)]
    pub base: Option<String>,
    /// Ask what a published branch of this repository changes, by its id or the end of its address.
    /// Without it the files of the checkout you work in are compared.
    #[serde(default)]
    pub repo: Option<String>,
    /// The published branch; needed with `repo`.
    #[serde(default)]
    pub branch: Option<String>,
    /// A commit in the place of the files as they are now: any name that Git has for it. With `repo` the
    /// full name of a commit that was published on the branch.
    #[serde(default)]
    pub revision: Option<String>,
    /// Without `repo`: compare the staging area in the place of the working files.
    #[serde(default)]
    pub staged: bool,
    /// With `repo`: `all` goes on into every other repository that you read, at its default branch.
    /// `web@<commit>,docs@<commit>` does the same, and reads these two at these published commits.
    #[serde(default)]
    pub across: Option<String>,
    /// How many steps away links are followed, from 0 to 8 (2 unless given).
    #[serde(default)]
    pub depth: Option<u32>,
    /// How many definitions one part of the answer holds, from 1 to 200 (16 unless given).
    #[serde(default)]
    pub limit: Option<usize>,
    /// Without `repo`: ask the programs that a person allowed on this machine about what the code leaves
    /// open.
    #[serde(default)]
    pub verify: bool,
    /// Go on where an answer ended: its `more`, with every other field as it was.
    #[serde(default, rename = "continue")]
    pub more: Option<String>,
}

/// Which code a question is about.
#[derive(Debug, PartialEq)]
pub enum CodeQuestion<H, P> {
    /// The files of the checkout.
    Here(H),
    /// What is published of a repository.
    Published {
        /// The repository as the agent calls it.
        repo: String,
        /// The question.
        question: P,
    },
}

/// What stands around a definition in the checkout.
#[derive(Debug, PartialEq)]
pub struct ExploreHere {
    /// The question.
    pub query: String,
    /// How it is asked.
    pub ask: LocalAsk,
}

/// What changed in the checkout.
#[derive(Debug, PartialEq)]
pub struct ImpactHere {
    /// What it is compared with.
    pub base: String,
    /// How it is asked.
    pub ask: LocalAsk,
}

impl ExploreInput {
    /// The question that is asked.
    ///
    /// # Errors
    /// A [`Failure`] naming the field that has no meaning beside the others, or cannot be read.
    pub fn question(self) -> Result<CodeQuestion<ExploreHere, ExploreCode>, Failure> {
        let limits = limits(self.depth, self.limit);
        let more = self.more.map(Continuation::from);
        let Some(repo) = self.repo else {
            needs_a_repository(self.branch.as_deref(), self.across.as_deref())?;
            return Ok(CodeQuestion::Here(ExploreHere {
                query: self.query,
                ask: here(self.revision, self.staged, self.verify, limits, more)?,
            }));
        };
        needs_the_checkout(self.staged, self.verify)?;
        if self.branch.is_some() && self.revision.is_some() {
            return Err(invalid(
                "revision",
                "a commit is a state by itself; pass it or `branch`, not both",
            ));
        }
        Ok(CodeQuestion::Published {
            repo,
            question: ExploreCode {
                query: self.query,
                branch: branch(self.branch.as_deref())?,
                revision: commit("revision", self.revision.as_deref())?,
                across: self.across,
                depth: limits.depth,
                limit: limits.limit,
                bytes: Some(limits.bytes),
                more,
            },
        })
    }
}

impl ImpactInput {
    /// The question that is asked.
    ///
    /// # Errors
    /// As [`ExploreInput::question`].
    pub fn question(self) -> Result<CodeQuestion<ImpactHere, ImpactOfBranch>, Failure> {
        let limits = limits(self.depth, self.limit);
        let more = self.more.map(Continuation::from);
        let Some(repo) = self.repo else {
            needs_a_repository(self.branch.as_deref(), self.across.as_deref())?;
            return Ok(CodeQuestion::Here(ImpactHere {
                base: self.base.unwrap_or_else(|| HEAD.to_owned()),
                ask: here(self.revision, self.staged, self.verify, limits, more)?,
            }));
        };
        needs_the_checkout(self.staged, self.verify)?;
        let branch = branch(self.branch.as_deref())?.ok_or_else(|| {
            invalid(
                "branch",
                "name the published branch whose changes are meant",
            )
        })?;
        Ok(CodeQuestion::Published {
            repo,
            question: ImpactOfBranch {
                branch,
                revision: commit("revision", self.revision.as_deref())?,
                base: commit("base", self.base.as_deref())?,
                across: self.across,
                depth: limits.depth,
                limit: limits.limit,
                bytes: Some(limits.bytes),
                more,
            },
        })
    }
}

fn limits(depth: Option<u32>, limit: Option<usize>) -> Limits {
    Limits {
        depth: depth.unwrap_or(USUAL.depth),
        limit: limit.unwrap_or(USUAL.limit),
        ..USUAL
    }
}

/// How a question to the files of the checkout is asked.
fn here(
    revision: Option<String>,
    staged: bool,
    verify: bool,
    limits: Limits,
    more: Option<Continuation>,
) -> Result<LocalAsk, Failure> {
    let view = match (revision, staged) {
        (Some(_), true) => {
            return Err(invalid(
                "staged",
                "the staging area and a commit are two states; pass it or `revision`, not both",
            ));
        }
        (Some(revision), false) => View::Revision(revision),
        (None, true) => View::Staged,
        (None, false) => View::Working,
    };
    Ok(LocalAsk {
        view,
        limits,
        more,
        texts: true,
        verify,
        most: MOST_TIME,
    })
}

/// Refuses what has a meaning for published code only.
fn needs_a_repository(branch: Option<&str>, across: Option<&str>) -> Result<(), Failure> {
    if branch.is_some() {
        return Err(invalid(
            "branch",
            "this names a published branch; pass `repo` with it, or `revision` for a branch of the checkout",
        ));
    }
    if across.is_some() {
        return Err(invalid(
            "across",
            "only published code is gone on with in other repositories; pass `repo` with it",
        ));
    }
    Ok(())
}

/// Refuses what has a meaning for the files of the checkout only.
fn needs_the_checkout(staged: bool, verify: bool) -> Result<(), Failure> {
    if staged {
        return Err(invalid(
            "staged",
            "published code has no staging area; leave out this field or `repo`",
        ));
    }
    if verify {
        return Err(invalid(
            "verify",
            "programs of this machine are asked about the checkout only; leave out this field or `repo`",
        ));
    }
    Ok(())
}

fn branch(text: Option<&str>) -> Result<Option<BranchName>, Failure> {
    let read =
        |text| BranchName::parse(text).map_err(|error| invalid("branch", &error.to_string()));
    text.map(read).transpose()
}

/// The full name of a published commit.
fn commit(field: &str, text: Option<&str>) -> Result<Option<Revision>, Failure> {
    let read = |text| Revision::parse(text).map_err(|error| invalid(field, &error.to_string()));
    text.map(read).transpose()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const COMMIT: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";

    fn explore(input: Value) -> Result<CodeQuestion<ExploreHere, ExploreCode>, Failure> {
        serde_json::from_value::<ExploreInput>(input)
            .unwrap()
            .question()
    }

    fn impact(input: Value) -> Result<CodeQuestion<ImpactHere, ImpactOfBranch>, Failure> {
        serde_json::from_value::<ImpactInput>(input)
            .unwrap()
            .question()
    }

    fn asked(view: View) -> LocalAsk {
        LocalAsk {
            view,
            limits: USUAL,
            more: None,
            texts: true,
            verify: false,
            most: MOST_TIME,
        }
    }

    #[test]
    fn without_a_repository_the_files_of_the_checkout_are_asked() {
        let plain = explore(json!({"query": "send"})).unwrap();
        let CodeQuestion::Here(plain) = plain else {
            panic!("{plain:?}")
        };
        assert_eq!(plain.query, "send");
        assert_eq!(plain.ask, asked(View::Working));
        let Limits {
            depth,
            limit,
            bytes,
        } = plain.ask.limits;
        assert_eq!((depth, limit, bytes), (2, 16, 32 * 1024));

        let input = json!({
            "query": "send", "revision": "HEAD~1", "depth": 3, "limit": 5, "verify": true,
            "continue": "text",
        });
        let CodeQuestion::Here(all) = explore(input).unwrap() else {
            panic!("it asks elsewhere")
        };
        let expected = LocalAsk {
            limits: Limits {
                depth: 3,
                limit: 5,
                ..USUAL
            },
            more: Some(Continuation::from("text".to_owned())),
            verify: true,
            ..asked(View::Revision("HEAD~1".to_owned()))
        };
        assert_eq!(all.ask, expected);

        for (input, base, view) in [
            (json!({}), "HEAD", View::Working),
            (
                json!({"base": "main", "staged": true}),
                "main",
                View::Staged,
            ),
        ] {
            let ask = asked(view);
            let base = base.to_owned();
            let expected = CodeQuestion::Here(ImpactHere { base, ask });
            assert_eq!(impact(input).unwrap(), expected);
        }
    }

    #[test]
    fn with_a_repository_its_published_code_is_asked() {
        let commit = || Some(Revision::parse(COMMIT).unwrap());
        let input = json!({
            "query": "send", "repo": "acme/api", "revision": COMMIT, "across": "all",
            "depth": 1, "limit": 4, "continue": "text",
        });
        let question = ExploreCode {
            query: "send".to_owned(),
            branch: None,
            revision: commit(),
            across: Some("all".to_owned()),
            depth: 1,
            limit: 4,
            bytes: Some(32 * 1024),
            more: Some(Continuation::from("text".to_owned())),
        };
        let repo = "acme/api".to_owned();
        let expected = CodeQuestion::Published { repo, question };
        assert_eq!(explore(input).unwrap(), expected);

        let input = json!({
            "repo": "api", "branch": "feat/refunds", "revision": COMMIT, "base": COMMIT,
        });
        let question = ImpactOfBranch {
            branch: BranchName::parse("feat/refunds").unwrap(),
            revision: commit(),
            base: commit(),
            across: None,
            depth: 2,
            limit: 16,
            bytes: Some(32 * 1024),
            more: None,
        };
        let repo = "api".to_owned();
        let expected = CodeQuestion::Published { repo, question };
        assert_eq!(impact(input).unwrap(), expected);
    }

    #[test]
    fn a_field_without_a_meaning_beside_the_others_is_refused_by_its_name() {
        let refused = |failure: Option<Failure>, field: &str, way: &str| {
            let failure = failure.unwrap_or_else(|| panic!("{field} is passed over"));
            assert_eq!(failure.code, "invalid_input", "{failure:?}");
            let told = &failure.message;
            assert!(told.starts_with(&format!("`{field}`:")), "{told}");
            assert!(told.contains(way), "{field}: {way}: {told}");
        };
        for (fields, field, way) in [
            (json!({"branch": "main"}), "branch", "`repo`"),
            (json!({"across": "all"}), "across", "`repo`"),
            (
                json!({"revision": "HEAD", "staged": true}),
                "staged",
                "`revision`",
            ),
            (
                json!({"repo": "api", "branch": "main", "staged": true}),
                "staged",
                "`repo`",
            ),
            (
                json!({"repo": "api", "branch": "main", "verify": true}),
                "verify",
                "`repo`",
            ),
            (json!({"repo": "api", "branch": "no..name"}), "branch", ""),
        ] {
            refused(impact(fields.clone()).err(), field, way);
            let mut fields = fields;
            fields["query"] = json!("send");
            refused(explore(fields).err(), field, way);
        }
        for (fields, field, way) in [
            (json!({"revision": "main"}), "revision", "full name"),
            (
                json!({"branch": "main", "revision": COMMIT}),
                "revision",
                "`branch`",
            ),
        ] {
            let mut fields = fields;
            fields["query"] = json!("send");
            fields["repo"] = json!("api");
            refused(explore(fields).err(), field, way);
        }
        for (fields, field, way) in [
            (json!({}), "branch", "published branch"),
            (
                json!({"branch": "main", "base": "main"}),
                "base",
                "full name",
            ),
        ] {
            let mut fields = fields;
            fields["repo"] = json!("api");
            refused(impact(fields).err(), field, way);
        }
    }
}
