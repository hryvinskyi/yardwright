use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;

use serde::Deserialize;
use tempfile::TempDir;
use yw_extension::{
    Asking as _, CheckRequest, Finding, FoundComponent, LONGEST_ANSWER, Protocol, Setting, Settings,
};

use super::*;

const ID: &str = "7";

/// Work whose list names `names`, each with what is in it when it is in the folder.
struct Bench(TempDir);

impl Bench {
    fn new(files: &[(&[u8], Option<&str>)]) -> Self {
        let bench = Self(TempDir::new().unwrap());
        fs::create_dir_all(bench.0.path().join("work/src")).unwrap();
        let mut list = Vec::new();
        for (name, content) in files {
            list.extend_from_slice(name);
            list.push(0);
            if let Some(content) = content {
                let name = std::str::from_utf8(name).unwrap();
                fs::write(bench.0.path().join("work").join(name), content).unwrap();
            }
        }
        fs::write(bench.0.path().join("names"), list).unwrap();
        bench
    }

    /// What whoever asked reads when `judge` judges the work.
    fn told(
        &self,
        judge: impl FnOnce(&Work<'_>) -> Result<Verdict, Unjudged>,
    ) -> Result<Verdict, AnswerError> {
        let at = |name| self.0.path().join(name).to_str().unwrap().to_owned();
        let allow = Setting::Texts(vec!["MIT".to_owned()]);
        let request = CheckRequest {
            protocol: Protocol::SPOKEN[0],
            check: "licences".into(),
            tree: at("work").into(),
            commit: "0c3b287".into(),
            files: at("names").into(),
            settings: Cow::Owned(Settings::from([("allow".to_owned(), allow)])),
            seconds_left: 90,
            context: Cow::Owned(BTreeMap::new()),
        };
        let line = answered(request.line(ID).unwrap().as_bytes(), judge);
        CheckRequest::read(ID, line.as_bytes()).map(|answer| answer.verdict)
    }
}

fn passed(covered: impl Into<String>) -> Verdict {
    let covered = covered.into();
    Verdict::Passed { covered }
}

/// Reads every file whose name ends with `.rs`.
fn reads(work: &Work<'_>) -> Result<Verdict, Unjudged> {
    let mut read = Vec::new();
    for file in work.files().filter(|file| file.ends_with(".rs")) {
        read.extend(file.read()?);
    }
    Ok(passed(String::from_utf8(read).unwrap()))
}

#[test]
fn a_program_reads_the_files_of_the_work_and_the_settings_as_its_own_type() {
    #[derive(Deserialize)]
    struct Allowed {
        allow: Vec<String>,
    }
    let bench = Bench::new(&[
        (b"src/a b.rs", Some("one ")),
        ("ціна.rs".as_bytes(), Some("two ")),
        (b"notes.txt", None),
    ]);
    fs::write(bench.0.path().join("work/made.rs"), "not the work").unwrap();
    let told = bench.told(|work| {
        let settings: Allowed = work.settings()?;
        let Verdict::Passed { covered } = reads(work)? else {
            unreachable!()
        };
        Ok(passed(covered + &settings.allow.join(" ")))
    });
    assert_eq!(told, Ok(passed("one two MIT")));
}

#[test]
fn work_with_a_file_that_cannot_be_looked_at_is_not_judged() {
    for (name, why) in [
        (
            &b"src/gone.rs"[..],
            "The file 'src/gone.rs' is not in the folder.",
        ),
        (
            b"src/\xff.rs",
            "The name of the file 'src/\u{fffd}.rs' is not UTF-8.",
        ),
    ] {
        let bench = Bench::new(&[(b"a.rs", Some("a")), (name, None)]);
        assert_eq!(
            bench.told(reads),
            Ok(Verdict::Incomplete(why.to_owned())),
            "{why}"
        );
    }
}

#[cfg(unix)]
#[test]
fn a_file_behind_a_link_is_not_opened() {
    let bench = Bench::new(&[(b"a.rs", Some("a"))]);
    let at = |name: &str| bench.0.path().join(name);
    fs::create_dir(at("outside")).unwrap();
    fs::write(at("outside/b.rs"), "secret").unwrap();
    std::os::unix::fs::symlink(at("outside/b.rs"), at("work/b.rs")).unwrap();
    std::os::unix::fs::symlink(at("outside"), at("work/linked")).unwrap();
    for name in ["b.rs", "linked/b.rs"] {
        fs::write(at("names"), format!("a.rs\0{name}\0")).unwrap();
        let why = format!("The file '{name}' is a link, or lies behind one.");
        assert_eq!(bench.told(reads), Ok(Verdict::Incomplete(why)));
    }
}

#[test]
fn a_program_that_fails_never_lets_the_work_pass() {
    #[derive(Deserialize)]
    struct Another {
        limit: u32,
    }
    let bench = Bench::new(&[(b"src", None)]);
    let reason = |told: Result<Verdict, AnswerError>| match told {
        Ok(Verdict::Broken(reason)) => reason,
        other => panic!("{other:?}"),
    };
    let own = reason(bench.told(|_| Err(Unjudged::Broken("No list of licences.".to_owned()))));
    assert_eq!(own, "No list of licences.");
    let settings = reason(bench.told(|work| {
        let another: Another = work.settings()?;
        Ok(passed(another.limit.to_string()))
    }));
    assert!(settings.contains("missing field `limit`"), "{settings}");
    // It names a folder, which systems refuse to open or to read, each in words of its own.
    reason(bench.told(|work| {
        let files: Result<Vec<_>, _> = work.files().map(|file| file.read()).collect();
        Ok(passed(format!("{:?}", files?)))
    }));
    let nothing_said = reason(bench.told(|_| Ok(passed(" "))));
    assert!(nothing_said.contains("cannot be told"), "{nothing_said}");
    fs::remove_file(bench.0.path().join("names")).unwrap();
    let no_list = reason(bench.told(|_| Ok(passed("all"))));
    assert!(no_list.contains("list of the files"), "{no_list}");
}

#[test]
fn more_findings_than_an_answer_holds_are_told_as_far_as_they_fit_and_counted() {
    let bench = Bench::new(&[]);
    let finding = |number: usize| Finding {
        file: "src/a.rs".to_owned(),
        line: Some(1),
        rule: "licence".to_owned(),
        text: format!("{number}{}", "a".repeat(1000)),
    };
    let told = bench.told(|_| {
        Ok(Verdict::Violated {
            covered: "all".to_owned(),
            findings: (0..3000).map(finding).collect(),
        })
    });
    let Ok(Verdict::Violated { covered, findings }) = told else {
        panic!("{told:?}")
    };
    let first = findings.len();
    assert_eq!(
        covered,
        format!("all (these are the first {first} of 3000 findings)")
    );
    // Each takes a little more than its text of 1000 letters, and what is left holds no other.
    assert!((900..LONGEST_ANSWER / 1000).contains(&first), "{first}");
    assert!(findings.into_iter().eq((0..first).map(finding)));
}

#[test]
fn a_look_at_a_project_is_told_as_it_was_found_or_not_at_all() {
    let bench = Bench::new(&[(b"src/build.zig", Some("engine")), (b"notes.txt", None)]);
    let at = |name| bench.0.path().join(name).to_str().unwrap().to_owned();
    let request = DiscoverRequest {
        protocol: Protocol::SPOKEN[0],
        tree: at("work").into(),
        files: at("names").into(),
        seconds_left: 30,
    };
    let line = request.line(ID).unwrap();
    let look = |project: &Project<'_>| {
        let mut components = Vec::new();
        for file in project.files().filter(|file| file.ends_with("build.zig")) {
            let mut component = FoundComponent::new("zig", file.name()?);
            component.root = "src".to_owned();
            component.name = Some(String::from_utf8(file.read()?).unwrap());
            components.push(component);
        }
        let mut found = DiscoverAnswer::default();
        found.components = components;
        Ok(found)
    };
    let told = looked(line.as_bytes(), look).unwrap();
    let found = DiscoverRequest::read(ID, told.as_bytes()).unwrap();
    assert_eq!(found.components[0].name.as_deref(), Some("engine"));

    let failed = |look: fn(&Project<'_>) -> Result<DiscoverAnswer, Unjudged>| {
        let (why, told) = looked(line.as_bytes(), look).unwrap_err();
        let answer = DiscoverRequest::read(ID, told.as_bytes());
        assert_eq!(answer, Err(AnswerError::Refused(-32000)), "{why}");
        why
    };
    let own = failed(|_| Err(Unjudged::Broken("No list of builds.".to_owned())));
    assert_eq!(own, "No list of builds.");
    let untold = failed(|_| {
        let mut found = DiscoverAnswer::default();
        found
            .components
            .push(FoundComponent::new("c#", "build.zig"));
        Ok(found)
    });
    assert!(untold.contains("cannot be told"), "{untold}");
}

#[test]
fn what_is_no_request_is_refused_and_nothing_is_judged() {
    let line = answered(b"Hello\n", |_| unreachable!());
    let answer = CheckRequest::read(ID, line.as_bytes());
    assert_eq!(answer, Err(AnswerError::Refused(-32700)));
}
