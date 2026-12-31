//! `yw run log`: what a run did on this machine, and what each of its programs printed.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _, Write as _};

use serde_json::Value;
use yw_run::RunKey;
use yw_run::output::{OutputEnd, OutputNumber, OutputStage, OutputStream, RunOutput};
use yw_run_local::ViewFiles;

use super::found::Found;
use super::telling::{summary, write_stages};
use crate::context::Context;
use crate::failure::Failure;

#[path = "printed/kept.rs"]
mod kept;
#[path = "printed/story.rs"]
mod story;
#[path = "printed/turns.rs"]
mod turns;

pub(in crate::commands::run) use kept::delete_old;
use story::{views_here, write_story};
use turns::write_turns;

/// Prints the story of what the run `key` published, its log, and which outputs it has.
///
/// # Errors
/// A [`Failure`] when there is no such run.
pub fn log(key: &RunKey, ctx: &Context) -> Result<(), Failure> {
    let run = Found::of(key, ctx)?;
    let story = run.record.published_story();
    let events = run.journal.log().unwrap_or_default();
    let outputs = told(&run, None)?;
    let files = ViewFiles::beside(&run.journal.records());
    let views = story.as_ref().map_or_else(Vec::new, |published| {
        views_here(&published.story, &run.record.progress.pictures, &files)
    });
    let mut answer = serde_json::json!({
        "run": summary(&run.record),
        "story": story,
        "events": events.lines().collect::<Vec<_>>(),
        "outputs": outputs,
    });
    if !views.is_empty() {
        answer["views"] = serde_json::json!(views);
    }
    let turns = serde_json::json!(run.record.progress.run.turns());
    if let (Some(answer), Value::Object(turns)) = (answer.as_object_mut(), turns) {
        answer.extend(turns);
    }
    ctx.printer.show(&answer, || {
        let mut text = String::new();
        if let Some(story) = &story {
            write_story(&mut text, story, &views);
        }
        text.push_str(&events);
        write_stages(&mut text, &run.record);
        let _ = writeln!(text, "{}", run.line());
        write_outputs(&mut text, key, &outputs);
        write_turns(&mut text, &run.record.progress.run);
        text
    });
    Ok(())
}

/// Prints one output of the run `key` as its program printed it.
///
/// # Errors
/// A [`Failure`] when there is no such run or output, or when it cannot be read or printed.
pub fn output(key: &RunKey, number: OutputNumber, ctx: &Context) -> Result<(), Failure> {
    let run = Found::of(key, ctx)?;
    let failed = |error: io::Error| {
        unreadable(format!(
            "Output {} of run {key} cannot be read: {error}.",
            number.get()
        ))
    };
    let Some(mut file) = run.outputs().open(number).map_err(failed)? else {
        let listed = told(&run, Some(number))?;
        let is_listed = listed.iter().any(|one| one.number == number);
        return Err(not_there(key, number, is_listed));
    };
    if ctx.printer.is_json() {
        let mut printed = Vec::new();
        file.read_to_end(&mut printed).map_err(failed)?;
        let text = String::from_utf8_lossy(&printed);
        let told = told(&run, Some(number))?;
        let output = told.iter().find(|one| one.number == number);
        let answer = serde_json::json!({"output": output, "text": text});
        ctx.printer.show(&answer, String::new);
        return Ok(());
    }
    match copy(&mut file) {
        // Whoever read it has read enough.
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        copied => copied.map_err(failed),
    }
}

/// Why an output cannot be printed whose file is not there.
fn not_there(key: &RunKey, number: OutputNumber, is_listed: bool) -> Failure {
    let number = number.get();
    if is_listed {
        Failure::config(
            "run_output_deleted",
            format!("What output {number} of run {key} held is not on this machine any more."),
        )
    } else {
        Failure::config(
            "no_such_output",
            format!(
                "Run {key} has no output {number} on this machine; yw run log {key} lists those it has."
            ),
        )
    }
}

fn told(run: &Found, asked: Option<OutputNumber>) -> Result<Vec<RunOutput>, Failure> {
    let told = run.outputs().told(|stage| run.is_at_work(stage), asked);
    told.map_err(|error| {
        unreadable(format!(
            "The list of what the programs of run {} printed cannot be read: {error}.",
            run.journal.key()
        ))
    })
}

fn copy(file: &mut File) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    io::copy(file, &mut stdout)?;
    stdout.flush()
}

fn unreadable(message: String) -> Failure {
    Failure::config("run_output_unreadable", message)
}

/// The outputs, a line for each, under the command that prints one.
fn write_outputs(text: &mut String, key: &RunKey, outputs: &[RunOutput]) {
    if outputs.is_empty() {
        return;
    }
    let _ = writeln!(
        text,
        "What its programs printed; yw run log {key} --output <number> prints one of them:"
    );
    for output in outputs {
        let _ = writeln!(text, "{}", output_line(output));
    }
}

fn output_line(output: &RunOutput) -> String {
    let stage = match output.stage {
        OutputStage::Preparing => "preparing",
        OutputStage::Opening => "opening its tree",
        OutputStage::Implementing => "implementing",
        OutputStage::Checking => "checking",
        OutputStage::Reviewing => "reviewing",
        OutputStage::Publishing => "publishing",
    };
    let stream = match output.stream {
        OutputStream::All | OutputStream::Out => "",
        OutputStream::Err => " (errors)",
    };
    let end = match output.end {
        None => "still works",
        Some(OutputEnd::Passed) => "passed",
        Some(OutputEnd::Failed) => "failed",
        Some(OutputEnd::ExpectedFailure) => "failed, as it had to",
        Some(OutputEnd::UnexpectedPass) => "passed, though it had to fail",
        Some(OutputEnd::Disturbed) => "failed for another reason than the work",
        Some(OutputEnd::Stopped) => "was stopped",
        Some(OutputEnd::OutOfTime) => "ran out of time",
        Some(OutputEnd::Unknown) => "nobody saw it end",
    };
    let deleted = if output.is_kept { "" } else { ", deleted" };
    format!(
        "{:>4}  {stage}, round {}: {}{stream}, {end}, {} bytes{deleted}",
        output.number.get(),
        output.round,
        output.program,
        output.size
    )
}
