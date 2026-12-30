//! What the graph of a checkout answers, as lines for a person or an agent.
//!
//! Names, paths and texts were written by whoever wrote the code, so each of them is made safe here
//! before it stands among the others.

mod answers;
mod changes;
mod state;

use yw_code_model::answer::Address;
use yw_code_model::gaps::Gap;
use yw_code_model::names::RelativePath;
use yw_code_model::place::Site;
use yw_code_model::snapshot::{Layer, Revision};
use yw_secret::model::shown;

pub(super) use answers::{exploration, types};
pub(super) use changes::impact;
pub(super) use state::{anchors, artifact, census, files, observed, status, synchronised};

/// A text of parts, each below its heading and apart from the next by an empty line.
struct Parts(String);

impl Parts {
    /// Begins with lines that need no heading.
    fn new(head: String) -> Self {
        Self(head)
    }

    /// Adds a part. One without lines is left out.
    fn add(&mut self, heading: &str, lines: impl IntoIterator<Item = String>) {
        let mut lines = lines.into_iter().peekable();
        if lines.peek().is_none() {
            return;
        }
        self.0.push_str("\n\n");
        self.0.push_str(heading);
        for line in lines {
            self.0.push_str("\n  ");
            self.0.push_str(&line);
        }
    }

    /// Adds a sentence that stands by itself.
    fn say(&mut self, sentence: &str) {
        self.0.push_str("\n\n");
        self.0.push_str(sentence);
    }

    fn end(self) -> String {
        self.0
    }
}

/// Which files are meant.
fn view(layer: Layer, revision: &Revision) -> String {
    match layer {
        Layer::Revision => format!("The commit {revision}"),
        Layer::Staged => format!("The staging area over {revision}"),
        Layer::Working => format!("The working tree over {revision}"),
        Layer::Published { .. } => format!("What was published of {revision}"),
        Layer::Other => format!("Files over {revision}"),
    }
}

/// So many things of one kind, whose plural ends in `s`.
fn count(number: u64, thing: &str) -> String {
    let ending = if number == 1 { "" } else { "s" };
    format!("{number} {thing}{ending}")
}

fn at(path: &RelativePath, site: Site) -> String {
    let place = site.place;
    format!("{}:{}:{}", shown(path.as_str()), place.line, place.column)
}

fn definition(address: &Address) -> String {
    let name = shown(&address.qualified);
    format!("{name}  {}", at(&address.path, address.site))
}

fn gap(gap: &Gap) -> String {
    let mut told = gap.reason.words().to_owned();
    if let Some(detail) = &gap.detail {
        told = format!("{told} ({})", shown(detail));
    }
    match (&gap.path, gap.site) {
        (Some(path), Some(site)) => format!("{told}  {}", at(path, site)),
        (Some(path), None) => format!("{told}  {}", shown(path.as_str())),
        (None, _) => told,
    }
}
