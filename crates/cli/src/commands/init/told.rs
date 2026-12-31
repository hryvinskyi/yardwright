//! What `yw init` found, in words.

use yw_domain::run::commands::CommandsPart;
use yw_domain::run::machine_project::{
    ComponentHolds, ProjectCommand, ProjectComponent, ProjectSource, ProposalCertainty,
    ProposalStands, ProposedCommand,
};
use yw_domain::run::story::plain_line;

use super::shown::{Shown, ShownReader};

/// How many lines of a list that a person can do nothing about are written.
const MOST_LINES: usize = 12;

/// The parts that a proposal can be for, with what stands above their proposals.
const PARTS: [(CommandsPart, &str); 3] = [
    (CommandsPart::Prepare, "To make a tree ready for work:"),
    (CommandsPart::Checks, "To judge the work:"),
    (CommandsPart::BeforePush, "Before the work is pushed:"),
];

impl Shown<'_> {
    /// The text; what is settled already is counted, and named only when `all` is asked for.
    pub(super) fn text(&self, all: bool) -> String {
        let mut blocks = vec![self.where_it_looked(), self.asked(), self.consists_of()];
        let is_shown = |offer: &&ProposedCommand| match offer.stands {
            ProposalStands::New | ProposalStands::Changed | ProposalStands::Yours => true,
            ProposalStands::LeftOut | ProposalStands::There => all,
        };
        for (part, heading) in PARTS {
            let offers = self
                .project
                .proposals
                .iter()
                .filter(|offer| offer.part == part);
            let offers: Vec<String> = offers.filter(is_shown).map(told).collect();
            blocks.push(under(heading, &offers));
        }
        blocks.push(self.legend());
        if !all {
            blocks.push(self.settled());
        }
        blocks.push(self.not_named());
        blocks.push(self.to_decide());
        blocks.push(self.left_aside());
        blocks.push(self.ending());
        blocks.retain(|block| !block.is_empty());
        blocks.join("\n\n")
    }

    fn where_it_looked(&self) -> String {
        let files = counted(self.project.files, "file");
        let looked = format!(
            "yw looked at {files} in {}.",
            plain_line(&self.project.folder)
        );
        if self.is_repository {
            looked
        } else {
            format!(
                "{looked} It is no git repository: hidden folders and those of dependencies are left out."
            )
        }
    }

    fn asked(&self) -> String {
        let readers: Vec<String> = self.extensions.iter().map(reader).collect();
        under("Asked about it too:", &readers)
    }

    fn consists_of(&self) -> String {
        if self.project.components.is_empty() {
            return "Nothing in it is of a kind that yw knows.".to_owned();
        }
        let lines: Vec<String> = self.project.components.iter().map(component).collect();
        under("It consists of:", &lines)
    }

    /// What the marks before the proposals say.
    fn legend(&self) -> String {
        let is_new = |offer: &ProposedCommand| offer.stands == ProposalStands::New;
        let marked = self
            .project
            .proposals
            .iter()
            .filter(|offer| offer.is_marked);
        if marked.count() == 0 && !self.project.proposals.iter().any(is_new) {
            return String::new();
        }
        let mut legend = "\
[x]: yw init takes it, unless you say --leave <id>.
[ ]: --take <id> takes it too.
[?]: --set <id>='<command>' says which one is right. It changes the command of any other too."
            .to_owned();
        if self.project.without_room > 0 {
            let more = counted(self.project.without_room, "more command");
            legend.push_str(&format!(
                "\nThere would be {more} with [x], but a part of the run settings holds no more rows."
            ));
        }
        legend
    }

    /// How many proposals there is nothing to decide about.
    fn settled(&self) -> String {
        let with = |stands: ProposalStands| {
            let offers = self.project.proposals.iter();
            offers.filter(|offer| offer.stands == stands).count()
        };
        let there = with(ProposalStands::There);
        let left_out = with(ProposalStands::LeftOut);
        let mut said = Vec::new();
        if there > 0 {
            let commands = counted(there, "command");
            said.push(format!(
                "{commands} of the project stand in the run settings already"
            ));
        }
        if left_out > 0 {
            said.push(format!(
                "{} left out before",
                counted_was(left_out, "command")
            ));
        }
        if said.is_empty() {
            return String::new();
        }
        format!("{}. --all names them.", said.join(", and "))
    }

    fn not_named(&self) -> String {
        let rows = self.project.not_named.iter().map(|row| {
            let part = row.part.as_str();
            let (name, command) = (plain_line(&row.row), plain_line(&row.command));
            format!("  {part}, {name}: {command}")
        });
        let rows: Vec<String> = rows.collect();
        under(
            "In the run settings, though the project does not name it any more:",
            &rows,
        )
    }

    fn to_decide(&self) -> String {
        let questions = self.project.questions.iter().map(|question| {
            let files: Vec<String> = question.files.iter().map(|file| plain_line(file)).collect();
            let (root, kind) = (place(&question.root), plain_line(&question.kind));
            format!(
                "  {root} ({kind}): {} contradict each other",
                files.join(", ")
            )
        });
        let questions: Vec<String> = questions.collect();
        under("Left open by the project:", &questions)
    }

    fn left_aside(&self) -> String {
        let left = &self.project.not_read;
        let mut lines: Vec<String> = left
            .files
            .iter()
            .map(|file| format!("  {}: {}", plain_line(&file.file), plain_line(&file.why)))
            .collect();
        shorten(&mut lines, "files");
        let workflows = left.commands.iter().map(|(file, commands)| {
            let commands = counted(*commands, "command");
            format!("  {commands} in {} that yw does not know", plain_line(file))
        });
        let mut workflows: Vec<String> = workflows.collect();
        shorten(&mut workflows, "workflows");
        lines.append(&mut workflows);
        let mut uncovered: Vec<String> = self
            .project
            .uncovered
            .iter()
            .map(|uncovered| {
                let files = counted(uncovered.files, "file");
                let extension = plain_line(&uncovered.extension);
                format!("  {files} *.{extension}, of no component that yw knows")
            })
            .collect();
        shorten(&mut uncovered, "kinds of files");
        lines.append(&mut uncovered);
        let repositories = left.repositories.iter();
        let mut repositories: Vec<String> = repositories
            .map(|folder| format!("  {}: another repository", plain_line(folder)))
            .collect();
        shorten(&mut repositories, "repositories");
        lines.append(&mut repositories);
        let counts = [
            (
                left.unfit_commands,
                "command",
                "too long, or not shown as it is written",
            ),
            (
                left.packages,
                "package",
                "in folders of others' code, samples and built files",
            ),
            (left.components, "more component", "too many to name"),
            (left.proposals, "more command", "too many to name"),
            (
                left.unnamed_files,
                "file",
                "too many, or with a name that is no text",
            ),
        ];
        for (count, noun, why) in counts {
            if count > 0 {
                lines.push(format!("  {}: {why}", counted(count, noun)));
            }
        }
        under("Left aside:", &lines)
    }

    fn ending(&self) -> String {
        let is_check = |offer: &ProposedCommand| offer.part == CommandsPart::Checks;
        let mut said = Vec::new();
        if !self.project.proposals.iter().any(is_check) {
            said.push(
                "Nothing in the project says how the work is judged. Name a check of your own: \
                 --check tests='<command>'."
                    .to_owned(),
            );
        }
        if let Some(settings) = &self.settings {
            let settings = plain_line(settings);
            said.push(if self.project.has_settings {
                format!("The run settings are {settings}.")
            } else {
                format!("There are no run settings yet; they would be {settings}.")
            });
        }
        said.join(" ")
    }
}

