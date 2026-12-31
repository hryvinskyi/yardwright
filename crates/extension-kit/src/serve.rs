//! One call of a program: the request comes in, and the answer goes out.

use std::io::{self, BufRead as _, Write as _};
use std::process::ExitCode;

use yw_extension::{AnswerError, Asked, Verdict};

use crate::work::{Unjudged, Work};

/// Reads the request from standard input, has `judge` do what is asked and prints the answer. What
/// the program ends with.
pub fn serve(judge: impl FnOnce(&Work<'_>) -> Result<Verdict, Unjudged>) -> ExitCode {
    let mut line = Vec::new();
    let answered = io::stdin()
        .lock()
        .read_until(b'\n', &mut line)
        .and_then(|_| io::stdout().write_all(answered(&line, judge).as_bytes()));
    match answered {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

/// The answer to the request in this `line`.
fn answered(line: &[u8], judge: impl FnOnce(&Work<'_>) -> Result<Verdict, Unjudged>) -> String {
    let asked = match Asked::read(line) {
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
        asked.answer(Verdict::Broken(reason)).unwrap_or_default()
    })
}

/// The line with the `verdict`. Of more findings than one answer holds it tells the first ones, and
/// how many there are.
fn told(asked: &Asked, verdict: Verdict) -> Result<String, AnswerError> {
    let (covered, findings) = match verdict {
        Verdict::Violated { covered, findings } => (covered, findings),
        other @ (Verdict::Passed { .. }
        | Verdict::Incomplete(_)
        | Verdict::Broken(_)
        | Verdict::Asks(_)) => return asked.answer(other),
    };
    let all = findings.len();
    let first = |number: usize| {
        let covered = if number == all {
            covered.clone()
        } else {
            format!("{covered} (these are the first {number} of {all} findings)")
        };
        let findings = findings.iter().take(number).cloned().collect();
        asked.answer(Verdict::Violated { covered, findings })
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
