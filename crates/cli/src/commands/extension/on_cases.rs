//! `yw extension test`: an extension on the cases of its author.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use serde::Serialize;
use yw_domain::run::story::plain_line;
use yw_extension::Operation;
use yw_extension_host::{Barred, Installed, MadeOf};
use yw_extension_stand::{Amiss, Case, Stand, cases_in};
use yw_run_local::SurroundingsByHand;

use super::found;
use crate::cli::TestExtensionArgs;
use crate::commands::stop_signals::signals;
use crate::failure::{Failure, sentence};
use crate::output::Printer;

/// The name of the file with the cases, beside a manifest.
const CASES: &str = "cases.toml";

/// What an extension is told as the project of a case.
const PROJECT: &str = "case";

/// How many lines are shown of what an extension printed beside its answer.
const SHOWN: usize = 20;

/// Tries an extension on each case, and tells what is amiss.
///
/// # Errors
/// A [`Failure`] when the extension cannot be plugged in, its cases cannot be read, or a person stopped it.
pub(super) fn test(
    args: &TestExtensionArgs,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<ExitCode, Failure> {
    let installed = found(&args.one.extension, &[Operation::Check], &Barred::default())?;
    let cases = cases_of(args, &installed)?;
    let around = |given: &[(String, String)]| {
        let terminal = |name: &str| {
            let given = given.iter().find(|(known, _)| known == name);
            let value = given.map(|(_, value)| value).or_else(|| env.get(name));
            value.map(OsString::from)
        };
        let names: Vec<String> = given.iter().map(|(name, _)| name.clone()).collect();
        SurroundingsByHand::of(&terminal, &names, PROJECT)
    };
    let SurroundingsByHand { context, grace, .. } = around(&[]);
    let (stop, _heard) = signals();
    let stand = Stand {
        installed: &installed,
        environment: &|given| around(given).environment,
        context: &context,
        grace,
        stop: &stop,
    };
    let mut tried = Vec::new();
    for case in &cases {
        let amiss = stand.try_case(case).map_err(|_| {
            let (tried, all) = (tried.len(), cases.len());
            let why = format!("It was stopped after {tried} of {all} cases.");
            Failure::unreachable("extension_test_stopped", why)
        })?;
        let one = Tried::of(case, &amiss);
        printer.tell(&one.text());
        tried.push(one);
    }
    let report = Report {
        extension: installed.id().to_string(),
        version: installed.version().to_string(),
        cases: tried,
    };
    printer.show(&report, || report.text());
    Ok(report.end().exit_code())
}

fn cases_of(args: &TestExtensionArgs, installed: &Installed) -> Result<Vec<Case>, Failure> {
    let unread = |why: &str| Failure::config("cases_unread", sentence(why));
    let is_built_in = matches!(installed.pin().made_of, MadeOf::BuiltIn);
    let file: PathBuf = match &args.cases {
        Some(file) => file.clone(),
        None if is_built_in => {
            return Err(unread(
                "a check that is built into yw has no cases beside it; name a file with some: --cases <FILE>",
            ));
        }
        None => args.one.extension.with_file_name(CASES),
    };
    let cases = fs::read_to_string(&file)
        .map_err(|error| error.to_string())
        .and_then(|text| cases_in(&text).map_err(|why| why.to_string()));
    cases.map_err(|why| {
        let file = file.display();
        unread(&format!("the cases in {file} cannot be used: {why}"))
    })
}

/// What came of all cases.
#[derive(Serialize)]
struct Report {
    extension: String,
    version: String,
    cases: Vec<Tried>,
}

/// What came of one case.
#[derive(Serialize)]
struct Tried {
    name: String,
    /// Nothing, when the case is in order.
    amiss: Vec<Told>,
}

#[derive(Serialize)]
struct Told {
    /// What is amiss, in a word that stays the same.
    what: &'static str,
    text: String,
    /// The beginning of what the extension printed beside the answer that is missing.
    #[serde(skip_serializing_if = "String::is_empty")]
    errors: String,
}

/// What the exit status of a test says.
#[derive(Clone, Copy)]
enum Tested {
    InOrder,
    Amiss,
}

impl Tested {
    fn exit_code(self) -> ExitCode {
        ExitCode::from(match self {
            Self::InOrder => 0,
            Self::Amiss => 1,
        })
    }
}

impl Tried {
    fn of(case: &Case, amiss: &[Amiss]) -> Self {
        let told = amiss.iter().map(|one| Told {
            what: one.name(),
            text: one.to_string(),
            errors: match one {
                Amiss::NoAnswer { errors, .. } => errors.clone(),
                Amiss::NotTried(_)
                | Amiss::Outcome { .. }
                | Amiss::NotFound(_)
                | Amiss::FoundBeside(_)
                | Amiss::Unanswered(_)
                | Amiss::NotTheSame { .. }
                | Amiss::UnknownKeys { .. }
                | Amiss::AfterBreakOff { .. }
                | Amiss::WorkChanged
                | Amiss::LeftRunning { .. }
                | Amiss::PassedWithoutService { .. } => String::new(),
            },
        });
        Self {
            name: case.name.clone(),
            amiss: told.collect(),
        }
    }

    fn text(&self) -> String {
        let end = if self.amiss.is_empty() {
            "ok"
        } else {
            "FAILED"
        };
        let mut lines = vec![format!("{}: {end}", plain_line(&self.name))];
        for one in &self.amiss {
            lines.push(format!("  - {}", plain_line(&one.text)));
            if !one.errors.trim().is_empty() {
                lines.push("    Beside its answer it printed:".to_owned());
                let printed = one.errors.lines().take(SHOWN);
                lines.extend(printed.map(|line| format!("      {}", plain_line(line))));
            }
        }
        lines.join("\n")
    }
}

impl Report {
    fn in_order(&self) -> usize {
        let cases = self.cases.iter();
        cases.filter(|case| case.amiss.is_empty()).count()
    }

    fn end(&self) -> Tested {
        if self.in_order() == self.cases.len() {
            Tested::InOrder
        } else {
            Tested::Amiss
        }
    }

    fn text(&self) -> String {
        format!(
            "{} {}: {} of {} cases in order.",
            self.extension,
            self.version,
            self.in_order(),
            self.cases.len()
        )
    }
}
