//! The look itself.

use std::cell::RefCell;

use crate::documents;
use crate::ecosystem::is_opened;
use crate::found::{Component, Found, Holds, NotLookedAt, NotRead, Question};
use crate::naming::Names;
use crate::packages::Packages;
use crate::proposals::Drafts;
use crate::told::{Taken, Told};
use crate::tree::{Tree, depth, within};
use crate::uncovered::uncovered;
use crate::workflows;

/// The most components that are shown, and the most proposals.
const MOST: usize = 200;

/// Opens the files of a project.
pub trait Files {
    /// The text of the file `name`, which is one of the names that the look was given.
    ///
    /// # Errors
    /// [`NotRead`] with the reason.
    fn read(&self, name: &str) -> Result<String, NotRead>;
}

/// What a command and the name of its row are held to.
#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    /// The longest command, in bytes.
    pub command_bytes: usize,
    /// The longest name of a row, in characters.
    pub name_chars: usize,
}

/// A project to look at.
pub struct Project<'a> {
    pub files: &'a dyn Files,
    /// Whether a person who is shown a text sees all that is in it.
    pub is_seen_whole: &'a dyn Fn(&str) -> bool,
    pub bounds: Bounds,
    /// What other readers say of it.
    pub told: &'a [Told],
}

impl Project<'_> {
    /// Whether `text` is shown as it is, on one line.
    pub(crate) fn shows(&self, text: &str) -> bool {
        !text.contains(char::is_control) && (self.is_seen_whole)(text)
    }
}

/// The files that a look opens.
pub(crate) struct Opened<'a> {
    files: &'a dyn Files,
    not_read: RefCell<Vec<(String, NotRead)>>,
}

impl Opened<'_> {
    pub(crate) fn read(&self, name: &str) -> Result<String, NotRead> {
        if !is_opened(name) {
            return Err(NotRead::Unknown);
        }
        self.files.read(name)
    }

    /// The text of the file `name`; when it is not read, the answer of the look says so.
    pub(crate) fn read_or_tell(&self, name: &str) -> Option<String> {
        self.read(name).map_err(|why| self.tell("", name, why)).ok()
    }

    /// Has the answer of the look say why the `file` in `folder` was not read.
    pub(crate) fn tell(&self, folder: &str, file: &str, why: NotRead) {
        let mut not_read = self.not_read.borrow_mut();
        let name = within(folder, file);
        if !not_read.iter().any(|(told, _)| *told == name) {
            not_read.push((name, why));
        }
    }
}

/// Looks at the project with files of these `names`, each from its top with `/` between the parts.
pub fn look(names: impl IntoIterator<Item = String>, project: &Project<'_>) -> Found {
    let tree = Tree::new(names);
    let opened = Opened {
        files: project.files,
        not_read: RefCell::default(),
    };
    let packages = Packages::of(&tree, &opened);
    let mut drafts = Drafts::of(&packages);
    let mut left = NotLookedAt {
        passed_over: packages.passed_over,
        ..NotLookedAt::default()
    };
    for name in tree.names().filter(|name| workflows::is_one(name)) {
        let steps = opened
            .read_or_tell(name)
            .map(|text| workflows::steps(name, &text, &tree));
        let steps = match steps {
            Some(Ok(steps)) => steps,
            Some(Err(why)) => {
                opened.tell("", name, why);
                continue;
            }
            None => continue,
        };
        let taken = steps
            .plain
            .iter()
            .filter(|step| drafts.hear(step, &packages, &tree, &opened));
        let others = steps.others + steps.plain.len() - taken.count();
        if others > 0 {
            left.commands.push((name.to_owned(), others));
        }
    }
    let taken = Taken::of(project.told, &tree, project);
    let mut names = Names::default();
    let (mut proposals, unfit) = drafts.proposals(&packages, project, &mut names);
    taken.join_proposals(&mut proposals, &mut names, project);
    let mut components = components(&tree, &packages, project);
    taken.join_components(&mut components, project);
    for name in workflows::UNREAD {
        if tree.has(name) {
            opened.tell("", name, NotRead::Unknown);
        }
    }
    left.files = opened.not_read.into_inner();
    left.unfit = unfit;
    left.components = components.len().saturating_sub(MOST);
    left.proposals = proposals.len().saturating_sub(MOST);
    components.truncate(MOST);
    proposals.truncate(MOST);
    left.told.clone_from(&taken.unfit);
    Found {
        questions: questions(&packages, project),
        uncovered: uncovered(&tree, &packages, &taken),
        components,
        proposals,
        not_looked_at: left,
    }
}

fn components(tree: &Tree, packages: &Packages, project: &Project<'_>) -> Vec<Component> {
    let has_packages = !packages.roots.is_empty();
    let documents =
        documents::folders(tree, has_packages, |folder| packages.is_in_a_member(folder));
    let documents = documents.into_iter().map(|(root, documents)| Component {
        root,
        kind: "documents".to_owned(),
        name: None,
        file: None,
        holds: Holds::Documents(documents),
        is_known: true,
        by: None,
    });
    let packages = packages.roots.iter().map(|root| {
        let kind = &packages.kinds[root.kind];
        let name = root
            .package
            .as_ref()
            .and_then(|package| package.name.clone());
        Component {
            root: root.folder.clone(),
            kind: kind.kind().to_owned(),
            name: name.filter(|name| project.shows(name)),
            file: Some(within(&root.folder, &root.manifest)),
            holds: Holds::Packages(root.packages),
            is_known: !kind.opens().is_empty(),
            by: None,
        }
    });
    let mut components: Vec<_> = packages.chain(documents).collect();
    components.retain(|component| project.shows(&component.root));
    components.sort_by_key(|component| (depth(&component.root), component.root.clone()));
    components
}

fn questions(packages: &Packages, project: &Project<'_>) -> Vec<Question> {
    let roots = packages
        .roots
        .iter()
        .filter(|root| project.shows(&root.folder));
    let questions = roots.filter_map(|root| {
        let files = &root.package.as_ref()?.contradicting;
        (!files.is_empty()).then(|| Question {
            root: root.folder.clone(),
            kind: packages.kinds[root.kind].kind().to_owned(),
            files: files.clone(),
        })
    });
    questions.collect()
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
