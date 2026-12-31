//! The commands that are proposed: what manifests offer, joined with what workflows run.

use std::collections::{BTreeMap, BTreeSet};

use crate::check_words::{Judges, judges};
use crate::ecosystem::{Meant, Offer, Package, Script};
use crate::found::{Certainty, Command, Proposal, Source, Stage};
use crate::look::{Opened, Project};
use crate::naming::{free_name, row_of};
use crate::packages::Packages;
use crate::tree::{Tree, depth, led_to};
use crate::wording::{beginning, is_plain_name, quoted};
use crate::workflows::Step;

/// Which command something is about: that of a package, by what it does.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct About {
    root: String,
    kind: usize,
    stage: Stage,
    name: String,
}

struct Draft {
    about: About,
    /// From the top of the project; several where the project does not decide.
    commands: Vec<String>,
    does: Vec<String>,
    said_by: Vec<Source>,
    certainty: Certainty,
    judges: Judges,
    in_workflow: bool,
}

impl Draft {
    fn new(root: &str, kind: usize, offer: &Offer) -> Self {
        let commands = offer.commands.iter().map(|command| placed(root, command));
        Self {
            about: About {
                root: root.to_owned(),
                kind,
                stage: offer.stage,
                name: offer.name.clone(),
            },
            commands: commands.collect(),
            does: offer.does.clone(),
            said_by: offer.said_by.clone(),
            certainty: if offer.commands.len() > 1 {
                Certainty::Unclear
            } else {
                offer.certainty
            },
            judges: offer.judges,
            in_workflow: false,
        }
    }

    /// A workflow runs it as well.
    fn is_run(&mut self, said_by: &Source) {
        self.in_workflow = true;
        if self.certainty == Certainty::Usual {
            self.certainty = Certainty::Named;
        }
        if !self.said_by.contains(said_by) {
            self.said_by.push(said_by.clone());
        }
    }

    /// Whether all of it can be shown to a person and written as it was shown.
    fn is_fit(&self, project: &Project<'_>) -> bool {
        let About { root, name, .. } = &self.about;
        let commands = self.commands.iter();
        let mut texts = commands
            .clone()
            .chain(&self.does)
            .chain(self.said_by.iter().map(|source| &source.file))
            .chain([root]);
        texts.all(|text| project.shows(text))
            && !root.starts_with('-')
            && (name.is_empty() || is_plain_name(name))
            && commands
                .map(String::len)
                .all(|bytes| bytes <= project.bounds.command_bytes)
    }
}

/// `command` of the package in the folder `root` as one from the top.
fn placed(root: &str, command: &str) -> String {
    if root.is_empty() {
        return command.to_owned();
    }
    format!("cd {} && {command}", quoted(root))
}

/// The script as something to run, with the words `rest` after it.
fn offer_of(package: &Package, script: &Script, rest: &[&str]) -> Offer {
    let commands = package.runners.iter().map(|runner| {
        let mut command = format!("{runner} {}", script.name);
        for word in rest {
            command.push(' ');
            command.push_str(word);
        }
        command
    });
    Offer {
        stage: Stage::Check,
        name: script.name.clone(),
        commands: commands.collect(),
        does: script.does.clone(),
        said_by: vec![script.said_by.clone()],
        certainty: Certainty::Named,
        judges: judges(&script.name),
    }
}

/// What may be proposed so far.
pub(crate) struct Drafts(Vec<Draft>);

impl Drafts {
    /// What the packages that belong to no other offer.
    pub(crate) fn of(packages: &Packages) -> Self {
        let mut drafts = Vec::new();
        for root in &packages.roots {
            let Some(package) = &root.package else {
                continue;
            };
            let offers = package.offers.iter().cloned();
            let scripts = package
                .scripts
                .iter()
                .filter(|script| matches!(judges(&script.name), Judges::Surely | Judges::Perhaps));
            let scripts = scripts.map(|script| offer_of(package, script, &[]));
            drafts.extend(
                offers
                    .chain(scripts)
                    .map(|offer| Draft::new(&root.folder, root.kind, &offer)),
            );
        }
        Self(drafts)
    }

    /// Takes a command of a workflow; `false` when it is not known what it is.
    pub(crate) fn hear(
        &mut self,
        step: &Step,
        packages: &Packages,
        tree: &Tree,
        opened: &Opened<'_>,
    ) -> bool {
        let words: Vec<&str> = step.words.iter().map(String::as_str).collect();
        let kinds = packages.kinds.iter().enumerate();
        let mut meant = kinds.filter_map(|(kind, known)| Some((kind, known.meant(&words)?)));
        meant.next().is_some_and(|(kind, meant)| {
            self.take(step, kind, &meant, packages, tree, opened)
                .is_some()
        })
    }

    fn take(
        &mut self,
        step: &Step,
        kind: usize,
        meant: &Meant<'_>,
        packages: &Packages,
        tree: &Tree,
        opened: &Opened<'_>,
    ) -> Option<()> {
        let folder = match meant {
            Meant::Ready { folder }
            | Meant::Script { folder, .. }
            | Meant::Judged { folder, .. } => led_to(&step.folder, folder)?,
        };
        let own = packages
            .roots
            .iter()
            .find(|root| root.kind == kind && root.folder == folder);
        let member;
        let package = match own {
            Some(root) => root.package.as_ref()?,
            None => {
                member = packages.member(kind, &folder, tree, opened)?;
                &member
            }
        };
        let offer = match meant {
            Meant::Ready { .. } => {
                let ready = package
                    .offers
                    .iter()
                    .find(|offer| offer.stage == Stage::Prepare);
                // A package that needs nothing is ready.
                let Some(ready) = ready else {
                    return Some(());
                };
                ready.clone()
            }
            Meant::Script { name, rest, .. } => {
                let script = package.scripts.iter().find(|script| script.name == *name)?;
                let program = step.words.first()?;
                let is_run_so = |runner: &String| runner.split(' ').next() == Some(program);
                let is_one = judges(name) != Judges::Never
                    // What stands after the name means something else to another program.
                    && (rest.is_empty() || package.runners.iter().all(is_run_so));
                is_one.then(|| offer_of(package, script, rest))?
            }
            Meant::Judged { name, .. } => {
                self.judged(step, kind, &folder, name);
                return Some(());
            }
        };
        let draft = Draft::new(&folder, kind, &offer);
        self.run(draft, &step.said_by);
        Some(())
    }

