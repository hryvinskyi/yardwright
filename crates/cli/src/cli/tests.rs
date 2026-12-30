use std::path::PathBuf;

use clap::CommandFactory;
use serde_json::json;

use yw_domain::ids::ThreadId;
use yw_domain::radar::BranchName;

use super::*;
use crate::commands::work::branch::NamedBranch;

#[test]
fn a_takeover_needs_no_reason() {
    let reason = |line: &[&str]| {
        let Invocation::Service(Command::Takeover(args)) =
            Cli::try_parse_from(line).unwrap().command
        else {
            panic!("{line:?} is no takeover");
        };
        args.reason
    };
    assert_eq!(reason(&["yw", "takeover", "12"]), None);
    assert_eq!(
        reason(&["yw", "takeover", "12", "--reason", "alice is away"]).as_deref(),
        Some("alice is away")
    );
}

#[test]
fn the_command_line_is_consistent() {
    Cli::command().debug_assert();
}

#[test]
fn a_check_takes_paths_or_a_range_but_not_both() {
    assert!(Cli::try_parse_from(["yw", "check", "a.rs", "b.rs"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "check", "--git-range", "a..b"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "check", "--git-range", "a..b", "--author", "me"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "check"]).is_err());
    assert!(Cli::try_parse_from(["yw", "check", "a.rs", "--git-range", "a..b"]).is_err());
    assert!(Cli::try_parse_from(["yw", "check", "a.rs", "--author", "me"]).is_err());
}

/// `yw run tell` a run, and `rest`.
fn tell(rest: &[&str]) -> Result<RunAction, clap::Error> {
    let line = ["yw", "run", "tell", "r-0123456789ab"];
    let told = Cli::try_parse_from(line.iter().chain(rest).copied())?;
    let Invocation::Service(Command::Run(args)) = told.command else {
        panic!("no run is named");
    };
    Ok(args.action.unwrap())
}

#[test]
fn a_run_is_told_words_with_any_number_of_pictures_and_takes_back_none() {
    let told = tell(&["Put it there.", "--picture", "a.png", "--picture", "b.png"]).unwrap();
    let RunAction::Tell { pictures, .. } = told else {
        panic!("nothing is told");
    };
    assert_eq!(pictures, [PathBuf::from("a.png"), PathBuf::from("b.png")]);
    assert!(tell(&["--take-back"]).is_ok());
    assert!(tell(&["--take-back", "--picture", "a.png"]).is_err());
    assert!(tell(&["--picture", "a.png"]).is_err(), "it says nothing");
}

#[test]
fn words_ask_for_a_new_session_or_other_agents_or_take_that_away_or_say_nothing_of_it() {
    let asked = |rest: &[&str]| {
        let RunAction::Tell { wish, .. } = tell(&[&["Go on."], rest].concat()).unwrap() else {
            panic!("nothing is told");
        };
        match wish.asked() {
            None => json!(null),
            Some(None) => json!("none"),
            Some(Some(wish)) => json!(wish),
        }
    };
    for (rest, expected) in [
        (&[][..], json!(null)),
        (&["--instead"], json!(null)),
        (&["--new-session"], json!({"new_session": true})),
        (
            &["--profile", "fast"],
            json!({"agents": {"profile": "fast"}}),
        ),
        (&["--usual-agent"], json!({"agents": {"profile": null}})),
        (
            &["--instead", "--new-session", "--usual-agent"],
            json!({"new_session": true, "agents": {"profile": null}}),
        ),
        (&["--instead", "--as-now"], json!("none")),
    ] {
        assert_eq!(asked(rest), expected, "{rest:?}");
    }
    for refused in [
        &["Go on.", "--profile", "fast", "--usual-agent"][..],
        &["Go on.", "--as-now"],
        &["Go on.", "--instead", "--as-now", "--new-session"],
        &["Go on.", "--instead", "--as-now", "--profile", "fast"],
        &["Go on.", "--instead", "--as-now", "--usual-agent"],
        &["--take-back", "--new-session"],
        &["--take-back", "--profile", "fast"],
        &["--take-back", "--usual-agent"],
        &["--take-back", "--as-now"],
    ] {
        assert!(tell(refused).is_err(), "{refused:?}");
    }
}

