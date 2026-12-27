//! The story of what a run published, as `yw run log` prints it, with where this machine has the
//! pictures of its views.

use std::fmt::Write as _;
use std::path::PathBuf;

use serde::Serialize;

use yw_agent_host::text::Text;
use yw_domain::run::story::{PublishedStory, Story};
use yw_domain::run::view::{After, Picture, ShownView, ViewName};
use yw_run_local::{Pictures, Side, ViewFiles};

/// What is said of a picture that this machine had.
const GONE: &str = "It is not on this machine any more.";

/// A view of a story, with where this machine has its pictures.
#[derive(Debug, Serialize)]
pub(super) struct ViewHere {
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
pub(super) fn views_here(story: &Story, pictures: &Pictures, files: &ViewFiles) -> Vec<ViewHere> {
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

/// The story, each part of it that says something, with its `views` as this machine has them, and an
/// empty line. Its words are the agent's: no
/// character of them hides or steers the terminal, but one for private use or one that Unicode has not
/// assigned can stand there, and is left out.
pub(super) fn write_story(text: &mut String, published: &PublishedStory, views: &[ViewHere]) {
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
