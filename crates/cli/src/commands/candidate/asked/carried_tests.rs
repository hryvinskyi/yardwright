use std::cell::Cell;
use std::fs;
use std::io;
use std::process;

use serde_json::{Value, json};

use yw_domain::item::SendingKey;
use yw_run_local::TreeError;

use super::super::checkout::{checkout_around, git_failed};
use super::super::release_file::scenario_called;
use super::carried::carry_out;
use super::testing::{Bench, record};
use super::work::{AskedDir, Kept, Work};
use crate::commands::kept::Alone;
use crate::commands::stop_signals::stopped;
use crate::failure::Failure;

/// The directory of a check that is asked for in the checkout of `bench`.
fn asked(bench: &Bench) -> AskedDir {
    let key = SendingKey::parse("one-key").unwrap();
    let dir = AskedDir::of(&bench.journals(), &key);
    let work = Work::Check {
        scenario: "release".to_owned(),
        changes: Vec::new(),
    };
    dir.write(&Kept::now(key, work)).unwrap();
    dir
}

/// What the process of a check says at last that ends as `end` does.
async fn said_of(bench: &Bench, end: Result<(), Failure>) -> Value {
    let dir = asked(bench);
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
        assert_eq!(said_of(&bench, end).await, said);
    }
}

#[tokio::test]
async fn a_reason_that_quotes_a_file_or_a_program_is_told_by_a_sentence_of_its_own() {
    let bench = Bench::new();
    let dirs = checkout_around(&bench.listener(bench.checkout(), &[])).unwrap();
    fs::write(bench.release_file(), "run = \"deploy --token\"").unwrap();
    let invalid = scenario_called("release", &dirs).unwrap_err();
    let broken = bench.keep(record('b', &json!({})));
    let text = r#"{"version": 1, "candidate": "deploy --token"}"#;
    fs::write(broken.dir().join("candidate.json"), text).unwrap();
    let lost = broken.record().unwrap_err();
    let git = git_failed(&TreeError::NotRun(io::Error::other("deploy --token")));
    let output = asked(&bench).path().join("output");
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
    ] {
        assert!(failure.message.contains("deploy --token"), "{failure:?}");
        let words = format!(
            "{told} What its process printed is in {}, in the state directory of yw on that machine.",
            output.display()
        );
        let code = failure.code.clone();
        let said = said_of(&bench, Err(failure)).await;
        assert_eq!(said, json!({"refused": {"code": code, "words": words}}));
    }
}

#[tokio::test]
async fn one_process_is_at_it_which_names_itself_and_its_candidate_until_the_end_is_said() {
    let bench = Bench::new();
    let dir = asked(&bench);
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
    let work = async |_: &_, carrying: &super::carried::Carrying| {
        calls.set(calls.get() + 1);
        assert_eq!(Alone::holder(dir.path()), i32::try_from(process::id()).ok());
        carrying.is_about(&id.clone().try_into().unwrap());
        let word = serde_json::to_value(dir.word()).unwrap();
        assert_eq!(word, json!({"candidate": id, "end": null}));
        other().await;
        Ok(())
    };
    carry_out(dir.path(), &ctx, work).await.unwrap();
    other().await;
    assert_eq!(calls.get(), 1);
    let word = serde_json::to_value(dir.word()).unwrap();
    assert_eq!(word, json!({"candidate": id, "end": "done"}));

    dir.remove();
    let nothing = carry_out(dir.path(), &ctx, async |_, _| Ok(())).await;
    assert_eq!(nothing.unwrap_err().code, "nothing_asked");
    assert!(!dir.path().exists());
}