#[test]
fn words_ask_to_go_back_to_one_place_with_the_files_or_without_and_for_nothing_else() {
    for (rest, expected) in [
        (
            &["--back-to", "2"][..],
            json!({"back": {"turn": 2, "files": false}}),
        ),
        (
            &["--back-to", "2", "--files"],
            json!({"back": {"turn": 2, "files": true}}),
        ),
        (
            &["--instead", "--back-before", "1", "--files"],
            json!({"back": {"return": 1, "files": true}}),
        ),
    ] {
        let RunAction::Tell { wish, .. } = tell(&[&["Go on."], rest].concat()).unwrap() else {
            panic!("nothing is told");
        };
        assert_eq!(json!(wish.asked()), expected, "{rest:?}");
    }
    for other in [
        &["--new-session"][..],
        &["--profile", "fast"],
        &["--usual-agent"],
        &["--review"],
        &["--instead", "--as-now"],
    ] {
        for back in [["--back-to", "2"], ["--back-before", "1"]] {
            let line = [&["Go on."], &back[..], other].concat();
            assert!(tell(&line).is_err(), "{line:?}");
        }
    }
    for refused in [
        &["Go on.", "--back-to", "2", "--back-before", "1"][..],
        &["Go on.", "--back-to", "0"],
        &["Go on.", "--files"],
        &["--back-to", "2"],
        &["--take-back", "--back-to", "2"],
    ] {
        assert!(tell(refused).is_err(), "{refused:?}");
    }
}

#[test]
fn a_review_is_asked_for_with_words_or_without_and_with_a_reviewer_or_without() {
    let asked = |rest: &[&str]| {
        let RunAction::Tell { words, wish, .. } = tell(rest).unwrap() else {
            panic!("nothing is told");
        };
        (words, json!(wish.asked()))
    };
    for (rest, words, expected) in [
        (&["--review"][..], None, json!({"to": "reviewer"})),
        (
            &["Look at the rounding.", "--review", "--profile", "careful"],
            Some("Look at the rounding."),
            json!({"to": "reviewer", "agents": {"profile": "careful"}}),
        ),
        (
            &["--review", "--usual-agent"],
            None,
            json!({"to": "reviewer", "agents": {"profile": null}}),
        ),
    ] {
        assert_eq!(asked(rest), (words.map(str::to_owned), expected));
    }
    for refused in [
        &["--review", "--new-session"][..],
        &["--review", "--instead", "--as-now"],
        &["--review", "--take-back"],
    ] {
        assert!(tell(refused).is_err(), "{refused:?}");
    }
}

#[test]
fn a_message_goes_to_members_or_the_project() {
    let parse = |args: &[&str]| Cli::try_parse_from(args.iter().copied());
    assert!(parse(&["yw", "send", "--to", "bob", "--subject", "s", "hi"]).is_ok());
    assert!(parse(&["yw", "send", "--project", "--subject", "s", "-"]).is_ok());
    assert!(parse(&["yw", "send", "--subject", "s", "hi"]).is_err());
    assert!(parse(&["yw", "send", "--to", "Bob", "--subject", "s", "hi"]).is_err());
}

