//! One call of a program: the request comes in, and the answer goes out.

use std::io::{self, BufRead as _, Write as _};
use std::process::ExitCode;

use yw_extension::{
    AnswerError, Asked, CheckAnswer, CheckRequest, DiscoverAnswer, DiscoverRequest, NotAsked,
    Verdict,
};

use crate::work::{Project, Unjudged, Work};

/// Reads the request from standard input, has `judge` do what is asked and prints the answer. What
/// the program ends with.
pub fn serve(judge: impl FnOnce(&Work<'_>) -> Result<Verdict, Unjudged>) -> ExitCode {
    one_call(|line| answered(line, judge))
}

/// Reads the request from standard input, has `look` look at the project and prints what it found. When it
/// fails, the reason goes to standard error, and whoever asked is told that there is no answer. What the
/// program ends with.
pub fn serve_look(look: impl FnOnce(&Project<'_>) -> Result<DiscoverAnswer, Unjudged>) -> ExitCode {
    one_call(|line| {
        looked(line, look).unwrap_or_else(|(why, answer)| {
            eprintln!("{why}");
            answer
        })
    })
}

/// Answers the line on standard input with what `answer` makes of it.
fn one_call(answer: impl FnOnce(&[u8]) -> String) -> ExitCode {
    let mut line = Vec::new();
    let answered = io::stdin()
        .lock()
        .read_until(b'\n', &mut line)
        .and_then(|_| io::stdout().write_all(answer(&line).as_bytes()));
    match answered {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// The answer to the request in this `line` to look at a project; why there is none, with the line that
/// says so.
fn looked(
    line: &[u8],
    look: impl FnOnce(&Project<'_>) -> Result<DiscoverAnswer, Unjudged>,
) -> Result<String, (String, String)> {
    let refused = |refused: &NotAsked| (refused.to_string(), refused.answer());
    let asked = Asked::<DiscoverRequest<'_>>::read(line).map_err(|why| refused(&why))?;
    let failed = |why: &str| refused(&asked.failed(why));
    let found = Project::of(&asked.request).and_then(|project| look(&project));
    let found = found.map_err(|why| failed(&why.to_string()))?;
    asked
        .answer(found)
        .map_err(|error| failed(&format!("What the program found cannot be told: {error}.")))
}

/// The answer to the request in this `line` to judge work.
fn answered(line: &[u8], judge: impl FnOnce(&Work<'_>) -> Result<Verdict, Unjudged>) -> String {
    let asked = match Asked::<CheckRequest<'_>>::read(line) {
        Ok(asked) => asked,
        Err(not_asked) => return not_asked.answer(),
    };
    let judged = Work::of(&asked.request).and_then(|work| judge(&work));
    let verdict = judged.unwrap_or_else(|why| match why {
        Unjudged::Incomplete(reason) => Verdict::Incomplete(reason),
        Unjudged::Broken(reason) => Verdict::Broken(reason),
    });
    told(&asked, verdict).unwrap_or_else(|error| {
        let reason = format!("The verdict of the program cannot be told: {error}.");
        // Nothing at all is taken for a failure too.
        let verdict = Verdict::Broken(reason);
        asked.answer(CheckAnswer { verdict }).unwrap_or_default()
    })
}

/// The line with the `verdict`. Of more findings than one answer holds it tells the first ones, and
/// how many there are.
fn told(asked: &Asked<CheckRequest<'_>>, verdict: Verdict) -> Result<String, AnswerError> {
    let (covered, findings) = match verdict {
        Verdict::Violated { covered, findings } => (covered, findings),
        other @ (Verdict::Passed { .. }
        | Verdict::Incomplete(_)
        | Verdict::Broken(_)
        | Verdict::Asks(_)) => return asked.answer(CheckAnswer { verdict: other }),
    };
    let all = findings.len();
    let first = |number: usize| {
        let covered = if number == all {
            covered.clone()
        } else {
            format!("{covered} (these are the first {number} of {all} findings)")
        };
        let findings = findings.iter().take(number).cloned().collect();
        let verdict = Verdict::Violated { covered, findings };
        asked.answer(CheckAnswer { verdict })
    };
    // None when it is too long.
    let fitting = |number| match first(number) {
        Err(AnswerError::TooLong) => Ok(None),
        told => told.map(Some),
    };
    if let Some(whole) = fitting(all)? {
        return Ok(whole);
    }
    // The first finding fits, or no number of them does.
    let (mut fits, mut line) = (1, first(1)?);
    let mut too_many = all;
    while too_many - fits > 1 {
        let middle = fits + (too_many - fits) / 2;
        match fitting(middle)? {
            Some(longer) => (fits, line) = (middle, longer),
            None => too_many = middle,
        }
    }
    Ok(line)
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