/// The `lines` under their `heading`; nothing when there are none.
fn under(heading: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    format!("{heading}\n{}", lines.join("\n"))
}

/// Leaves the first of the `lines`, and says how many of their `kind` follow.
fn shorten(lines: &mut Vec<String>, kind: &str) {
    if let Some(more) = lines.len().checked_sub(MOST_LINES).filter(|more| *more > 0) {
        lines.truncate(MOST_LINES);
        lines.push(format!("  and {more} more {kind}, which --json names"));
    }
}

/// So many things of a name whose plural ends with an s.
fn counted(count: usize, noun: &str) -> String {
    let ending = if count == 1 { "" } else { "s" };
    format!("{count} {noun}{ending}")
}

fn counted_was(count: usize, noun: &str) -> String {
    let was = if count == 1 { "was" } else { "were" };
    format!("{} {was}", counted(count, noun))
}

/// A folder from the top of the project.
fn place(root: &str) -> String {
    if root.is_empty() {
        "the top".to_owned()
    } else {
        plain_line(root)
    }
}

fn reader(reader: &ShownReader<'_>) -> String {
    let who = format!("  {} {}", reader.id, plain_line(reader.version));
    if let Some(why) = reader.why {
        return format!("{who} told nothing: {}", plain_line(why));
    }
    let components = counted(reader.components, "component");
    let commands = counted(reader.commands, "command");
    let mut said = format!("{who} told of {components} and {commands}");
    if reader.left_out > 0 {
        said.push_str(&format!(
            "; {} of them left out, as the files are not there or the text cannot be shown",
            reader.left_out
        ));
    }
    said
}