#[test]
fn a_read_names_one_conversation_yw_or_an_item() {
    let parse = |args: &[&str]| Cli::try_parse_from(args.iter().copied());
    let read = |args: &[&str]| {
        let Invocation::Service(Command::Read(read)) = parse(args).unwrap().command else {
            panic!("not a read: {args:?}");
        };
        read
    };
    let one = read(&["yw", "read", "41"]);
    assert_eq!(
        (one.id, one.yw, one.item.is_none()),
        (Some(ThreadId(41)), false, true)
    );
    let yw = read(&["yw", "read", "--yw"]);
    assert_eq!((yw.id, yw.yw), (None, true));
    let older = read(&["yw", "read", "--dibs"]);
    assert_eq!((older.id, older.yw), (None, true), "--dibs is --yw");
    let item = read(&["yw", "read", "--item", "gh:acme/widgets#42"]);
    assert_eq!(
        item.item.map(|key| key.to_string()).as_deref(),
        Some("gh:acme/widgets#42")
    );
    assert!(parse(&["yw", "read"]).is_err());
    assert!(parse(&["yw", "read", "41", "--yw"]).is_err());
    assert!(parse(&["yw", "read", "41", "--item", "12"]).is_err());
    assert!(parse(&["yw", "read", "--yw", "--item", "12"]).is_err());
    assert!(parse(&["yw", "read", "41", "--dibs"]).is_err());
}

#[test]
fn a_hook_names_its_host_and_event() {
    let Invocation::Hook(hook) = Cli::try_parse_from(["yw", "hook", "neutral", "after-tool"])
        .unwrap()
        .command
    else {
        panic!("not a hook");
    };
    assert_eq!(
        (hook.host.as_str(), hook.event.as_str()),
        ("neutral", "after-tool")
    );
    assert!(Cli::try_parse_from(["yw", "sync", "--session", "s"]).is_err());
    assert!(Cli::try_parse_from(["yw", "sync", "--host", "neutral", "--session", "s"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "sync", "--update", "--quiet"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "self-update", "--version", "v1.2.3"]).is_ok());
}

#[test]
fn a_worktree_take_waits_at_most_fourteen_minutes_and_a_release_names_one_holder() {
    assert!(Cli::try_parse_from(["yw", "worktree", "take"]).is_ok());
    assert!(
        Cli::try_parse_from([
            "yw",
            "worktree",
            "take",
            "--agent",
            "a1",
            "--wait",
            "14m",
            "--deadline",
            "14m"
        ])
        .is_ok()
    );
    assert!(Cli::try_parse_from(["yw", "worktree", "take", "--wait", "15m"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "take", "--agent", "a b"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "release"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "worktree", "release", "worktree2"]).is_ok());
    assert!(
        Cli::try_parse_from(["yw", "worktree", "release", "worktree2", "--agent", "a1"]).is_err()
    );
    assert!(Cli::try_parse_from(["yw", "worktree", "release", "Worktree2"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "prepare"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "prepare", "--all"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "worktree", "prepare", "worktree1", "--all"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "beat", "worktree1"]).is_ok());
    assert!(Cli::try_parse_from(["yw", "worktree", "beat"]).is_err());
    assert!(Cli::try_parse_from(["yw", "worktree", "upkeep"]).is_ok());
}

#[test]
fn a_dependency_names_both_items() {
    let Invocation::Service(Command::Dep(DepCommand::Add(dep))) =
        Cli::try_parse_from(["yw", "dep", "add", "gh:Acme/Web#1", "--blocked-by", "12"])
            .unwrap()
            .command
    else {
        panic!("not a dependency");
    };
    assert_eq!(dep.key.to_string(), "gh:acme/web#1");
    assert_eq!(dep.blocked_by.to_string(), "12");
    assert!(Cli::try_parse_from(["yw", "dep", "rm", "1"]).is_err());
    assert!(Cli::try_parse_from(["yw", "ready"]).is_ok());
}

