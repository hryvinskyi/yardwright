use std::cell::Cell;
use std::fs;
use std::io;
use std::process;

use serde_json::{Value, json};

use yw_domain::ids::ProposalId;
use yw_domain::item::SendingKey;
use yw_extension::SettingsRefused;
use yw_run_local::{ReleaseProgramRefused, TreeError};

use super::super::checkout::{checkout_around, git_failed};
use super::super::proposing::unusable;
use super::super::release_file::scenario_called;
use super::super::telling::tell;
use super::carried::{Carrying, carry_out};
use super::testing::{Bench, change, record};
use super::work::{AskedDir, Kept, Work};
use crate::commands::kept::Alone;
use crate::commands::stop_signals::stopped;
use crate::failure::Failure;

/// A check of the scenario `release`.
fn check() -> Work {
    Work::Check {
        scenario: "release".to_owned(),
        changes: Vec::new(),
    }
}

/// The directory of `work` that is asked for in the checkout of `bench`.
fn asked(bench: &Bench, work: Work) -> AskedDir {
    let key = SendingKey::parse("one-key").unwrap();
    let dir = AskedDir::of(&bench.journals(), &key);
    dir.write(&Kept::now(key, work)).unwrap();
    dir
}

/// What the process of `work` says at last that ends as `end` does.
async fn said_of(bench: &Bench, work: Work, end: Result<(), Failure>) -> Value {
    let dir = asked(bench, work);
    let ctx = bench.listener(bench.checkout(), &[]);
    let ended = carry_out(dir.path(), &ctx, async |_, _| end.clone()).await;
    assert_eq!(ended, end);
    let said = serde_json::to_value(dir.word()).unwrap()["end"].take();
    dir.remove();
    said
}

#[tokio::test]
async fn a_check_that_shows_something_is_done_and_any_other_end_is_told_with_its_reason() {
    let bench = Bench::new();
    let file = bench.checkout().join("notes.txt");
    let lines = format!(
        "These changes cannot be joined:\n  totals\n  see {}",
        file.display()
    );
    let refused = |code: &str, words: &str| json!({"refused": {"code": code, "words": words}});
    for (end, said) in [
        (Ok(()), json!("done")),
        (
            Err(Failure::refused("candidate_broken", "It did not pass.").after_answer()),
            json!("done"),
        ),
        (Err(stopped()), refused("stopped", "Stopped.")),
        (
            Err(Failure::config("changes_not_joinable", lines)),
            refused(
                "changes_not_joinable",
                "These changes cannot be joined:\n  totals\n  see notes.txt",
            ),
        ),
    ] {
        assert_eq!(said_of(&bench, check(), end).await, said);
    }
}

#[tokio::test]
async fn without_an_answer_nobody_knows_what_the_server_did() {
    let bench = Bench::new();
    let candidate = || "a".repeat(64).try_into().unwrap();
    for (work, how) in [
        (
            Work::Propose {
                candidate: candidate(),
            },
            "unsure",
        ),
        (
            Work::Tell {
                candidate: candidate(),
            },
            "unsure",
        ),
        (
            Work::Publish {
                candidate: candidate(),
                proposal: ProposalId(7),
            },
            "unsure",
        ),
        // What it asks the server comes before it deletes anything.
        (
            Work::Remove {
                candidate: candidate(),
            },
            "refused",
        ),
    ] {
        let lost = Failure::unreachable("timeout", "There was no answer in time.");
        let said = said_of(&bench, work, Err(lost)).await;
        let words = json!({"code": "timeout", "words": "There was no answer in time."});
        assert_eq!(said, json!({how: words}));
    }
    let publish = Work::Publish {
        candidate: candidate(),
        proposal: ProposalId(7),
    };
    let unbegun = Failure::unreachable("busy", "Nothing was published.").with_nothing_done();
    let said = said_of(&bench, publish, Err(unbegun)).await;
    let words = json!({"code": "busy", "words": "Nothing was published."});
    assert_eq!(said, json!({"refused": words}));
}

