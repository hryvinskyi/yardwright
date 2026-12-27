//! `yw run log`: what a run did on this machine, and what each of its programs printed.

use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _, Write as _};
use std::path::PathBuf;
use std::time::Duration;

use serde::Serialize;
use time::OffsetDateTime;

use yw_agent_host::text::Text;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{After, Picture, ShownView, ViewName};
use yw_run::RunKey;
use yw_run::output::{OutputEnd, OutputNumber, OutputStage, OutputStream, RunOutput};
use yw_run_local::{Outputs, Pictures, Side, ViewFiles};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::found::Found;
use super::telling::{summary, write_stages};
use crate::context::Context;
use crate::failure::Failure;

/// How long what the programs of a run printed is kept once the run is over, and its pictures.
const KEPT: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// Deletes what the programs printed of a run that was over long ago, and the pictures of its views.
pub(in crate::commands::run) fn delete_old(journal: &Journal, record: &Record) {
    if !record.progress.run.state().plain().is_over() {
        return;
    }
    let (records, now) = (journal.records(), OffsetDateTime::now_utc());
    if let Err(error) = Outputs::of(&records).delete_after(KEPT, now) {
        tracing::debug!(%error, "the old outputs of a run could not be deleted");
    }
    if let Err(error) = ViewFiles::delete_old(&records, KEPT, now) {
        tracing::debug!(%error, "the old pictures of a run could not be deleted");
    }
}

/// What is said of a picture that this machine had.
const GONE: &str = "It is not on this machine any more.";

/// A view of a story, with where this machine has its pictures.
#[derive(Debug, Serialize)]
struct ViewHere {
    name: ViewName,
    caption: String,
    /// None where the story has no picture from before the work.
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<PictureHere>,
    after: PictureHere,
}

/// Where a picture is.
#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum PictureHere {
    /// In this file.
    File(PathBuf),
    /// Not here; the line says why.
    Missing(String),
}

impl PictureHere {
    fn line(&self) -> String {
        match self {
            Self::File(path) => path.display().to_string(),
            Self::Missing(why) => why.clone(),
        }
    }
}

