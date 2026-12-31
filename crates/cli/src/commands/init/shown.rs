//! What `yw init` found, in the form it is printed in as JSON.

use std::collections::BTreeMap;
use std::env::split_paths;
use std::path::Path;

use serde::Serialize;
use yw_discovery::{Certainty, Component, Holds, Proposal, Question, Source, Uncovered};
use yw_domain::run::commands::CommandsPart;
use yw_run_local::{Offer, Offers, Stands, program_in};

use super::super::run::Surveyed;

/// All that was found.
#[derive(Serialize)]
pub(super) struct Shown<'a> {
    pub(super) folder: String,
    pub(super) is_repository: bool,
    /// How many files the look went by.
    pub(super) files: usize,
    /// The file of the run settings, or where it would be.
    pub(super) settings: Option<String>,
    pub(super) has_settings: bool,
    pub(super) components: Vec<ShownComponent<'a>>,
    pub(super) proposals: Vec<ShownOffer<'a>>,
    /// How many proposals would be marked if a part of the settings could hold more rows.
    pub(super) without_room: usize,
    pub(super) not_named: Vec<ShownRow<'a>>,
    pub(super) questions: Vec<ShownQuestion<'a>>,
    pub(super) uncovered: Vec<ShownUncovered<'a>>,
    pub(super) not_read: NotRead<'a>,
}

/// A part of the project. Its root is empty for the top.
#[derive(Serialize)]
pub(super) struct ShownComponent<'a> {
    pub(super) root: &'a str,
    pub(super) kind: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) file: Option<&'a str>,
    #[serde(flatten)]
    pub(super) holds: ShownHolds,
    /// Whether yw knows how such a component is judged.
    pub(super) is_known: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShownHolds {
    /// Below its own.
    Packages(usize),
    Documents(usize),
}

/// A command that the project proposes, beside the row that it has or would have.
#[derive(Serialize)]
pub(super) struct ShownOffer<'a> {
    pub(super) id: &'a str,
    pub(super) root: &'a str,
    pub(super) kind: &'a str,
    /// What it does, in a word of the project; empty for what makes a tree ready.
    pub(super) name: &'a str,
    /// All that are possible, one unless it is `unclear`.
    pub(super) commands: Vec<ShownCommand<'a>>,
    /// The beginning of what the scripts behind it do.
    pub(super) runs: Vec<ShownRuns<'a>>,
    pub(super) said_by: Vec<ShownSource<'a>>,
    pub(super) certainty: ShownCertainty,
    pub(super) in_workflow: bool,
    pub(super) part: CommandsPart,
    pub(super) row: &'a str,
    pub(super) stands: ShownStands,
    /// What its row runs, once it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) now: Option<&'a str>,
    /// Whether it is taken when nothing is said about it.
    pub(super) is_marked: bool,
}

#[derive(Serialize)]
pub(super) struct ShownCommand<'a> {
    pub(super) text: &'a str,
    pub(super) program: &'a str,
    /// Whether the program is on this machine.
    pub(super) is_here: bool,
}

#[derive(Serialize)]
pub(super) struct ShownRuns<'a> {
    pub(super) text: &'a str,
    /// How many characters are left out after it.
    pub(super) more: usize,
}

#[derive(Serialize)]
pub(super) struct ShownSource<'a> {
    pub(super) file: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) line: Option<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShownCertainty {
    /// The project names the command.
    Named,
    /// Components of the kind usually have it.
    Usual,
    /// The project does not decide between several.
    Unclear,
}

/// How a proposal stands to the run settings.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum ShownStands {
    New,
    /// It was decided against.
    LeftOut,
    /// Its row runs it.
    There,
    /// Its row runs what the project said before.
    Changed,
    /// Its row runs what a person wrote.
    Yours,
}

/// A row of the run settings.
#[derive(Serialize)]
pub(super) struct ShownRow<'a> {
    pub(super) part: CommandsPart,
    pub(super) row: &'a str,
    pub(super) command: &'a str,
}

/// A component whose files contradict each other.
#[derive(Serialize)]
pub(super) struct ShownQuestion<'a> {
    pub(super) root: &'a str,
    pub(super) kind: &'a str,
    pub(super) files: &'a [String],
}

/// Files that belong to no component, by the end of their names.
#[derive(Serialize)]
pub(super) struct ShownUncovered<'a> {
    pub(super) extension: &'a str,
    pub(super) files: usize,
}

/// What the look left aside.
#[derive(Serialize)]
pub(super) struct NotRead<'a> {
    pub(super) files: Vec<NotReadFile<'a>>,
    /// How many commands of each workflow yw does not know.
    pub(super) commands: BTreeMap<&'a str, usize>,
    /// How many commands are too long, or cannot be shown as they are written.
    pub(super) unfit_commands: usize,
    /// How many packages lie in folders of others' code, samples and built files.
    pub(super) packages: usize,
    /// How many more there are than are named here.
    pub(super) components: usize,
    pub(super) proposals: usize,
    /// How many files are too many, or have names that are no text.
    pub(super) unnamed_files: usize,
    /// The folders of other repositories.
    pub(super) repositories: &'a [String],
}

