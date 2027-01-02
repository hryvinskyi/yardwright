//! What the implementer is told for each assignment of a run that does work, and after a turn of its
//! own that was cut short.

use std::fmt::Write as _;

use super::{
    Given, HandingOver, ITEM_IS_DATA, ItemBrief, StepOfWork, agreed_block, already_there,
    answering, asked_and_answered, closing, fenced, handing_over, pictures, rules_of_work,
    story_fields, words_block,
};
use crate::outcome::{Checks, Review};
use crate::pipeline::Expect;
use crate::run::{Bringing, FilesSince};
use crate::state::Assignment;

/// How a round that mends the work ends. The session can have begun before the closing answer had all
/// of its fields, so those it may not know are explained again.
fn closing_again() -> String {
    format!(
        "\nEnd with the closing answer as before. Two of its fields may be new to you: {}. Like \
         `summary` and `assumptions`, both tell the whole change as it is now and say nothing of this \
         round; `reply` says what you did about each point above.",
        story_fields()
    )
}

/// What the closing answer of a later step is of: the pull request is told by the last answer alone.
const OF_THE_WHOLE_CHANGE: &str = "In the closing answer `title`, `changes`, `summary`, \
`assumptions` and `why` are of the whole change, the steps before this one included, and not of this \
step alone. Where you were given a template for `summary`, it still follows that.";

/// What a command that did not end as it had to asks of the agent. One that had to fail shows by
/// passing that the work does not do yet what it is for.
const fn failed_checks(expect: Expect) -> &'static str {
    match expect {
        Expect::Pass => {
            "The project's checks failed on your work. Fix the work so that they pass; do not \
             change a check to make it pass. The end of what each failed check printed:\n"
        }
        Expect::Fail => {
            "The commands below had to fail on your work, as a new test does before the work it is \
             for, and they passed. So your work does not show yet what this step is about. Change it \
             until each of them fails for that reason; do not change a command, and break nothing \
             else, to make one fail. The end of what each of them printed:\n"
        }
    }
}

/// The end of what each of these `checks` printed that refused the work.
fn printed(checks: &Checks) -> String {
    let refused = checks.all().iter().filter(|check| !check.passed);
    refused
        .map(|check| format!("\n## {}\n\n{}\n", check.name, fenced(&check.output, "")))
        .collect()
}

/// What every step asks of the agent whose commands did not end as they had to: the step that the run stood
/// on, with its `own` checks, and those beside it. Empty where all did.
fn refusals(own: Option<(&Checks, Expect)>, given: &Given<'_>) -> String {
    let beside = given.beside.iter();
    let beside = beside.map(|judged| (&judged.checks, judged.expect));
    let refused = beside.chain(own).filter(|(checks, _)| !checks.passed());
    let asks: Vec<_> = refused
        .map(|(checks, expect)| format!("{}{}", failed_checks(expect), printed(checks)))
        .collect();
    asks.join("\n")
}

/// What an implementer whose last turn ended before its answer is told, in the same session: `prompt`
/// is what it was asked then.
pub fn after_a_cut(prompt: &str) -> String {
    format!(
        "Your last turn broke off before its closing answer. What you changed is still in the files. \
         Look at it, and go on where you stopped. This is what you were asked:\n\n{prompt}"
    )
}