#[test]
fn keys_are_ids_or_references() {
    let Invocation::Service(Command::Claim(claim)) =
        Cli::try_parse_from(["yw", "claim", "gh:acme/api#4", "--area", "billing"])
            .unwrap()
            .command
    else {
        panic!("not a claim");
    };
    assert_eq!(
        claim.key.as_ref().map(ToString::to_string).as_deref(),
        Some("gh:acme/api#4")
    );
    assert_eq!(claim.areas, ["billing"]);
    assert!(claim.action.is_none());
    let Invocation::Service(Command::Claim(review)) = Cli::try_parse_from([
        "yw",
        "claim",
        "review",
        "42",
        "--pr",
        "acme/api#7",
        "--more",
    ])
    .unwrap()
    .command
    else {
        panic!("not a claim");
    };
    let Some(ClaimAction::Review(review)) = review.action else {
        panic!("not a review");
    };
    assert_eq!(review.key.to_string(), "42");
    assert_eq!(
        review.pr.map(|pr| pr.to_string()).as_deref(),
        Some("acme/api#7")
    );
    assert!(review.more);
    assert!(
        Cli::try_parse_from(["yw", "claim", "review", "42", "--drop-pr", "acme/api#7"]).is_ok()
    );
    assert!(
        Cli::try_parse_from([
            "yw",
            "claim",
            "review",
            "42",
            "--pr",
            "acme/api#7",
            "--drop-pr",
            "acme/api#8"
        ])
        .is_err()
    );
    let Invocation::Service(Command::Claim(debt)) =
        Cli::try_parse_from(["yw", "claim", "42", "--area", "billing", "--debt"])
            .unwrap()
            .command
    else {
        panic!("not a claim");
    };
    assert!(debt.debt);
    let Invocation::Service(Command::Claim(named)) = Cli::try_parse_from([
        "yw",
        "claim",
        "42",
        "--branch",
        "bob/42-refunds",
        "--branch",
        "web:bob/42-refunds",
    ])
    .unwrap()
    .command
    else {
        panic!("not a claim");
    };
    assert_eq!(
        named.branches,
        [
            NamedBranch::parse("bob/42-refunds").unwrap(),
            NamedBranch::parse("web:bob/42-refunds").unwrap()
        ]
    );
    assert!(Cli::try_parse_from(["yw", "claim", "42", "--branch", "api:"]).is_err());
    let Invocation::Service(Command::Claim(headed)) = Cli::try_parse_from([
        "yw",
        "claim",
        "review",
        "42",
        "--pr",
        "acme/api#7",
        "--head",
        "refs/heads/bob/42-refunds",
    ])
    .unwrap()
    .command
    else {
        panic!("not a claim");
    };
    let Some(ClaimAction::Review(headed)) = headed.action else {
        panic!("not a review");
    };
    assert_eq!(
        headed.head.as_ref().map(BranchName::as_str),
        Some("bob/42-refunds")
    );
    assert!(
        Cli::try_parse_from(["yw", "claim", "review", "42", "--head", "bob/42-refunds"]).is_err(),
        "a head needs the pull request it is the head of"
    );
    let Invocation::Service(Command::Claim(narrow)) = Cli::try_parse_from([
        "yw",
        "claim",
        "narrow",
        "42",
        "--area",
        "billing",
        "--area",
        "api:search",
    ])
    .unwrap()
    .command
    else {
        panic!("not a claim");
    };
    let Some(ClaimAction::Narrow(narrow)) = narrow.action else {
        panic!("not a narrowing");
    };
    assert_eq!(narrow.key.to_string(), "42");
    assert_eq!(narrow.areas, ["billing", "api:search"]);
    assert!(Cli::try_parse_from(["yw", "claim", "narrow", "42"]).is_err());
    assert!(Cli::try_parse_from(["yw", "claim"]).is_err());
    assert!(Cli::try_parse_from(["yw", "claim", "review", "42"]).is_err());
    assert!(Cli::try_parse_from(["yw", "claim", "review", "42", "--pr", "acme/api"]).is_err());
    assert!(Cli::try_parse_from(["yw", "release", "not a key"]).is_err());
    assert!(Cli::try_parse_from(["yw", "thread", "0"]).is_err());
}