#[derive(Serialize)]
pub(super) struct NotReadFile<'a> {
    pub(super) file: &'a str,
    pub(super) why: String,
}

impl<'a> Shown<'a> {
    /// What was `surveyed`, with what is offered of it; a program is looked for in the folders of `path`.
    pub(super) fn of(surveyed: &'a Surveyed, offers: &'a Offers<'_>, path: Option<&str>) -> Self {
        let look = &surveyed.look;
        let found = &look.found;
        let left = &found.not_looked_at;
        let mut looked_for = BTreeMap::new();
        let mut is_here = |program: &'a str| {
            let is_in = || program_in(split_paths(path.unwrap_or_default()), program).is_some();
            *looked_for.entry(program).or_insert_with(is_in)
        };
        let proposals = offers.all.iter().map(|one| offer(one, &mut is_here));
        let settings = surveyed.settings.as_deref().map(Path::display);
        Self {
            folder: surveyed.top.display().to_string(),
            is_repository: surveyed.settings.is_some(),
            files: look.files,
            settings: settings.map(|path| path.to_string()),
            has_settings: surveyed.file.is_some(),
            components: found.components.iter().map(component).collect(),
            proposals: proposals.collect(),
            without_room: offers.without_room,
            not_named: offers
                .not_named
                .iter()
                .map(|row| ShownRow {
                    part: row.part,
                    row: &row.row,
                    command: &row.command,
                })
                .collect(),
            questions: found.questions.iter().map(question).collect(),
            uncovered: found.uncovered.iter().map(uncovered).collect(),
            not_read: NotRead {
                files: left
                    .files
                    .iter()
                    .map(|(file, why)| NotReadFile {
                        file,
                        why: why.to_string(),
                    })
                    .collect(),
                commands: left
                    .commands
                    .iter()
                    .map(|(file, commands)| (file.as_str(), *commands))
                    .collect(),
                unfit_commands: left.unfit,
                packages: left.passed_over,
                components: left.components,
                proposals: left.proposals,
                unnamed_files: look.left_out,
                repositories: &look.repositories,
            },
        }
    }
}

fn component(component: &Component) -> ShownComponent<'_> {
    ShownComponent {
        root: &component.root,
        kind: &component.kind,
        name: component.name.as_deref(),
        file: component.file.as_deref(),
        holds: match component.holds {
            Holds::Packages(packages) => ShownHolds::Packages(packages),
            Holds::Documents(documents) => ShownHolds::Documents(documents),
        },
        is_known: component.is_known,
    }
}

fn offer<'a>(offer: &'a Offer, is_here: &mut dyn FnMut(&'a str) -> bool) -> ShownOffer<'a> {
    let Proposal {
        id,
        stage: _,
        root,
        kind,
        name,
        row: _,
        commands,
        runs,
        said_by,
        certainty,
        in_workflow,
        is_recommended: _,
    } = &offer.proposal;
    let (stands, now) = match &offer.stands {
        Stands::New => (ShownStands::New, None),
        Stands::LeftOut => (ShownStands::LeftOut, None),
        Stands::There { command } => (ShownStands::There, Some(command)),
        Stands::Changed { command } => (ShownStands::Changed, Some(command)),
        Stands::Yours { command } => (ShownStands::Yours, Some(command)),
    };
    ShownOffer {
        id,
        root,
        kind,
        name,
        commands: commands
            .iter()
            .map(|command| ShownCommand {
                text: &command.text,
                program: &command.program,
                is_here: is_here(&command.program),
            })
            .collect(),
        runs: runs
            .iter()
            .map(|runs| ShownRuns {
                text: &runs.text,
                more: runs.more,
            })
            .collect(),
        said_by: said_by.iter().map(source).collect(),
        certainty: match certainty {
            Certainty::Named => ShownCertainty::Named,
            Certainty::Usual => ShownCertainty::Usual,
            Certainty::Unclear => ShownCertainty::Unclear,
        },
        in_workflow: *in_workflow,
        part: offer.part,
        row: &offer.row,
        stands,
        now: now.map(String::as_str),
        is_marked: offer.is_marked,
    }
}

fn source(source: &Source) -> ShownSource<'_> {
    ShownSource {
        file: &source.file,
        line: source.line,
    }
}

fn question(question: &Question) -> ShownQuestion<'_> {
    ShownQuestion {
        root: &question.root,
        kind: &question.kind,
        files: &question.files,
    }
}

fn uncovered(uncovered: &Uncovered) -> ShownUncovered<'_> {
    ShownUncovered {
        extension: &uncovered.extension,
        files: uncovered.files,
    }
}