#[tokio::test]
async fn a_reason_that_quotes_a_file_or_a_program_is_told_by_a_sentence_of_its_own() {
    let bench = Bench::new();
    let ctx = bench.listener(bench.checkout(), &[]);
    let dirs = checkout_around(&ctx).unwrap();
    fs::write(bench.release_file(), "run = \"deploy --token\"").unwrap();
    let invalid = scenario_called("release", &dirs).unwrap_err();
    let broken = bench.keep(record('b', &json!({})));
    let text = r#"{"version": 1, "candidate": "deploy --token"}"#;
    fs::write(broken.dir().join("candidate.json"), text).unwrap();
    let lost = broken.record().unwrap_err();
    let git = git_failed(&TreeError::NotRun(io::Error::other("deploy --token")));
    let settings = SettingsRefused::Unknown("deploy --token".to_owned());
    let unusable = unusable(&ReleaseProgramRefused::Settings(settings));
    let found = json!({
        "changes": ["totals"], "needed": [], "comes_back": true, "unproven": [], "stopped": null,
    });
    let failure = json!({"kind": "step", "step": "tests", "has_started": true});
    let verdict = json!({"kind": "broken", "failure": failure, "also_failed": [], "found": found});
    let mut totals = change("totals", 1, &[]);
    totals["item"] = json!("deploy --token");
    let no_item = json!({"candidate": {"changes": [totals]}, "verdict": verdict});
    let no_item = bench.keep(record('c', &no_item)).record().unwrap();
    let no_item = tell(&no_item, &ctx).await.unwrap_err();
    let output = asked(&bench, check()).path().join("output");
    let output = output.strip_prefix(bench.home().join("state")).unwrap();
    for (failure, told) in [
        (
            invalid,
            "Line 1 of release.toml is not as yw expects it. yw candidate show says more in the terminal.",
        ),
        (
            lost,
            "What is kept of candidate bbbbbbbbbbbb cannot be read. yw candidate report bbbbbbbbbbbb says why.",
        ),
        (git, "Git could not do its part: git could not be run."),
        (
            unusable,
            "The program that publishes does not take its settings.",
        ),
        (
            no_item,
            "What is kept of candidate cccccccccccc names a work item that cannot be read.",
        ),
    ] {
        assert!(failure.message.contains("deploy --token"), "{failure:?}");
        let words = format!(
            "{told} What its process printed is in {}, in the state directory of yw on that machine.",
            output.display()
        );
        let code = failure.code.clone();
        let said = said_of(&bench, check(), Err(failure)).await;
        assert_eq!(said, json!({"refused": {"code": code, "words": words}}));
    }
}

#[tokio::test]
async fn one_process_is_at_it_which_names_itself_and_what_it_works_on_until_the_end_is_said() {
    let bench = Bench::new();
    let dir = asked(&bench, check());
    let ctx = bench.listener(bench.checkout(), &[]);
    let id = "a".repeat(64);
    let calls = Cell::new(0);
    let other = async || {
        let work = async |_: &_, _: &_| {
            calls.set(calls.get() + 1);
            Ok(())
        };
        carry_out(dir.path(), &ctx, work).await.unwrap();
    };
    let work = async |_: &_, carrying: &Carrying| {
        calls.set(calls.get() + 1);
        assert_eq!(Alone::holder(dir.path()), i32::try_from(process::id()).ok());
        carrying.is_about(&id.clone().try_into().unwrap());
        let word = serde_json::to_value(dir.word()).unwrap();
        assert_eq!(
            word,
            json!({"candidate": id, "proposal": null, "end": null})
        );
        carrying.makes(ProposalId(7));
        let word = serde_json::to_value(dir.word()).unwrap();
        assert_eq!(word, json!({"candidate": id, "proposal": 7, "end": null}));
        other().await;
        Ok(())
    };
    carry_out(dir.path(), &ctx, work).await.unwrap();
    other().await;
    assert_eq!(calls.get(), 1);
    let word = serde_json::to_value(dir.word()).unwrap();
    assert_eq!(word, json!({"candidate": id, "proposal": 7, "end": "done"}));

    dir.remove();
    let nothing = carry_out(dir.path(), &ctx, async |_, _| Ok(())).await;
    assert_eq!(nothing.unwrap_err().code, "nothing_asked");
    assert!(!dir.path().exists());
}
