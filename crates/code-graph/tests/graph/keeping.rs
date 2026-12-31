//! What is kept between two questions, and what is given up.

use std::sync::Arc;

use yw_code_graph::ports::Program;
use yw_code_graph::{Asking, View};
use yw_code_model::adapter::Operation;
use yw_code_model::answer::Found;

use crate::builds::{Build, DEFINITION, UTF8, document, occurrence};
use crate::hosts::{Play, hosted, program, read};
use crate::support::{Checkout, changes, roots, uses};

#[test]
fn only_what_changed_is_parsed_and_callers_follow_it() {
    let checkout = Checkout::of(&[("caller.php", "<?php\nfunction run() { send(); }\n")]);
    let synchronise = || {
        let did = checkout.graph.synchronise(&View::Working).unwrap().did;
        (did.parsed, did.reused, did.removed)
    };
    let calls = |path: &str| format!("caller.php#run calls {path}#send");
    assert_eq!(synchronise(), (1, 0, 0));
    assert_eq!(roots(&checkout.explore("send()")), [""; 0]);

    checkout.write("a.php", "<?php\nfunction send() {}\n");
    assert_eq!(synchronise(), (1, 1, 0));
    assert_eq!(uses(&checkout.explore("send()")), [calls("a.php")]);

    // With a second one the call may lead to either, and is proven for none.
    checkout.write("b.php", "<?php\nfunction send() {}\n");
    assert_eq!(checkout.explore("send()").found(), Found::Ambiguous);
    let may = "caller.php#run may call a.php#send";
    assert_eq!(uses(&checkout.explore("a.php#send")), [may]);

    checkout.remove("a.php");
    assert_eq!(synchronise(), (0, 2, 1));
    let warm = checkout.explore("send()");
    assert_eq!(uses(&warm), [calls("b.php")]);
    assert_eq!(
        checkout.graph.rebuild(&View::Working).unwrap().did.parsed,
        2
    );
    let anew = checkout.explore("send()");
    assert_eq!(anew.result, warm.result);
    assert_eq!(anew.actual.snapshot, warm.actual.snapshot);
}

#[test]
fn a_name_follows_the_programs_that_take_its_file_in() {
    let checkout = Checkout::of(&[
        ("Cargo.toml", "[package]\nname = \"mail\"\n"),
        ("tests/helper.rs", "pub fn go() { crate::parts::own(); }\n"),
        ("tests/parts.rs", "pub fn own() {}\n"),
        ("tests-old/smoke.rs", "mod helper;\nmod parts;\n"),
    ]);
    let led = || uses(&checkout.explore("tests/parts.rs#own"));
    let call = ["tests/helper.rs#go calls tests/parts.rs#own"];
    let declares = "mod helper;\nmod parts;\n";
    assert_eq!(led(), [""; 0]);
    checkout.write("tests/smoke.rs", declares);
    assert_eq!(led(), call, "another file declares it");
    checkout.write("tests/smoke.rs", "mod parts;\n");
    assert_eq!(led(), [""; 0], "that file does so no longer");
    checkout.write("tests/smoke.rs", declares);
    assert_eq!(led(), call);
    checkout.remove("tests/smoke.rs");
    assert_eq!(led(), [""; 0], "that file is gone");
}

#[test]
fn pruning_keeps_one_view() {
    let checkout = Checkout::of(&[("code.php", "<?php\nfunction send() {}\n")]);
    let revision = View::Revision(checkout.commit());
    for view in [&View::Working, &View::Staged, &revision] {
        checkout.graph.synchronise(view).unwrap();
    }

    let left = checkout.graph.prune(&revision).unwrap().kept;
    assert_eq!(left.files, 1);
    let kept = |view: &View| checkout.graph.status(view).unwrap().kept.is_some();
    assert_eq!(
        [&revision, &View::Working, &View::Staged].map(kept),
        [true, false, false]
    );
    assert_eq!(roots(&checkout.explore("send()")), ["code.php#send"]);
}

#[test]
fn of_the_commits_the_last_eight_are_kept_and_the_one_that_a_build_spoke_of_under_the_files() {
    let (api, client) = (
        "<?php\nfunction send() {}\n",
        "<?php\nfunction run() { deliver(); }\n",
    );
    let checkout = Checkout::of(&[("api.php", api), ("client.php", client)]);
    let commits: Vec<_> = (0..10)
        .map(|round| {
            checkout.write("round.txt", &round.to_string());
            checkout.commit()
        })
        .collect();
    let ask = |commit: &String| {
        let answer = checkout.explore_in(&View::Revision(commit.clone()), "send()");
        assert_eq!(roots(&answer), ["api.php#send"]);
    };
    let (under, earlier) = commits.split_last().unwrap();
    let send = occurrence(api, "send", 0, UTF8, "api/send", DEFINITION);
    let call = occurrence(client, "deliver", 0, UTF8, "api/send", 0);
    let documents = [
        document("api.php", UTF8, vec![send]),
        document("client.php", UTF8, vec![call]),
    ];
    let build = Build::new(&checkout, "debug", under, &documents);
    build.import(&checkout).unwrap();
    let (last, first) = earlier.split_last().unwrap();
    for commit in first {
        ask(commit);
    }
    // The first one is asked about once more, so that the second is now the one asked longest ago.
    ask(&first[0]);
    ask(last);

    let is_kept = |commit: &String| {
        let status = checkout.graph.status(&View::Revision(commit.clone()));
        status.unwrap().kept.is_some()
    };
    let kept: Vec<_> = commits.iter().map(is_kept).collect();
    let mut expected = [true; 10];
    expected[1] = false;
    assert_eq!(kept, expected);
    let local = checkout.explore("send()");
    assert_eq!(uses(&local), ["client.php#run calls api.php#send"]);
}

