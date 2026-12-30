//! A run that goes back to a turn of another agent than the one that works in it now, and what the files
//! became.

use yw_domain::run::agents::ProfileName;
use yw_domain::run::turns::FilesWentBack;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_run_local::Worker;

use super::round_returns::{WORKS, back_after, doing, factory, go_on_told, more};
use super::round_sessions::{sessions, taken_up_with};
use super::*;

#[test]
fn a_run_that_goes_back_to_a_turn_of_another_agent_waits_for_that_one_with_its_files_there() {
    let mut factory = factory();
    let usual = factory.settings.clone();
    let progress = factory.work();
    let fast = ProfileName::parse("fast").unwrap();
    factory.settings.profile = Some(fast.clone());
    factory.settings.implementer_profile.model = Some("large".to_owned());
    let agents = ChosenAgents {
        profile: Some(fast),
    };
    let asked = SaidToRun {
        wish: Some(WordsWish::new(true, Some(agents)).unwrap()),
        ..more()
    };
    let worker = |settings| Worker {
        program: &factory.implementer,
        settings,
    };
    let mut progress = taken_up_with(progress, asked, None);
    progress
        .hand_over(worker(&usual), worker(&factory.settings))
        .unwrap();

    let mut waits = go_on_told(&factory, progress, &[(2, back_after(1, true))], |_| {});
    assert!(waits.run.going_back().is_some());
    assert_eq!(factory.implementer.calls(), 2);
    assert_eq!(read(&factory.tree().join("first.rs")), "one\n");
    assert!(waits.returns_to(worker(&usual)).is_none());
    let led = waits.returns_to(worker(&factory.settings)).unwrap();
    assert_eq!((led.agents.as_ref(), led.number.get()), (None, 1));

    waits.went_back(worker(&usual), OffsetDateTime::now_utc());
    factory.settings = usual;
    let progress = factory.go_on(waits, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.session(3), "s-1");
    assert_eq!(sessions(&progress), (1, 2));
}

#[test]
fn it_is_told_what_became_of_the_files() {
    let nothing = WORKS.replacen("2) ", "2) echo 'Did nothing.' ;;\n 5) ", 1);
    for (works, asked_for, became) in [
        (WORKS, true, FilesWentBack::Brought),
        (nothing.as_str(), true, FilesWentBack::Same),
        (WORKS, false, FilesWentBack::Kept),
    ] {
        let factory = doing(works);
        let says = [(1, more()), (2, back_after(1, asked_for))];
        let begins = factory.prepared(Pipeline::feature());
        let progress = go_on_told(&factory, begins, &says, |_| {});
        assert_eq!(*progress.run.state(), published(), "{became:?}");
        let landed = progress.landed.unwrap();
        assert_eq!(landed.files, became);
        let on = git(&factory.tree(), &["rev-parse", "HEAD~1"]);
        assert_eq!(landed.commit.as_str(), on, "{became:?}");
    }
}