    /// Takes a command that a workflow runs by a program which judges the package in `folder`.
    fn judged(&mut self, step: &Step, kind: usize, folder: &str, name: &str) {
        let draft = Draft {
            about: About {
                root: folder.to_owned(),
                kind,
                stage: Stage::Check,
                name: name.to_owned(),
            },
            commands: vec![placed(&step.folder, &step.words.join(" "))],
            does: Vec::new(),
            said_by: Vec::new(),
            certainty: Certainty::Named,
            judges: Judges::Surely,
            in_workflow: true,
        };
        // The project's own way counts, not the usual one.
        self.0.retain(|other| {
            other.about != draft.about
                || other.certainty != Certainty::Usual
                || other.commands == draft.commands
        });
        self.run(draft, &step.said_by);
    }

    fn run(&mut self, draft: Draft, said_by: &Source) {
        let is_same =
            |other: &&mut Draft| other.about == draft.about && other.commands == draft.commands;
        match self.0.iter_mut().find(is_same) {
            Some(same) => same.is_run(said_by),
            None => {
                let mut draft = draft;
                draft.is_run(said_by);
                self.0.push(draft);
            }
        }
    }

    /// What is proposed, and how many are not because they could not be shown as they are.
    pub(crate) fn proposals(
        self,
        packages: &Packages,
        project: &Project<'_>,
    ) -> (Vec<Proposal>, usize) {
        let all = self.0.len();
        let mut drafts: Vec<Draft> = self
            .0
            .into_iter()
            .filter(|draft| draft.is_fit(project))
            .collect();
        let unfit = all - drafts.len();
        drafts.sort_by_key(|draft| {
            let About {
                root, kind, stage, ..
            } = &draft.about;
            (depth(root), root.clone(), *kind, *stage)
        });
        let first = first_answers(&drafts);
        let mut names = Names::default();
        let proposals = drafts.into_iter().enumerate().map(|(at, draft)| {
            let About {
                root,
                kind,
                stage,
                name,
            } = draft.about;
            let kind = packages.kinds[kind].kind().to_owned();
            Proposal {
                id: names.id(&root, &kind, stage, &name),
                row: names.row(&root, &kind, stage, &name, project.bounds.name_chars),
                stage,
                root,
                kind,
                name,
                commands: draft.commands.into_iter().map(command).collect(),
                runs: draft.does.iter().map(|does| beginning(does)).collect(),
                said_by: draft.said_by,
                certainty: draft.certainty,
                in_workflow: draft.in_workflow,
                is_recommended: first.contains(&at),
            }
        });
        (proposals.collect(), unfit)
    }
}

fn command(text: String) -> Command {
    let own = text.split_once(" && ").map_or(&*text, |(_, own)| own);
    Command {
        program: own.split(' ').next().unwrap_or(own).to_owned(),
        text,
    }
}

/// The places of the drafts that are good first answers: of several that do the same for a package one, and
/// first that which a workflow runs.
fn first_answers(drafts: &[Draft]) -> BTreeSet<usize> {
    let mut first: BTreeMap<&About, usize> = BTreeMap::new();
    for (at, draft) in drafts.iter().enumerate() {
        let is_shown_whole = draft.does.iter().all(|does| beginning(does).more == 0);
        let is_a_check = match draft.judges {
            Judges::Surely => true,
            Judges::Perhaps => draft.in_workflow,
            Judges::Unknown | Judges::Never => false,
        };
        if draft.certainty == Certainty::Unclear || !is_shown_whole || !is_a_check {
            continue;
        }
        let before = first.entry(&draft.about).or_insert(at);
        if draft.in_workflow && !drafts[*before].in_workflow {
            *before = at;
        }
    }
    first.into_values().collect()
}

/// The names that were given already.
#[derive(Default)]
struct Names {
    ids: BTreeSet<String>,
    rows: BTreeSet<(Stage, String)>,
}

impl Names {
    fn id(&mut self, root: &str, kind: &str, stage: Stage, name: &str) -> String {
        let stage = match stage {
            Stage::Prepare => "prepare",
            Stage::Check => "check",
        };
        let root = if root.is_empty() { "." } else { root };
        let mut plain = format!("{stage}:{root}:{kind}");
        if !name.is_empty() {
            plain.push(':');
            plain.push_str(name);
        }
        let numbered = (2_u64..).map(|number| format!("{plain}-{number}"));
        let mut ids = std::iter::once(plain.clone()).chain(numbered);
        let id = ids.find(|id| !self.ids.contains(id)).unwrap_or_default();
        self.ids.insert(id.clone());
        id
    }

    fn row(&mut self, root: &str, kind: &str, stage: Stage, name: &str, longest: usize) -> String {
        let is_taken = |row: &str| self.rows.contains(&(stage, row.to_owned()));
        let row = free_name(&row_of(root, name, kind), kind, longest, is_taken);
        self.rows.insert((stage, row.clone()));
        row
    }
}
