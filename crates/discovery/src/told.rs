//! What another reader says of the project, beside what the look finds itself.

use crate::found::{Certainty, Component, Holds, Proposal, Source, Stage};
use crate::look::Project;
use crate::naming::Names;
use crate::tree::Tree;
use crate::wording::{command, is_plain_name, placed};

/// What another reader of the project says of it. It is shown with the name of the reader. A proposal of
/// it is never a first answer, whatever is said of it, and one that the look makes itself stays the look's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// What the reader is called.
    pub by: String,
    pub components: Vec<ToldComponent>,
    pub commands: Vec<ToldCommand>,
}

/// A part of the project that is built and judged by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToldComponent {
    pub root: String,
    pub kind: String,
    pub name: Option<String>,
    pub file: String,
    pub packages: usize,
    /// The ends of the names of its files.
    pub covers: Vec<String>,
}

/// A command that is proposed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToldCommand {
    pub stage: Stage,
    pub root: String,
    pub kind: String,
    pub name: String,
    /// For a shell in the folder `root`; several where the project does not decide.
    pub commands: Vec<String>,
    pub said_by: Source,
    pub certainty: Certainty,
}

/// What of the `told` is of this project and can be shown as it is.
pub(crate) struct Taken<'t> {
    components: Vec<(&'t str, &'t ToldComponent)>,
    commands: Vec<(&'t str, &'t ToldCommand)>,
    /// How many of each reader are not.
    pub(crate) unfit: Vec<(String, usize)>,
}

impl<'t> Taken<'t> {
    pub(crate) fn of(told: &'t [Told], tree: &Tree, project: &Project<'_>) -> Self {
        let is_of_it = |root: &str, kind: &str, file: &str| {
            tree.has(file)
                && tree.has_folder(root)
                && is_plain_name(kind)
                && [root, file].into_iter().all(|text| project.shows(text))
        };
        let mut taken = Self {
            components: Vec::new(),
            commands: Vec::new(),
            unfit: Vec::new(),
        };
        for reader in told {
            let before = taken.components.len() + taken.commands.len();
            let components = reader
                .components
                .iter()
                .filter(|one| is_of_it(&one.root, &one.kind, &one.file));
            let commands = reader.commands.iter().filter(|one| {
                is_of_it(&one.root, &one.kind, &one.said_by.file)
                    && (one.name.is_empty() || is_plain_name(&one.name))
                    && !one.commands.is_empty()
                    && one.commands.iter().all(|command| {
                        let command = placed(&one.root, command);
                        project.shows(&command) && command.len() <= project.bounds.command_bytes
                    })
            });
            let by = reader.by.as_str();
            taken.components.extend(components.map(|one| (by, one)));
            taken.commands.extend(commands.map(|one| (by, one)));
            let all = reader.components.len() + reader.commands.len();
            let unfit = all - (taken.components.len() + taken.commands.len() - before);
            if unfit > 0 {
                taken.unfit.push((reader.by.clone(), unfit));
            }
        }
        taken
    }

    /// Whether what is called `file` below `folder` belongs to a component.
    pub(crate) fn covers(&self, folder: &str, file: &str) -> bool {
        let file = file.to_ascii_lowercase();
        let mut there = self.components.iter().filter(|(_, one)| one.root == folder);
        there.any(|(_, one)| {
            let mut covers = one.covers.iter();
            covers.any(|end| file.ends_with(&format!(".{}", end.to_ascii_lowercase())))
        })
    }

    /// Puts its components after the `own` ones. One of those that nothing here knows more of gives way to
    /// one that is told of by the same file.
    pub(crate) fn join_components(&self, own: &mut Vec<Component>, project: &Project<'_>) {
        own.retain(|own| {
            let mut told = self.components.iter();
            own.is_known || !told.any(|(_, told)| own.file.as_ref() == Some(&told.file))
        });
        own.extend(self.components.iter().map(|(by, told)| Component {
            root: told.root.clone(),
            kind: told.kind.clone(),
            name: told.name.clone().filter(|name| project.shows(name)),
            file: Some(told.file.clone()),
            holds: Holds::Packages(told.packages),
            is_known: true,
            by: Some((*by).to_owned()),
        }));
    }

    /// Puts its proposals after the `own` ones, whose `names` are given already.
    pub(crate) fn join_proposals(
        &self,
        own: &mut Vec<Proposal>,
        names: &mut Names,
        project: &Project<'_>,
    ) {
        for (by, told) in &self.commands {
            let commands = told
                .commands
                .iter()
                .map(|text| command(placed(&told.root, text)));
            let commands: Vec<_> = commands.collect();
            if own
                .iter()
                .any(|own| own.stage == told.stage && own.commands == commands)
            {
                continue;
            }
            let (root, kind, name) = (&told.root, &told.kind, &told.name);
            own.push(Proposal {
                id: names.id(Some(by), root, kind, told.stage, name),
                row: names.row(root, kind, told.stage, name, project.bounds.name_chars),
                stage: told.stage,
                root: root.clone(),
                kind: kind.clone(),
                name: name.clone(),
                certainty: if commands.len() > 1 {
                    Certainty::Unclear
                } else {
                    told.certainty
                },
                commands,
                runs: Vec::new(),
                said_by: vec![told.said_by.clone()],
                in_workflow: false,
                is_recommended: false,
                by: Some((*by).to_owned()),
            });
        }
    }
}