/// The views of `story` with those of `files` that still hold its pictures: `pictures` knows which
/// ones the files hold now.
fn views_here(story: &Story, pictures: &Pictures, files: &ViewFiles) -> Vec<ViewHere> {
    let place = |view: &ShownView, side: Side, is_held: bool| {
        let file = is_held.then(|| files.file(view.name(), side)).flatten();
        file.map_or_else(|| PictureHere::Missing(GONE.to_owned()), PictureHere::File)
    };
    let before = |view: &ShownView, picture: &Picture| {
        let is_held = pictures.before(view.name()) == Some(picture);
        place(view, Side::Before, is_held)
    };
    let views = story.views().iter().map(|view| ViewHere {
        name: view.name().clone(),
        caption: view.caption().to_owned(),
        before: view.before().map(|picture| before(view, picture)),
        after: match view.after() {
            After::Picture(picture) => {
                let held = pictures.after(view.name(), picture.commit());
                place(view, Side::After, held == *view.after())
            }
            After::Missing(why) => PictureHere::Missing(why.clone()),
        },
    });
    views.collect()
}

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
    ctx.printer.show(&answer, || {
        let mut text = String::new();
        if let Some(story) = &story {
            write_story(&mut text, story, &views);
        }
        text.push_str(&events);
        write_stages(&mut text, &run.record);
        let _ = writeln!(text, "{}", run.line());
        write_outputs(&mut text, key, &outputs);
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

/// The story, each part of it that says something, with its `views` as this machine has them, and an
/// empty line. Its words are the agent's: no
/// character of them hides or steers the terminal, but one for private use or one that Unicode has not
/// assigned can stand there, and is left out.
fn write_story(text: &mut String, published: &PublishedStory, views: &[ViewHere]) {
    let safe = |words: &str| Some(Text::new(words).one_line()).filter(|words| !words.is_empty());
    let all_safe =
        |list: &[String]| -> Vec<String> { list.iter().filter_map(|words| safe(words)).collect() };
    let story = &published.story;
    if let Some(title) = safe(story.title()) {
        let _ = writeln!(text, "{title}");
    }
    if let Some(why) = story.why().and_then(safe) {
        let _ = writeln!(text, "Why: {why}");
    }
    let changes = all_safe(story.changes());
    if !changes.is_empty() {
        let _ = writeln!(text, "What changed:\n- {}", changes.join("\n- "));
    }
    if let Some(none) = story.no_views().and_then(safe) {
        let _ = writeln!(text, "How it looks: {none}");
    }
    if !views.is_empty() {
        let _ = writeln!(text, "How it looks:");
    }
    for view in views {
        let caption = safe(&view.caption).unwrap_or_else(|| view.name.to_string());
        let _ = writeln!(text, "- {caption}");
        if let Some(before) = &view.before {
            let _ = writeln!(text, "  Before: {}", before.line());
        }
        let _ = writeln!(text, "  After: {}", view.after.line());
    }
    let checks = all_safe(story.checks());
    if !checks.is_empty() {
        let more = match story.more_checks() {
            0 => String::new(),
            more => format!(" and {more} more"),
        };
        let _ = writeln!(text, "Checked: {}{more}", checks.join(", "));
    }
    let _ = writeln!(text, "Pull request: {}\n", published.pull);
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

#[cfg(test)]
mod tests {
    use yw_domain::run::story::Story;

    use super::*;

    #[test]
    fn a_story_is_printed_without_the_parts_it_lacks_and_the_characters_a_terminal_may_not_know() {
        let texts = |texts: &[&str]| -> Vec<String> {
            texts.iter().map(|text| (*text).to_owned()).collect()
        };
        let eight = texts(&["fmt", "lint", "unit", "api", "e2e", "docs", "audit", "size"]);
        for (story, printed) in [
            (
                Story::new("Round the bill", "It was a cent off.", &[], &eight),
                "Round the bill\nWhy: It was a cent off.\n\
                 Checked: fmt, lint, unit, api, e2e, docs and 2 more\n",
            ),
            (
                Story::new("", "", &texts(&["Bills add up."]), &[]),
                "What changed:\n- Bills add up.\n",
            ),
            (
                Story::new(
                    "\u{e000}",
                    "a\u{e000}b",
                    &texts(&["\u{e000}", "c\u{e000}d"]),
                    &texts(&["e\u{e000}f"]),
                ),
                "Why: ab\nWhat changed:\n- cd\nChecked: ef\n",
            ),
        ] {
            let mut text = String::new();
            let published = PublishedStory {
                story: story.unwrap(),
                pull: "acme/widgets#7".parse().unwrap(),
                shared: false,
            };
            write_story(&mut text, &published, &[]);
            assert_eq!(text, format!("{printed}Pull request: acme/widgets#7\n\n"));
        }
    }

    #[test]
    fn a_picture_is_named_by_its_file_only_while_that_holds_the_picture_of_the_story() {
        let picture = |digit: char| {
            serde_json::json!({
                "sha256": digit.to_string().repeat(64), "width": 1, "height": 1, "size": 9,
                "commit": digit.to_string().repeat(40),
            })
        };
        let named = |digit| serde_json::from_value(picture(digit)).unwrap();
        let view = |name: &str, caption: &str, before: Option<char>, after: After| {
            ShownView::new(name.parse().unwrap(), caption, before.map(named), after)
        };
        let failed = After::Missing("The command left no file.".to_owned());
        let story = Story::new("Round the bill", "It was a cent off.", &[], &[]).unwrap();
        let story = story.with_views(
            vec![
                view(
                    "cart",
                    "The c\u{e000}ent",
                    Some('a'),
                    After::Picture(named('b')),
                ),
                view("bill", "\u{e000}", Some('a'), After::Picture(named('b'))),
                view("page", "A new page", None, failed),
            ],
            "",
        );
        // The bill was looked at again since, and the file of the cart before the work is gone.
        let pictures = serde_json::json!({
            "cart": {"before": {"picture": picture('a')}, "after": {"picture": picture('b')}},
            "bill": {"before": {"picture": picture('a')}, "after": {"picture": picture('c')}},
        });
        let pictures: Pictures = serde_json::from_value(pictures).unwrap();
        let run = tempfile::tempdir().unwrap();
        let folder = run.path().join("views");
        std::fs::create_dir(&folder).unwrap();
        for file in ["cart-after.png", "bill-before.png", "bill-after.png"] {
            std::fs::write(folder.join(file), "a picture").unwrap();
        }
        let files = ViewFiles::beside(&run.path().join("records"));
        let folder = std::fs::canonicalize(folder).unwrap();

        let mut text = String::new();
        let published = PublishedStory {
            story,
            pull: "acme/widgets#7".parse().unwrap(),
            shared: false,
        };
        let views = views_here(&published.story, &pictures, &files);
        write_story(&mut text, &published, &views);
        let gone = "It is not on this machine any more.";
        assert_eq!(
            text,
            format!(
                "Round the bill\nWhy: It was a cent off.\nHow it looks:\n\
                 - The cent\n  Before: {gone}\n  After: {0}/cart-after.png\n\
                 - bill\n  Before: {0}/bill-before.png\n  After: {gone}\n\
                 - A new page\n  After: The command left no file.\n\
                 Pull request: acme/widgets#7\n\n",
                folder.display()
            )
        );
    }
}