fn component(component: &ProjectComponent) -> String {
    let mut said = format!(
        "  {}: {}",
        place(&component.root),
        plain_line(&component.kind)
    );
    match (component.holds, &component.file) {
        (ComponentHolds::Documents(documents), _) => {
            said.push_str(&format!(", {}", counted(documents, "file")));
        }
        (ComponentHolds::Packages(packages), file) => {
            if let Some(file) = file {
                said.push_str(&format!(", {}", plain_line(file)));
            }
            if packages > 0 {
                said.push_str(&format!(", with {} below", counted(packages, "package")));
            }
        }
    }
    if !component.is_known {
        said.push_str("; yw does not know how it is judged");
    }
    if let Some(by) = &component.by {
        said.push_str(&format!("; told by {by}"));
    }
    said
}

/// A proposal, first the commands and then what is to be known of them.
fn told(offer: &ProposedCommand) -> String {
    let mark = match (offer.is_marked, offer.certainty, offer.stands) {
        (true, _, _) => "[x]",
        (false, ProposalCertainty::Unclear, ProposalStands::New) => "[?]",
        (false, _, _) => "[ ]",
    };
    let commands = offer
        .commands
        .iter()
        .map(|command| plain_line(&command.text));
    let commands: Vec<String> = commands.collect();
    let mut lines = vec![format!("  {mark} {}", commands.join("\n      or "))];
    let mut say = |line: String| lines.push(format!("        {line}"));
    match (offer.stands, &offer.now) {
        (ProposalStands::Changed, Some(now)) => {
            say(format!("in place of: {}", plain_line(now)));
        }
        (ProposalStands::Yours, Some(now)) => {
            say(format!("yours stays: {}", plain_line(now)));
        }
        (ProposalStands::There, _) => say("is there already".to_owned()),
        (ProposalStands::LeftOut, _) => say("you left it out before".to_owned()),
        (ProposalStands::New | ProposalStands::Changed | ProposalStands::Yours, _) => {}
    }
    let said_by: Vec<String> = offer.said_by.iter().map(source).collect();
    let said_by = said_by.join(", ");
    let told_by = offer.by.as_ref().map(|by| format!("told by {by}, "));
    let told_by = told_by.unwrap_or_default();
    say(match offer.certainty {
        ProposalCertainty::Named | ProposalCertainty::Unclear => format!("{told_by}{said_by}"),
        ProposalCertainty::Usual => {
            format!("{told_by}usual for {}: {said_by}", plain_line(&offer.kind))
        }
    });
    for runs in &offer.runs {
        let more = match runs.more {
            0 => String::new(),
            more => format!(" … and {} more", counted(more, "character")),
        };
        say(format!("runs: {}{more}", plain_line(&runs.text)));
    }
    let mut missing: Vec<&str> = Vec::new();
    let gone = |command: &&ProjectCommand| command.is_here == Some(false);
    for program in offer
        .commands
        .iter()
        .filter(gone)
        .filter_map(|one| one.program.as_deref())
    {
        if !missing.contains(&program) {
            missing.push(program);
        }
    }
    for program in missing {
        say(format!("{} is not on this machine", plain_line(program)));
    }
    say(format!("id: {}", plain_line(&offer.id)));
    lines.join("\n")
}

fn source(source: &ProjectSource) -> String {
    let file = plain_line(&source.file);
    match source.line {
        Some(line) => format!("{file}:{line}"),
        None => file,
    }
}
