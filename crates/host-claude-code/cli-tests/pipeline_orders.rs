//! What a machine that listens makes of the pipelines its run settings lead to.

use super::super::pipelines::{BUGS_ARE_QUICK, QUICK, describe, every_run, labelled};
use super::*;

#[test]
fn a_machine_with_programs_for_one_of_its_pipelines_listens_and_refuses_only_the_runs_of_the_others()
 {
    let lab = lab(true);
    let _ends = Ends(&lab);
    every_run(&lab, "reviewer = 'nobody'");
    append(
        &lab,
        &format!("{BUGS_ARE_QUICK}[[run.pipelines]]\nlabel = 'docs'\nuse = 'gone'\n"),
    );
    describe(&lab, "quick", QUICK);
    let (_, bug) = new_item(&lab, 231);
    labelled(&lab, 231, "bug\n");
    let (_, other) = new_item(&lab, 232);
    labelled(&lab, 232, "");
    let (_, unread) = new_item(&lab, 233);

    let mut listener = Listener::start(&lab, &[]);
    let printed = listener.printed().clone();
    let said = |of: &str| -> Vec<&str> {
        let lines = printed.lines();
        lines.filter(|line| line.contains(of)).collect()
    };
    let gone = said("gone");
    assert_eq!(gone.len(), 1, "{printed}");
    assert!(gone[0].contains("docs"), "{printed}");
    let unreviewed = said("nobody");
    assert_eq!(unreviewed.len(), 1, "{printed}");
    assert!(unreviewed[0].contains("with a review"), "{printed}");
    let browser = browser(&lab);
    let told = control(&browser)["listeners"][0]["agents"][0].clone();
    assert_eq!(told["why"], Value::Null, "{told}");
    assert_eq!(told["reviewer"], Value::Null, "{told}");
    let why = told["unreviewed"].as_str().unwrap();
    assert!(why.contains("a program yw does not run"), "{why}");

    for (item, says) in [
        (other, "a program yw does not run"),
        (unread, "gh:acme/api#233"),
    ] {
        ask_to_start(&browser, item, &[]);
        let shown = refusal(&browser, item);
        let why = shown["why"].as_str().unwrap();
        assert!(why.contains(says), "{why}");
        assert!(!why.contains("nobody") && !why.contains("404"), "{why}");
    }
    assert!(runs(&lab).is_empty());

    ask_to_start(&browser, bug, &[]);
    let key = listener.started(bug);
    until("the pull request is open", || {
        stands(&lab, bug, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    assert_eq!(lab.calls("review"), 0);
}

#[test]
fn a_machine_none_of_whose_pipelines_can_be_followed_offers_no_agents_and_begins_no_listening() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    every_run(&lab, "pipeline = 'quick'");
    describe(&lab, "quick", QUICK);
    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let told = || control(&browser)["listeners"][0]["agents"][0].clone();
    let why = || told()["why"].clone();
    let usual = told();
    assert!(usual["implementer"].is_object(), "{usual}");
    for missing in ["reviewer", "unreviewed", "why"] {
        assert_eq!(usual[missing], Value::Null, "{missing}: {usual}");
    }

    describe(&lab, "quick", "contract = 1\nsecret = 'example'\n");
    let said = listener.says("No run can be started from the board");
    assert!(said.contains("quick.toml"), "{said}");
    until("the board knows", || why().is_string());
    let told = why().as_str().unwrap().to_owned();
    assert!(told.contains("The pipeline quick"), "{told}");
    assert!(!told.contains("secret") && !told.contains(".git"), "{told}");

    listener.interrupt();
    let (code, _, said) = Listener::begin(&lab, &[]).ended();
    assert_ne!(code, Some(0));
    assert!(said.contains("quick.toml"), "{said}");
}
