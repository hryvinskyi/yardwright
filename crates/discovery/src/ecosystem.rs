//! The kinds of components. Each is one entry of [`all`].

mod by_name;
mod cargo;
mod composer;
mod npm;

use crate::check_words::Judges;
use crate::found::{Certainty, NotRead, Source, Stage};
use crate::look::Opened;
use crate::tree::{Tree, parted, within};
use crate::workflows;

/// A kind of component.
pub(crate) trait Ecosystem {
    fn kind(&self) -> &'static str;

    /// What the files are called that tell of a package, the one that counts first. A `*` stands before the
    /// end of a name.
    fn manifests(&self) -> &'static [&'static str];

    /// What the files are called that it reads.
    fn opens(&self) -> &'static [&'static str];

    /// The ends of the names of the files that such a component is made of.
    fn covers(&self) -> &'static [&'static str];

    /// What a manifest says.
    fn package(&self, at: &Place<'_>) -> Result<Package, NotRead>;

    /// What a command of a workflow is to such components.
    fn meant<'a>(&self, words: &[&'a str]) -> Option<Meant<'a>>;
}

/// Every kind that is known, in the order they are shown in.
pub(crate) fn all() -> Vec<Box<dyn Ecosystem>> {
    let mut all: Vec<Box<dyn Ecosystem>> = vec![
        Box::new(cargo::Cargo),
        Box::new(composer::Composer),
        Box::new(npm::Npm),
    ];
    for kind in by_name::KINDS {
        all.push(Box::new(kind));
    }
    all
}

/// Whether a look opens a file of this `name`. No other file is ever asked for.
pub(crate) fn is_opened(name: &str) -> bool {
    let (_, file) = parted(name);
    workflows::is_one(name) || all().iter().any(|kind| kind.opens().contains(&file))
}

/// Where a manifest lies.
pub(crate) struct Place<'a> {
    pub(crate) folder: &'a str,
    /// What the manifest is called there.
    pub(crate) manifest: &'a str,
    pub(crate) tree: &'a Tree,
    pub(crate) opened: &'a Opened<'a>,
    /// What workflows start for the package, as far as that can decide something.
    pub(crate) used: &'a [Used],
}

/// A program that a workflow starts for a package.
pub(crate) struct Used {
    pub(crate) program: String,
    /// The script that it runs; none when it makes the package ready.
    pub(crate) script: Option<String>,
}

impl Place<'_> {
    /// Whether there is a file `name` beside the manifest.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.tree.has(&within(self.folder, name))
    }

    /// The text of the manifest.
    pub(crate) fn text(&self) -> Result<String, NotRead> {
        self.opened.read(&within(self.folder, self.manifest))
    }

    /// The text of the file `name` beside the manifest.
    pub(crate) fn beside(&self, name: &str) -> Option<String> {
        self.has(name)
            .then(|| self.opened.read_or_tell(&within(self.folder, name)))
            .flatten()
    }

    /// Has the answer of the look say why the file `name` beside the manifest was not read.
    pub(crate) fn tell(&self, name: &str, why: NotRead) {
        self.opened.tell(self.folder, name, why);
    }

    /// The file `name` beside the manifest as what says something.
    pub(crate) fn source(&self, name: &str, line: Option<usize>) -> Source {
        Source {
            file: within(self.folder, name),
            line,
        }
    }
}

/// What a manifest says of its package.
#[derive(Default)]
pub(crate) struct Package {
    pub(crate) name: Option<String>,
    /// Patterns of the folders below it whose packages belong to it.
    pub(crate) members: Vec<String>,
    /// Patterns of those that do not, though a pattern above has them.
    pub(crate) strangers: Vec<String>,
    /// What stands before the name of a script to run it; several where the project does not decide.
    pub(crate) runners: Vec<String>,
    /// Whether nothing says which program is its own, so that it has the usual one.
    pub(crate) is_undecided: bool,
    pub(crate) scripts: Vec<Script>,
    /// What can be run beside the scripts.
    pub(crate) offers: Vec<Offer>,
    /// The files beside the manifest that contradict each other.
    pub(crate) contradicting: Vec<String>,
}

/// A command that the project gave a name.
pub(crate) struct Script {
    pub(crate) name: String,
    /// What it does, with what comes before and after it.
    pub(crate) does: Vec<String>,
    pub(crate) said_by: Source,
}

/// A command for a package.
#[derive(Clone)]
pub(crate) struct Offer {
    pub(crate) stage: Stage,
    /// What it does in a word; empty for what makes a package ready.
    pub(crate) name: String,
    /// The command from the folder of the package; several where the project does not decide.
    pub(crate) commands: Vec<String>,
    pub(crate) does: Vec<String>,
    pub(crate) said_by: Vec<Source>,
    pub(crate) certainty: Certainty,
    pub(crate) judges: Judges,
}

/// What a command of a workflow is.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Meant<'a> {
    /// It makes the package in `folder` ready.
    Ready { folder: &'a str },
    /// It runs a script of the package in `folder`.
    Script {
        folder: &'a str,
        name: &'a str,
        /// What the script is given.
        rest: Vec<&'a str>,
    },
    /// It judges the package in `folder` by a program that knows how.
    Judged { folder: &'a str, name: &'a str },
}

impl<'a> Meant<'a> {
    /// The folder of the package, from where the command is run.
    pub(crate) fn folder(&self) -> &'a str {
        match self {
            Self::Ready { folder } | Self::Script { folder, .. } | Self::Judged { folder, .. } => {
                folder
            }
        }
    }
}