#[test]
fn a_commit_that_is_compared_with_stays_until_it_is_read_whatever_others_ask_meanwhile() {
    let mut ended = Vec::new();
    for (what, is_new_one_asked) in [("about kept commits", false), ("about a new one", true)] {
        let checkout = Checkout::new();
        let reader = Program {
            preferred: true,
            ..program("reader", &[Operation::Facts])
        };
        let programs = [reader];
        let (others, _) = hosted(&checkout, &programs, &Play::default());
        let commits: Vec<_> = (0..10)
            .map(|round| {
                let text = format!("<?php\nfunction send() {{ return {round}; }}\n");
                checkout.write("api.php", &text);
                let commit = checkout.commit();
                // The first one is not kept yet, and neither is the last.
                if (1..9).contains(&round) {
                    let view = View::Revision(commit.clone());
                    others.synchronise(&view).unwrap();
                }
                commit
            })
            .collect();
        let [early, base, between @ .., last] = commits.as_slice() else {
            panic!("{commits:?}");
        };
        let mut asked = between.to_vec();
        if is_new_one_asked {
            asked.push(early.clone());
        }
        let play = Play {
            // The base is up to date by now, and the last commit is being read.
            reads: Arc::new(move |root, file| {
                for commit in &asked {
                    others.synchronise(&View::Revision(commit.clone())).unwrap();
                }
                Ok(read(root, file))
            }),
            ..Play::default()
        };
        let (graph, log) = hosted(&checkout, &programs, &play);
        let answer = graph.impact(base, &View::Revision(last.clone()), &Asking::default());
        assert!(!log.lock().unwrap().is_empty(), "{what}: nobody asked");
        match answer.map(|answer| changes(&answer)) {
            Ok(changes) => assert_eq!(
                changes,
                ["body changed api.php#send -> api.php#send"],
                "{what}"
            ),
            Err(error) => ended.push(format!("{what}: {error:?}")),
        }
    }
    assert_eq!(ended, [""; 0]);
}

/// Has a file read as a pipe, and another process give up every commit after the reading began and before
/// it can end.
#[cfg(unix)]
fn read_while_commits_go<T>(
    checkout: &Checkout,
    file: &std::path::Path,
    read: impl FnOnce() -> yw_code_graph::Result<T>,
) -> yw_code_graph::Result<T> {
    use std::fs::{self, OpenOptions};
    use std::io::Write as _;
    use std::process::Command;
    use std::thread;

    use yw_code_graph::{Graph, Languages};

    let text = fs::read(file).unwrap();
    fs::remove_file(file).unwrap();
    assert!(Command::new("mkfifo").arg(file).status().unwrap().success());
    let cache = checkout.cache();
    let others = Graph::open(&checkout.root, Some(&cache), Languages::standard()).unwrap();
    let pipe = file.to_owned();
    let writing = thread::spawn(move || {
        // It is open as soon as somebody opened it for reading.
        let mut pipe = OpenOptions::new().write(true).open(pipe).unwrap();
        others.prune(&View::Working).unwrap();
        pipe.write_all(&text).unwrap();
    });
    let read = read()?;
    writing.join().unwrap();
    Ok(read)
}

#[cfg(unix)]
#[test]
fn what_a_build_hands_over_is_kept_though_others_give_the_commit_up_while_it_is_read() {
    use std::fs;

    use serde_json::json;

    use crate::builds::digest;

    let api = "<?php\nfunction send() {}\n";
    let checkout = Checkout::of(&[("api.php", api)]);
    let commit = checkout.commit();
    let send = occurrence(api, "send", 0, UTF8, "api/send", DEFINITION);
    let documents = [document("api.php", UTF8, vec![send])];
    let build = Build::new(&checkout, "debug", &commit, &documents);
    fs::write(&build.manifest, build.said.to_string()).unwrap();
    let index = read_while_commits_go(&checkout, &build.index, || {
        checkout.graph.import_scip(&build.index, &build.manifest)
    });
    let kept = || {
        let status = checkout.graph.status(&View::Revision(commit.clone()));
        let kept = status.unwrap().kept;
        kept.map(|kept| (kept.witnesses.len(), kept.reports.len()))
    };
    let of_the_index = (index.map(|_| ()).map_err(|error| error.to_string()), kept());

    let text = "SF:api.php\nFN:2,send\nFNDA:1,send\nend_of_record\n";
    let said = json!({
        "revision": commit, "build": "debug", "tool": "counter", "version": "1",
        "sha256": digest(text.as_bytes()),
    });
    let at = |name: &str| checkout.temp.path().join(name);
    let (report, manifest) = (at("report.info"), at("report.json"));
    fs::write(&report, text).unwrap();
    fs::write(&manifest, said.to_string()).unwrap();
    let observed = read_while_commits_go(&checkout, &report, || {
        checkout.graph.import_coverage(&report, &manifest)
    });
    let runs = observed.map(|observed| observed.runs);
    let of_the_report = (runs.map_err(|error| error.to_string()), kept());

    // What the index said went with the commit, before the report was read to its end.
    assert_eq!(
        (of_the_index, of_the_report),
        ((Ok(()), Some((1, 0))), (Ok(1), Some((0, 1))))
    );
}

#[test]
fn a_status_of_nothing_kept_makes_nothing() {
    let checkout = Checkout::of(&[("code.php", "<?php\nfunction send() {}\n")]);
    let status = checkout.graph.status(&View::Working).unwrap();
    assert!(status.kept.is_none() && !status.current);
    assert!(!checkout.cache().exists());
}