/// What comes into the branch and the files that conflict with it, those with marks apart from those
/// that git could put none into: an untouched file shows nobody that it was thought of.
fn conflicts_block(bringing: &Bringing) -> String {
    let (changed, brought) = if bringing.is_of_base() {
        ("The base of your work changed meanwhile", "the base")
    } else {
        (
            "The branch of your pull request got commits that your work here lacks",
            "the pull request",
        )
    };
    let mut block = format!(
        "{changed}, and git could not bring the two together by itself. The merge is under way in \
         this repository. Settle each conflict so that both what your work does and what {brought} \
         got still hold.\n"
    );
    let (marked, unmarked): (Vec<_>, Vec<_>) = bringing
        .conflicts
        .iter()
        .partition(|conflict| conflict.left_as.is_none());
    for (files, says) in [
        (
            marked,
            format!(
                "These files have conflict marks. The part after `<<<<<<<` is your work and the part \
                 before `>>>>>>>` is what {brought} got; leave no mark:"
            ),
        ),
        (
            unmarked,
            "These files have no marks, because one side removed or replaced them. Decide for each \
             whether it stays and as what, and say it in `reply`, naming the file by its path as it \
             stands here:"
                .to_owned(),
        ),
    ] {
        if !files.is_empty() {
            let _ = writeln!(block, "\n{says}\n");
            for conflict in files {
                let _ = writeln!(block, "- `{}`", conflict.file);
            }
        }
    }
    block.push_str(
        "\nChange other files only where the two need it. Do not end the merge and do not commit: yw \
         does.\n",
    );
    block
}

/// How the files are to the agent whose last answer the run went back to, in the session that gave it.
const fn files_since(files: FilesSince) -> &'static str {
    match files {
        FilesSince::AsThen => {
            "The files of this repository are again as they were after your last answer."
        }
        FilesSince::Changed => {
            "The files of this repository were changed after your last answer: look at them first, and \
             begin from them as they are."
        }
    }
}

/// What `assignment` asks for, without how the turn ends.
fn asks(assignment: Assignment, step: &StepOfWork<'_>, given: &Given<'_>) -> String {
    let exchange = given
        .exchange
        .map(|exchange| asked_and_answered(exchange, given));
    match assignment {
        Assignment::Item => format!(
            "{}Change the files of this repository so that {} is done.",
            step.after("Do now what this step of the work asks for, and no more of the item:"),
            step.work()
        ),
        Assignment::NextStep => format!(
            "The step before this one is done. {}",
            step.after("Do now what the next one asks for, and no more of the item:")
        ),
        Assignment::FailedChecks | Assignment::RefusedOnForge => {
            let mut asks = step.again();
            if assignment == Assignment::FailedChecks {
                let own = given.checks.map(|checks| (checks, given.expect));
                asks.push_str(&refusals(own, given));
            } else {
                asks.push_str(
                    "Your work is on a pull request, and checks there refuse it, though the same \
                     work passed the checks here. Fix the work so that they pass; do not change a \
                     check to make it pass. Where the cause is not in your work, leave the files as \
                     they are and say so in `reply`. The end of what each refusing check printed:\n",
                );
                asks.extend(given.checks.map(printed));
            }
            asks
        }
        Assignment::Findings => {
            let mut asks = step.again();
            asks.push_str(
                "A reviewer who did not write your work asks for changes. Fix what each finding \
                 names. Where a finding is wrong, leave the code and say why in `reply`.\n\n",
            );
            for finding in given.review.into_iter().flat_map(Review::findings) {
                let _ = writeln!(asks, "- {finding}");
            }
            let refused = refusals(None, given);
            if !refused.is_empty() {
                let _ = write!(asks, "\n{refused}");
            }
            asks
        }
        Assignment::Answers => format!(
            "{}{}\n\nGo on with {} as they answered.{}",
            step.again(),
            exchange.unwrap_or_default(),
            step.work(),
            step.beside_words(),
        ),
        // Work on the words may have been cut short when the agent had its answer to go on from.
        Assignment::Words => format!(
            "{}{}{}\nChange the work as they say. Where they only ask, answer in `reply` and leave \
             the files as they are.{}\n",
            step.again(),
            exchange
                .map(|told| format!("{told}\n\n"))
                .unwrap_or_default(),
            words_block(given.said, given.word_pictures),
            step.beside_words(),
        ),
        // Only an answer in words is changed as the person who read it asks.
        Assignment::Changes => step.again(),
        Assignment::Conflicts => format!(
            "{}{}",
            exchange
                .map(|told| format!("{told}\n\n"))
                .unwrap_or_default(),
            given.bringing.map(conflicts_block).unwrap_or_default(),
        ),
    }
}

