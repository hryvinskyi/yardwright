use time::Duration;

use yw_domain::ids::ItemId;
use yw_run::{NamedView, Report, Run, RunKey};

use super::super::Progress;
use super::*;
use crate::settings::{RunFile, ViewCommand};
use crate::views::Pictures;

/// A run before any agent worked on it.
fn begun() -> Progress {
    let file = RunFile::parse("[[run.checks]]\nname = \"tests\"\ncommand = \"true\"\n").unwrap();
    let run = Run::new(
        RunKey::parse("r-1").unwrap(),
        ItemId(42),
        file.settings.limits,
    );
    Progress {
        run,
        session: None,
        sessions: None,
        title: String::new(),
        why: String::new(),
        changes: Vec::new(),
        summary: String::new(),
        assumptions: Vec::new(),
        reply: String::new(),
        replies: 0,
        reviews: 0,
        by_template: None,
        pictures: Pictures::default(),
        views: Vec::new(),
        no_views: String::new(),
    }
}

fn known(names: &[&str]) -> Vec<ViewCommand> {
    let command = |name: &&str| ViewCommand {
        name: ViewName::parse(name).unwrap(),
        command: "true".to_owned(),
        needed: false,
        timeout: Duration::MINUTE,
    };
    names.iter().map(command).collect()
}

/// An answer that names `views`, each with its caption, and says why there is nothing to see.
fn answer(views: &[(&str, &str)]) -> Report {
    let views = views.iter().map(|(name, caption)| NamedView {
        name: (*name).to_owned(),
        caption: (*caption).to_owned(),
    });
    Report {
        views: views.collect(),
        no_views: "It is\nno page.".to_owned(),
        ..Report::default()
    }
}

fn views(progress: &Progress) -> Vec<(&str, &str)> {
    let views = progress.views.iter();
    views
        .map(|view| (view.name.as_str(), view.caption.as_str()))
        .collect()
}

#[test]
fn a_run_keeps_the_views_its_settings_know_as_its_last_answer_named_them() {
    let settings = known(&["bill", "cart"]);
    let mut progress = begun();
    let first = answer(&[
        ("cart", "The empty\ncart in /home/alice."),
        ("basket", "The same."),
        ("The Cart", "The same."),
        ("bill", ""),
        ("cart", "The full cart."),
    ]);
    progress.tell(first, &settings);
    assert_eq!(
        views(&progress),
        [("cart", "The empty\ncart in /home/alice."), ("bill", "")]
    );
    assert_eq!(progress.no_views, "", "there is something to see");

    progress.tell(answer(&[("basket", "The same.")]), &settings);
    assert_eq!(views(&progress), []);
    assert_eq!(progress.no_views, "It is\nno page.");

    progress.tell(answer(&[("cart", "The empty cart.")]), &[]);
    assert_eq!(progress, begun(), "there are no views to name");
}
