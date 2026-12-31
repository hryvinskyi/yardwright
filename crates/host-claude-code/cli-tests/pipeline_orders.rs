//! What a machine that listens makes of the pipelines described on it: those its run settings lead to,
//! and those only a person who starts a run can choose.

use super::super::pipelines::{BUGS_ARE_QUICK, QUICK, describe, every_run, labelled};
use super::*;

/// A description that breaks a rule, told by a reason that repeats a command of it.
const ODD: &str = "contract = 1\ntitle = \"Odd\"\n\
    [[steps]]\nname = \"write\"\ndoes = \"deploy --token example\"\n";

/// The pipeline `name` as the board shows it of the one machine that listens.
fn shown(browser: &Browser, name: &str) -> Value {
    let pipelines = control(browser)["listeners"][0]["pipelines"].clone();
    let mut all = pipelines.as_array().unwrap().iter();
    all.find(|one| one["name"] == name)
        .cloned()
        .unwrap_or_default()
}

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
fn a_pipeline_the_settings_do_not_lead_to_is_chosen_on_the_board_where_they_lead_to_none_that_fits()
{
    let lab = lab(true);
    let _ends = Ends(&lab);
    every_run(&lab, "pipeline = 'odd'\nreviewer = 'nobody'");
    append(&lab, "[[run.pipelines]]\nlabel = 'bug'\nuse = 'odd'\n");
    describe(&lab, "odd", ODD);
    describe(&lab, "quick", QUICK);
    // With the two that every machine has, odd and quick, the last of these is one too many to name.
    for spare in 1..=17 {
        describe(&lab, &format!("spare-{spare:02}"), ODD);
    }
    let (_, item) = new_item(&lab, 234);
    labelled(&lab, 234, "bug\n");

    let mut listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let listening = control(&browser)["listeners"][0].clone();
    assert_eq!(listening["agents"][0]["why"], Value::Null, "{listening}");
    assert_eq!(shown(&browser, "quick")["title"], "No review");
    assert!(shown(&browser, "odd")["why"].is_string(), "{listening}");
    assert!(listener.printed().contains("deploy --token example"));
    assert!(!listening.to_string().contains("deploy"), "{listening}");

    ask_to_start(&browser, item, &[]);
    let refused = refusal(&browser, item);
    let why = refused["why"].as_str().unwrap();
    assert!(why.contains("The pipeline odd of this checkout"), "{why}");
    assert!(!why.contains("deploy"), "{why}");
    assert!(runs(&lab).is_empty());

    let mut order = start_of(&browser, item, &[]);
    order["pipeline"] = json!("quick");
    ask(&browser, &order);
    let key = listener.started(item);
    until("the pull request is open", || {
        stands(&lab, item, &key) == Some(yw_domain::run::RunState::WaitingForPerson)
    });
    assert_eq!(lab.calls("review"), 0);
    let printed = listener.printed().clone();
    let left_out = printed.lines().filter(|line| line.contains("spare-17"));
    assert_eq!(left_out.count(), 1, "{printed}");
}

#[test]
fn a_machine_offers_its_agents_as_long_as_they_can_follow_one_of_its_pipelines_as_they_read_now() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    every_run(&lab, "reviewer = 'nobody'");
    describe(&lab, "quick", QUICK);
    let listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);
    let why = || control(&browser)["listeners"][0]["agents"][0]["why"].clone();
    assert_eq!(why(), Value::Null);

    describe(&lab, "quick", ODD);
    until("the board knows that none is left", || why().is_string());
    assert!(shown(&browser, "quick")["why"].is_string());
    describe(&lab, "plan", QUICK);
    until("the board knows the new one", || why().is_null());
    assert_eq!(shown(&browser, "plan")["title"], "No review");

    listener.interrupt();
    describe(&lab, "plan", ODD);
    let (code, _, said) = Listener::begin(&lab, &[]).ended();
    assert_ne!(code, Some(0));
    assert!(said.contains("name the program nobody"), "{said}");
}
