//! `yw ratchet`: whether a change raises a count that may only go down.

use std::env;
use std::fmt::Write as _;

use yw_ratchet::{Counted, RULES, RatchetError, Report, measure};

use crate::cli::RatchetArgs;
use crate::failure::{Failure, sentence};
use crate::output::Printer;

/// How much of a commit's name is shown.
const SHORT: usize = 12;

pub fn ratchet(args: &RatchetArgs, printer: Printer) -> Result<(), Failure> {
    let here = env::current_dir()
        .map_err(|error| Failure::config("no_directory", sentence(&error.to_string())))?;
    let report = measure(&here, &args.base).map_err(|error| unmeasured(&error))?;
    printer.show(&report, || shown(&report));
    let grown = report.grown().count();
    if grown == 0 {
        return Ok(());
    }
    let counts = if grown == 1 { "count" } else { "counts" };
    let message = format!("This change raises {grown} {counts} that may only go down.");
    Err(Failure::refused("count_raised", message).after_answer())
}

fn unmeasured(error: &RatchetError) -> Failure {
    let mut message = sentence(&error.to_string());
    if matches!(error, RatchetError::NoCommit(_)) {
        message.push_str(" Name the branch the change is for with --base, or fetch it first.");
    }
    Failure::config("not_measured", message)
}

fn shown(report: &Report) -> String {
    let base = report.base.get(..SHORT).unwrap_or(&report.base);
    let mut text = format!("Since {base}:");
    for count in &report.counts {
        let _ = write!(text, "\n{}", line(count));
        if count.change > 0 {
            for file in count.files.iter().filter(|file| file.now > file.before) {
                let _ = write!(text, "\n  {}: {} to {}", file.file, file.before, file.now);
            }
            if let Some(instead) = &count.instead {
                let _ = write!(text, "\n  Instead: {instead}");
            }
        }
    }
    if report.changes_the_rules {
        let _ = write!(
            text,
            "\n{RULES} is changed here. What it said before still holds for this change."
        );
    }
    text
}

fn line(count: &Counted) -> String {
    let Counted { name, change, .. } = count;
    let by = change.unsigned_abs();
    if *change > 0 {
        format!("{name}: {by} more")
    } else if *change < 0 {
        format!("{name}: {by} fewer")
    } else {
        format!("{name}: no more")
    }
}