/// What the implementer is told in the session that heard of the item, or hears of it now.
fn in_its_session(
    item: &ItemBrief<'_>,
    assignment: Assignment,
    commands: &[String],
    given: &Given<'_>,
    step: &StepOfWork<'_>,
) -> String {
    let asks = asks(assignment, step, given);
    match assignment {
        Assignment::Item => {
            let mut prompt = format!(
                "{}\n\n{}{asks}{}{}\n\n{}",
                already_there::item_and_work_there(item, ITEM_IS_DATA, given),
                agreed_block(given),
                if commands.is_empty() { "\n" } else { " " },
                rules_of_work(commands, given),
                closing(),
            );
            if let Some(template) = given.template {
                let _ = write!(prompt, "\n\n{}", template.block());
            }
            prompt
        }
        Assignment::NextStep => format!("{asks}{}\n\n{OF_THE_WHOLE_CHANGE}", closing()),
        Assignment::Answers => format!("{asks}\n\n{}", closing()),
        Assignment::FailedChecks
        | Assignment::RefusedOnForge
        | Assignment::Findings
        | Assignment::Words
        | Assignment::Changes
        | Assignment::Conflicts => format!("{asks}{}", closing_again()),
    }
}

/// What the implementer is told for `assignment`: the item at first, then what failed in the
/// checks, what the review found, the answer to its questions, what the person who runs the work
/// says or what conflicts with it, in the same session. What they said meanwhile goes with any of
/// these. The instructions of a step stand in place of the whole item, and again with all work of the
/// step but conflicts, which are of the whole change; what a person says comes after them and counts
/// for more. `commands` are the commands it may run. The views it can name and the pictures it is given
/// come after its work, whichever that is. In a step that only answers it is told to change nothing,
/// and of no command, no template and no view.
///
/// Once the run went back to its last answer, a session is told first how the files are since.
///
/// In a session that was told nothing, any assignment comes with all that the first one does, and with
/// the work before it, which is handed over. The first work with nothing before it is as ever.
pub fn implementer_prompt(
    item: &ItemBrief<'_>,
    assignment: Assignment,
    commands: &[String],
    given: Given<'_>,
) -> String {
    let is_told =
        |before: &HandingOver<'_>| assignment != Assignment::Item || before.tells_something(&given);
    let given = if given.handing_over.as_ref().is_some_and(is_told) {
        given
    } else {
        Given {
            handing_over: None,
            ..given
        }
    };
    let files = given
        .went_back
        .filter(|_| given.handing_over.is_none())
        .map(files_since);
    let prompt = if given.in_words {
        answering::prompt(item, assignment, given)
    } else {
        prompt_of_work(item, assignment, commands, &given)
    };
    match files {
        Some(files) => format!("{files}\n\n{prompt}"),
        None => prompt,
    }
}

/// What the implementer is told for `assignment` in a step that does work.
fn prompt_of_work(
    item: &ItemBrief<'_>,
    assignment: Assignment,
    commands: &[String],
    given: &Given<'_>,
) -> String {
    let step = StepOfWork(
        given
            .instructions
            .filter(|_| assignment != Assignment::Conflicts),
    );
    let mut prompt = match &given.handing_over {
        Some(before) => handing_over::prompt(
            item,
            assignment,
            commands,
            given,
            before,
            &asks(assignment, &step, given),
        ),
        None => in_its_session(item, assignment, commands, given, &step),
    };
    if let Some(pictures) = given.pictures {
        let _ = write!(prompt, "\n\n{}", pictures.for_the_implementer());
    }
    if !given.views.is_empty() {
        let _ = write!(prompt, "\n\n{}", pictures::naming(given.views));
    }
    if assignment != Assignment::Words && !given.said.is_empty() {
        let _ = write!(
            prompt,
            "\n\n{}\nDo the work above as they say.{}",
            words_block(given.said, given.word_pictures),
            step.beside_words()
        );
    }
    prompt
}
