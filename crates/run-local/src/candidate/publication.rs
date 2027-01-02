//! How a project publishes a candidate, by its file.

use std::path::PathBuf;
use std::time::Duration;

use serde::Deserialize;

use yw_domain::paths::PathGlob;
use yw_domain::proposal::{ProposalWords, ProposedCandidate};
use yw_domain::run::tools::VariableName;
use yw_extension::Settings;

use super::scenario::{CandidateFault, time, variables};

/// The program that publishes a candidate once it is approved, and what a person is told of the way back.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PublicationTable {
    /// The full path of the manifest of the program. The manifest and the program lie outside the checkout
    /// and its worktrees.
    manifest: PathBuf,
    /// What the program is set to, by the names that its manifest gives. An approval holds for these
    /// settings only. The proposal shows them to the whole project: a secret belongs in a variable.
    #[serde(default)]
    settings: Settings,
    /// The names of the variables of your terminal that the program gets: the same ones that its manifest
    /// asks for. Whoever proposes the candidate or publishes it has them in the terminal.
    #[serde(default)]
    variables: Vec<String>,
    /// How long yw waits for the version to work after the request to publish it was accepted, like `1h`.
    /// `30m` when not set. The same command waits on after that.
    timeout: Option<String>,
    /// How the version before it is brought back, in up to 2000 characters. Whoever approves the candidate
    /// reads it, and yw runs none of it.
    way_back: Option<String>,
    /// Whether an approved candidate may also be published from the browser, by a checkout that listens
    /// (`yw run listen`). With `false` it is published in a terminal only. `false` when not set.
    from_browser: Option<bool>,
    /// What does not come back with the version before it.
    #[serde(default)]
    by_hand: Vec<ByHandTable>,
}

/// Files whose change an older version does not take back, such as the migrations of a database. When a
/// candidate changes one of them, whoever approves it is told so. A file holds 20 of these tables at most
/// for each candidate.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ByHandTable {
    /// Patterns for the files, from the top of the repository, like `migrations/**`. One at least.
    files: Vec<String>,
    /// What a person has to do then, in up to 2000 characters.
    what: String,
}

/// How a candidate is published.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleasePublication {
    /// The manifest of the program that publishes it.
    pub manifest: PathBuf,
    /// What the program is set to.
    pub settings: Settings,
    /// The variables of the terminal that it gets.
    pub variables: Vec<VariableName>,
    /// How long the version has to work after the request was accepted.
    pub time: Duration,
    /// How the version before it is brought back, in the project's words.
    pub way_back: Option<ProposalWords>,
    /// What does not come back with it.
    pub by_hand: Vec<DoneByHand>,
    /// Whether a checkout that listens publishes it when its member asks for that in the browser.
    pub from_browser: bool,
}

/// Work that is left to a person when a version is taken back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DoneByHand {
    /// The files whose change makes the work necessary.
    pub files: Vec<PathGlob>,
    /// The work.
    pub what: ProposalWords,
}

impl PublicationTable {
    /// How long a version has to work when the file does not say so.
    const TIME: Duration = Duration::from_secs(30 * 60);

    pub(super) fn parse(self) -> Result<ReleasePublication, CandidateFault> {
        if self.by_hand.len() > ProposedCandidate::MOST_BY_HAND {
            return Err(CandidateFault::TooMuchByHand);
        }
        let waits = self.timeout;
        let waits = waits.map(|text| time("the timeout of the publication", text));
        let way_back = self.way_back.map(|text| words("way_back", &text));
        let by_hand = self.by_hand.into_iter().map(ByHandTable::parse);
        Ok(ReleasePublication {
            manifest: self.manifest,
            settings: self.settings,
            variables: variables(self.variables)?,
            time: waits.transpose()?.unwrap_or(Self::TIME),
            way_back: way_back.transpose()?,
            by_hand: by_hand.collect::<Result<_, _>>()?,
            from_browser: self.from_browser.unwrap_or(false),
        })
    }
}

impl ByHandTable {
    fn parse(self) -> Result<DoneByHand, CandidateFault> {
        if self.files.is_empty() {
            return Err(CandidateFault::NoFiles);
        }
        let files = self.files.into_iter().map(|text| {
            PathGlob::parse(&text).map_err(|why| CandidateFault::Files { glob: text, why })
        });
        Ok(DoneByHand {
            files: files.collect::<Result<_, _>>()?,
            what: words("what", &self.what)?,
        })
    }
}

/// What `text` tells a person under the `key`.
fn words(key: &'static str, text: &str) -> Result<ProposalWords, CandidateFault> {
    ProposalWords::parse(text).map_err(|why| CandidateFault::Words { key, why })
}
