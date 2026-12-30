//! The turns of a run and its returns, as `yw run log` prints them for whoever has the run go back.

use std::fmt::Write as _;

use yw_agent_host::text::Text;
use yw_domain::run::story::cut_at_word;
use yw_domain::run::turns::{AgentTurn, GoBackTo, RunReturn, TurnFiles};
use yw_run::Run;

use crate::output::moment;

/// How many characters of what an agent said stand in a line.
const MOST: usize = 120;

/// The turns of `run` and then its returns, a line for each, under the commands that have it go back to
/// them; nothing for a run whose agent ended none.
pub(super) fn write_turns(text: &mut String, run: &Run) {
    let (key, turns) = (run.key(), run.turns());
    if turns.all().is_empty() {
        return;
    }
    let _ = writeln!(
        text,
        "Its turns; yw run tell {key} \"<words>\" --back-to <turn> [--files] goes back to one:"
    );
    for turn in turns.all() {
        let account = run.account_at(GoBackTo::After(turn.number));
        write_turn(text, turn, account.unwrap_or_default());
    }
    if turns.returns().is_empty() {
        return;
    }
    text.push_str(
        "Its returns; --back-before <return> [--files] goes back to where it was before one:\n",
    );
    for one in turns.returns() {
        write_return(text, one);
    }
}

/// The line of one turn, with the beginning of the `account` its agent gave.
fn write_turn(text: &mut String, turn: &AgentTurn, account: &str) {
    let (number, session) = (turn.number.get(), turn.session.get());
    let _ = write!(text, "  {number}  session {session}, {}", moment(turn.at));
    if turn.left_talk || turn.left_work {
        text.push_str(", left by a return");
    }
    text.push_str(gone(turn.files));
    let account = Text::new(account).one_line();
    if !account.is_empty() {
        let _ = write!(text, ": {}", cut_at_word(&account, MOST));
    }
    text.push('\n');
}

fn write_return(text: &mut String, one: &RunReturn) {
    let to = match one.to {
        GoBackTo::After(turn) => format!("the end of turn {}", turn.get()),
        GoBackTo::Before(number) => format!("where it was before return {}", number.get()),
    };
    let with = if one.files { ", with the files" } else { "" };
    let (number, gone) = (one.number.get(), gone(one.files_before));
    let _ = writeln!(text, "  {number}  {}, to {to}{with}{gone}", moment(one.at));
}

/// What is said of a place whose files cannot come back.
const fn gone(files: TurnFiles) -> &'static str {
    match files {
        TurnFiles::Can => "",
        TurnFiles::OthersCameIn => ", its files cannot come back",
    }
}

#[cfg(test)]
mod tests {
    use yw_domain::run::turns::{FilesWentBack, GoBack, GoBackTo, TurnNumber};

    use super::*;
    use crate::commands::run::sample::{after_turns, record, to_go_back, went_back};

    #[test]
    fn a_person_reads_the_numbers_to_go_back_by_and_what_is_left_behind() {
        let accounts = [(1, "Did\none.\u{1b}[2J"), (2, "Did two."), (2, "")];
        let run = after_turns(record(vec![], true), &accounts);
        let to = GoBackTo::After(TurnNumber::new(1).unwrap());
        let went = went_back(
            to_go_back(run, GoBack { to, files: true }),
            FilesWentBack::Brought,
        );
        let mut text = String::new();
        write_turns(&mut text, &went.progress.run);
        assert_eq!(
            text,
            "Its turns; yw run tell r-0123456789ab \"<words>\" --back-to <turn> [--files] goes back to one:\n\
             \x20 1  session 1, 1970-01-01 00:00 UTC: Did one.[2J\n\
             \x20 2  session 2, 1970-01-01 00:00 UTC, left by a return: Did two.\n\
             \x20 3  session 2, 1970-01-01 00:00 UTC, left by a return\n\
             Its returns; --back-before <return> [--files] goes back to where it was before one:\n\
             \x20 1  1970-01-01 00:00 UTC, to the end of turn 1, with the files\n"
        );
        text.clear();
        write_turns(&mut text, &record(vec![], true).progress.run);
        assert_eq!(text, "", "it ended none");
    }
}
