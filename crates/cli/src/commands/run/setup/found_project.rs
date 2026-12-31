//! What was surveyed of a project, as a person is told it.

use std::collections::BTreeMap;
use std::env::split_paths;

use yw_discovery::{Certainty, Component, Holds, NotLookedAt, Proposal, Source};
use yw_domain::run::machine_project::{
    ComponentHolds, FoundProject, LeftAside, ProjectCommand, ProjectComponent, ProjectQuestion,
    ProjectSource, ProposalCertainty, ProposalStands, ProposedCommand, RowNotNamed,
    ScriptBeginning, UncoveredFiles, UnreadFile,
};
use yw_run_local::{Offer, Offers, ProjectLook, Stands, program_in};

use super::first::Surveyed;

impl Surveyed {
    /// All of it, with what is offered of it; a program is looked for in the folders of `path`.
    pub(in crate::commands) fn found(
        &self,
        offers: &Offers<'_>,
        path: Option<&str>,
    ) -> FoundProject {
        let found = &self.look.found;
        let mut looked_for = BTreeMap::new();
        let mut is_here = |program: &str| {
            let is_in = || program_in(split_paths(path.unwrap_or_default()), program).is_some();
            *looked_for.entry(program.to_owned()).or_insert_with(is_in)
        };
        let proposals = offers.all.iter().map(|one| proposed(one, &mut is_here));
        let proposals = proposals.collect();
        let not_named = offers.not_named.iter().map(|row| RowNotNamed {
            part: row.part,
            row: row.row.clone(),
            command: row.command.clone(),
        });
        let questions = found.questions.iter().map(|question| ProjectQuestion {
            root: question.root.clone(),
            kind: question.kind.clone(),
            files: question.files.clone(),
        });
        let uncovered = found.uncovered.iter().map(|uncovered| UncoveredFiles {
            extension: uncovered.extension.clone(),
            files: uncovered.files,
        });
        FoundProject {
            folder: self.top.display().to_string(),
            files: self.look.files,
            has_settings: self.file.is_some(),
            components: found.components.iter().map(component).collect(),
            proposals,
            without_room: offers.without_room,
            not_named: not_named.collect(),
            questions: questions.collect(),
            uncovered: uncovered.collect(),
            not_read: left_aside(&self.look, &found.not_looked_at),
        }
    }
}

fn left_aside(look: &ProjectLook, left: &NotLookedAt) -> LeftAside {
    let files = left.files.iter().map(|(file, why)| UnreadFile {
        file: file.clone(),
        why: why.to_string(),
    });
    LeftAside {
        files: files.collect(),
        commands: left.commands.iter().cloned().collect(),
        unfit_commands: left.unfit,
        packages: left.passed_over,
        components: left.components,
        proposals: left.proposals,
        unnamed_files: look.left_out,
        repositories: look.repositories.clone(),
    }
}

fn component(component: &Component) -> ProjectComponent {
    ProjectComponent {
        root: component.root.clone(),
        kind: component.kind.clone(),
        name: component.name.clone(),
        file: component.file.clone(),
        holds: match component.holds {
            Holds::Packages(packages) => ComponentHolds::Packages(packages),
            Holds::Documents(documents) => ComponentHolds::Documents(documents),
        },
        is_known: component.is_known,
        by: component.by.clone(),
    }
}

fn proposed(offer: &Offer, is_here: &mut dyn FnMut(&str) -> bool) -> ProposedCommand {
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
        by,
    } = &offer.proposal;
    let (stands, now) = match &offer.stands {
        Stands::New => (ProposalStands::New, None),
        Stands::LeftOut => (ProposalStands::LeftOut, None),
        Stands::There { command } => (ProposalStands::There, Some(command)),
        Stands::Changed { command } => (ProposalStands::Changed, Some(command)),
        Stands::Yours { command } => (ProposalStands::Yours, Some(command)),
    };
    let commands = commands.iter().map(|command| ProjectCommand {
        text: command.text.clone(),
        program: command.program.clone(),
        is_here: command.program.as_deref().map(&mut *is_here),
    });
    let runs = runs.iter().map(|runs| ScriptBeginning {
        text: runs.text.clone(),
        more: runs.more,
    });
    ProposedCommand {
        id: id.clone(),
        root: root.clone(),
        kind: kind.clone(),
        name: name.clone(),
        commands: commands.collect(),
        runs: runs.collect(),
        said_by: said_by.iter().map(source).collect(),
        certainty: match certainty {
            Certainty::Named => ProposalCertainty::Named,
            Certainty::Usual => ProposalCertainty::Usual,
            Certainty::Unclear => ProposalCertainty::Unclear,
        },
        in_workflow: *in_workflow,
        part: offer.part,
        row: offer.row.clone(),
        stands,
        now: now.cloned(),
        is_marked: offer.is_marked,
        by: by.clone(),
    }
}

fn source(source: &Source) -> ProjectSource {
    ProjectSource {
        file: source.file.clone(),
        line: source.line,
    }
}
