//! What a person can want of the commands of a machine, how it travels, and which runs it stops.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use super::*;
use crate::run::RunKey;
use crate::run::copied::CopiedPathError;

fn row(was: Option<usize>, name: &str, command: &str) -> RowDraft {
    RowDraft {
        was,
        name: name.to_owned(),
        command: command.to_owned(),
    }
}

fn text(was: Option<usize>, text: &str) -> TextDraft {
    let text = text.to_owned();
    TextDraft { was, text }
}

/// Texts that are all new.
fn texts(rows: &[&str]) -> Option<Vec<TextDraft>> {
    Some(rows.iter().map(|row| text(None, row)).collect())
}

/// `count` rows, each of another name.
fn numbered(count: usize) -> Vec<RowDraft> {
    let rows = 0..count;
    rows.map(|at| row(None, &format!("check {at}"), "true"))
        .collect()
}

/// `count` texts, each another one.
fn letters(count: usize) -> Option<Vec<TextDraft>> {
    Some((0..count).map(|at| text(None, &format!("v{at}"))).collect())
}

fn checks(rows: Vec<RowDraft>) -> CommandsDraft {
    CommandsDraft {
        checks: Some(rows),
        ..CommandsDraft::default()
    }
}

/// A second row, below one that holds together.
fn second(was: Option<usize>, name: &str, command: &str) -> CommandsDraft {
    checks(vec![
        row(Some(0), "tests", "./scripts/check"),
        row(was, name, command),
    ])
}

fn commands(rows: Option<Vec<TextDraft>>) -> CommandsDraft {
    CommandsDraft {
        commands: rows,
        ..CommandsDraft::default()
    }
}

fn variables(rows: Option<Vec<TextDraft>>) -> CommandsDraft {
    CommandsDraft {
        variables: rows,
        ..CommandsDraft::default()
    }
}

fn copy(rows: Option<Vec<TextDraft>>) -> CommandsDraft {
    CommandsDraft {
        copy: rows,
        ..CommandsDraft::default()
    }
}

#[test]
fn what_cannot_be_so_on_any_machine_is_named_by_its_part_row_and_field() {
    use CommandsFault::{Character, Empty, Long, Many, NoneLeft, Path, Twice, Was};
    use CommandsPart::{Checks, CleanUp, Commands, Copy, Variables};
    use RowField::{Command, Name};
    let named = |field| (Checks, Some(1), Some(field));
    let whole = |part| (part, None, None);
    let one_text = |part, row| (part, Some(row), None);
    let cases = [
        (second(None, "", "true"), named(Name), Empty),
        (second(None, " \u{a0}", "true"), named(Name), Empty),
        (second(None, &"é".repeat(61), "true"), named(Name), Long),
        (second(None, "lin\nt", "true"), named(Name), Character),
        (second(Some(1), "tests", "true"), named(Name), Twice),
        (second(None, "lint", ""), named(Command), Empty),
        (second(None, "lint", " \n "), named(Command), Empty),
        (second(None, "lint", &"é".repeat(501)), named(Command), Long),
        (
            second(None, "lint", "true\tfalse"),
            named(Command),
            Character,
        ),
        (second(Some(0), "lint", "true"), named(RowField::Was), Was),
        (checks(numbered(21)), whole(Checks), Many),
        (checks(vec![]), whole(Checks), NoneLeft),
        (
            CommandsDraft {
                clean_up: Some(vec![row(None, "", "true")]),
                ..CommandsDraft::default()
            },
            (CleanUp, Some(0), Some(Name)),
            Empty,
        ),
        (commands(texts(&["true", ""])), one_text(Commands, 1), Empty),
        (
            commands(texts(&["true\n"])),
            one_text(Commands, 0),
            Character,
        ),
        (
            commands(texts(&[&"a".repeat(201)])),
            one_text(Commands, 0),
            Long,
        ),
        (
            commands(texts(&["true", "false", "true"])),
            one_text(Commands, 2),
            Twice,
        ),
        (commands(letters(51)), whole(Commands), Many),
        (variables(texts(&[""])), one_text(Variables, 0), Empty),
        (
            variables(texts(&["HOME_1", "1_HOME"])),
            one_text(Variables, 1),
            Character,
        ),
        (
            variables(texts(&["DATABASE-URL"])),
            one_text(Variables, 0),
            Character,
        ),
        (
            variables(texts(&[&"a".repeat(101)])),
            one_text(Variables, 0),
            Long,
        ),
        (
            variables(texts(&["DATABASE_URL", "DATABASE_URL"])),
            one_text(Variables, 1),
            Twice,
        ),
        (variables(letters(51)), whole(Variables), Many),
        (
            variables(Some(vec![text(Some(0), "HOME_1"), text(Some(0), "HOME_2")])),
            (Variables, Some(1), Some(RowField::Was)),
            Was,
        ),
        (
            copy(texts(&["config", "/config"])),
            one_text(Copy, 1),
            Path(CopiedPathError::Absolute),
        ),
        (
            copy(texts(&["config", "fixtures", "config"])),
            one_text(Copy, 2),
            Twice,
        ),
        (copy(letters(51)), whole(Copy), Many),
    ];
    for (draft, (part, row, field), why) in cases {
        let place = CommandsPlace { part, row, field };
        let refused = Err(CommandsFieldRefused { place, why });
        assert_eq!(draft.parse(), refused, "{draft:?}");
    }
}

#[test]
fn what_reaches_the_bounds_and_no_further_is_wanted_as_it_was_typed() {
    let longest = "é".repeat(60);
    let command = format!("{}\n{}", "a".repeat(499), "b".repeat(500));
    let draft = CommandsDraft {
        prepare: Some(vec![]),
        checks: Some(vec![
            row(Some(1), &longest, &command),
            row(None, "lint", "true"),
        ]),
        before_push: Some(numbered(20)),
        clean_up: None,
        commands: texts(&[&"a".repeat(200), "true"]),
        variables: Some(vec![text(None, "_1"), text(Some(0), &"a".repeat(100))]),
        copy: letters(50),
    };
    let wanted = draft.parse().unwrap();
    let parts = wanted.parts();
    let WantedPart::Named(checks) = &parts[&CommandsPart::Checks] else {
        panic!("{parts:?}");
    };
    let checks: Vec<_> = checks
        .iter()
        .map(|row| (row.was, row.is.name(), row.is.command()))
        .collect();
    let typed = [
        (Some(1), longest.as_str(), command.as_str()),
        (None, "lint", "true"),
    ];
    assert_eq!(checks, typed);
    assert_eq!(parts[&CommandsPart::Prepare], WantedPart::Named(&[]));
    let variables = [(None, "_1".to_owned()), (Some(0), "a".repeat(100))];
    let variables = variables.map(|(was, is)| WantedRow { was, is });
    assert_eq!(
        parts[&CommandsPart::Variables],
        WantedPart::Texts(&variables)
    );
    assert!(!parts.contains_key(&CommandsPart::CleanUp), "{parts:?}");
    assert_eq!(parts.len(), 6);
}

/// `value` as it travels, once what is read of that is `value` again.
fn on_the_wire<T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(
    value: &T,
) -> Value {
    let told = serde_json::to_value(value).unwrap();
    assert_eq!(serde_json::from_value::<T>(told.clone()).unwrap(), *value);
    told
}

fn key(run: &str) -> RunKey {
    run.parse().unwrap()
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn an_ask_names_only_what_is_to_change() {
    let read = |gives_up| CommandsWant::Read { gives_up };
    assert_eq!(on_the_wire(&read(None)), json!({ "want": "read" }));
    let given_up = read(Some("change-1".parse().unwrap()));
    let told = json!({ "want": "read", "gives_up": "change-1" });
    assert_eq!(on_the_wire(&given_up), told);
    assert_eq!(
        serde_json::from_value::<CommandsWant>(told).unwrap(),
        given_up
    );

    let mut draft = second(None, "lint", "true");
    draft.variables = Some(vec![text(Some(1), "DATABASE_URL"), text(None, "REGION")]);
    draft.copy = texts(&[]);
    let change = |despite| CommandsWant::Change {
        key: "change-1".parse().unwrap(),
        seen: DIGEST.parse().unwrap(),
        wanted: Box::new(draft.clone()),
        despite,
    };
    let mut told = json!({
        "want": "change",
        "key": "change-1",
        "seen": DIGEST,
        "wanted": {
            "checks": [
                { "was": 0, "name": "tests", "command": "./scripts/check" },
                { "was": null, "name": "lint", "command": "true" },
            ],
            "variables": [
                { "was": 1, "text": "DATABASE_URL" },
                { "was": null, "text": "REGION" },
            ],
            "copy": [],
        },
    });
    assert_eq!(on_the_wire(&change(BTreeSet::new())), told);
    for part in ["checks", "variables"] {
        let unmarked = &mut told["wanted"][part][1];
        unmarked.as_object_mut().unwrap().remove("was");
    }
    let read = serde_json::from_value::<CommandsWant>(told.clone()).unwrap();
    assert_eq!(read, change(BTreeSet::new()));

    for place in ["", "/wanted", "/wanted/checks/0", "/wanted/variables/0"] {
        let mut more = told.clone();
        more.pointer_mut(place).unwrap()["views"] = json!([]);
        assert!(serde_json::from_value::<CommandsWant>(more).is_err());
    }
    let mut unread = told.clone();
    unread["seen"] = json!("0123456789abcdef");
    assert!(serde_json::from_value::<CommandsWant>(unread).is_err());
    let more = json!({ "want": "read", "wanted": {} });
    assert!(serde_json::from_value::<CommandsWant>(more).is_err());

    told["despite"] = json!(["r-1", "r-2"]);
    for part in ["checks", "variables"] {
        told["wanted"][part][1]["was"] = Value::Null;
    }
    let despite = BTreeSet::from([key("r-2"), key("r-1")]);
    assert_eq!(on_the_wire(&change(despite)), told);
}

fn standing() -> StandingCommands {
    let named = |rows: &[(&str, &str)]| {
        let rows = rows
            .iter()
            .map(|(name, command)| ((*name).to_owned(), (*command).to_owned()));
        StandingPart::Rows(NamedCommands::parse(rows.collect()).unwrap())
    };
    StandingCommands {
        says: MachineCommands {
            prepare: named(&[("dependencies", "./scripts/prepare")]),
            checks: named(&[("tests", "./scripts/check"), ("lint", "true")]),
            before_push: named(&[]),
            clean_up: StandingPart::InFile,
            commands: StandingPart::Rows(
                AllowedCommands::parse(vec!["./scripts/format".to_owned()]).unwrap(),
            ),
            variables: StandingPart::Rows(
                VariableNames::parse(vec!["DATABASE_URL".to_owned()]).unwrap(),
            ),
            copy: StandingPart::Rows(
                CopiedPaths::parse(vec!["config/local.toml".to_owned()]).unwrap(),
            ),
        },
        digest: DIGEST.parse().unwrap(),
        made: vec!["change-1".parse().unwrap()],
    }
}

#[test]
fn an_answer_says_each_part_by_its_rows_or_that_the_file_has_it() {
    let told = json!({
        "prepare": { "rows": [{ "name": "dependencies", "command": "./scripts/prepare" }] },
        "checks": { "rows": [
            { "name": "tests", "command": "./scripts/check" },
            { "name": "lint", "command": "true" },
        ] },
        "before_push": { "rows": [] },
        "clean_up": "in_file",
        "commands": { "rows": ["./scripts/format"] },
        "variables": { "rows": ["DATABASE_URL"] },
        "copy": { "rows": ["config/local.toml"] },
        "digest": DIGEST,
        "made": ["change-1"],
    });
    let stands = CommandsAnswer::Stands(Box::new(standing()));
    assert_eq!(on_the_wire(&stands), json!({ "stands": told }));
    let changed = CommandsRefusal::Changed(Box::new(standing()));
    assert_eq!(on_the_wire(&changed), json!({ "changed": told }));
}

#[test]
fn an_answer_that_shows_no_commands_says_why() {
    use CommandsAnswer::{Closed, Refused};
    for (closed, told) in [
        (CommandsClosed::NoFile, "no_file"),
        (CommandsClosed::Unusable, "unusable"),
    ] {
        assert_eq!(on_the_wire(&Closed(closed)), json!({ "closed": told }));
    }
    for (refusal, told) in [
        (CommandsRefusal::Linked, "linked"),
        (CommandsRefusal::NotWritten, "not_written"),
    ] {
        assert_eq!(on_the_wire(&Refused(refusal)), json!({ "refused": told }));
    }

    let field = |refused| on_the_wire(&CommandsRefusal::Field(refused));
    let empty = second(None, "lint", "").parse().unwrap_err();
    let place = json!({ "part": "checks", "row": 1, "field": "command" });
    let told = json!({ "field": { "place": place, "why": "empty" } });
    assert_eq!(field(empty), told);
    let gits_own = copy(texts(&[".git/config"])).parse().unwrap_err();
    let place = json!({ "part": "copy", "row": 0 });
    let told = json!({ "field": { "place": place, "why": { "path": "gits_own" } } });
    assert_eq!(field(gits_own), told);
    let in_file = CommandsFieldRefused::in_file(CommandsPart::BeforePush);
    let told = json!({ "field": { "place": { "part": "before_push" }, "why": "in_file" } });
    assert_eq!(field(in_file), told);
}

/// A page has words for each of them.
#[test]
fn every_rule_and_every_part_has_a_name_of_its_own() {
    use CommandsFault::{Character, Empty, InFile, Long, Many, NoneLeft, Twice, Was};
    for (why, name) in [
        (Empty, "empty"),
        (Long, "long"),
        (Character, "character"),
        (Twice, "twice"),
        (Many, "many"),
        (NoneLeft, "none_left"),
        (Was, "was"),
        (InFile, "in_file"),
    ] {
        assert_eq!(on_the_wire(&why), json!(name));
    }
    for (part, name) in CommandsPart::ALL.into_iter().zip([
        "prepare",
        "checks",
        "before_push",
        "clean_up",
        "commands",
        "variables",
        "copy",
    ]) {
        assert_eq!(on_the_wire(&part), json!(name));
        assert_eq!(part.as_str(), name);
    }
}

/// What a change does to the file.
fn change(parts: &[CommandsPart], new_keys: &[CommandsPart]) -> CommandsChange {
    CommandsChange {
        parts: parts.iter().copied().collect(),
        new_keys: new_keys.iter().copied().collect(),
    }
}

/// Two runs that are not over, the second one led by an older yw. Each began with other commands than
/// the file has after any change.
fn two_runs() -> UnfinishedRuns {
    let every = BTreeSet::from(CommandsPart::ALL);
    UnfinishedRuns {
        all: BTreeMap::from([(key("r-1"), every.clone()), (key("r-2"), every)]),
        led_by_an_older_yw: BTreeSet::from([key("r-2")]),
    }
}

/// What the refusal of a change names, when the person named the runs `despite`.
fn in_the_way(change: &CommandsChange, despite: &[&str]) -> Vec<(String, WhyInTheWay)> {
    let despite = despite.iter().map(|run| key(run)).collect();
    let runs = change.made_despite(&two_runs(), &despite).unwrap_err();
    let runs = runs.all().iter();
    runs.map(|(run, why)| (run.to_string(), *why)).collect()
}

#[test]
fn a_change_stands_in_the_way_of_the_runs_that_compare_it_or_cannot_read_it() {
    use CommandsPart::{BeforePush, Checks, CleanUp, Commands, Copy, Prepare, Variables};
    use WhyInTheWay::{Compares, LedByAnOlderYw};
    let (first, second) = ("r-1".to_owned(), "r-2".to_owned());
    for part in [Prepare, Checks, BeforePush, Commands, Variables] {
        // An older yw knows the key of each of them.
        for new_keys in [&[][..], &[part]] {
            let named = in_the_way(&change(&[part], new_keys), &[]);
            let all = [(first.clone(), Compares), (second.clone(), Compares)];
            assert_eq!(named, all, "{part:?}");
        }
    }
    for part in [CleanUp, Copy] {
        let known = change(&[part], &[]).made_despite(&two_runs(), &BTreeSet::new());
        assert_eq!(known, Ok(BTreeSet::new()), "{part:?}");
        let new = in_the_way(&change(&[part], &[part]), &[]);
        assert_eq!(new, [(second.clone(), LedByAnOlderYw)], "{part:?}");
    }
    let both = in_the_way(&change(&[Checks, Copy], &[Copy]), &[]);
    assert_eq!(both, [(first, Compares), (second, LedByAnOlderYw)]);

    // What a run began with that the file no longer says once the checks have changed.
    let nobody = BTreeSet::new();
    for (differs, is_in_the_way) in [
        (&[][..], false),
        (&[Copy, CleanUp], false),
        (&[Prepare], true),
    ] {
        let runs = UnfinishedRuns {
            all: BTreeMap::from([(key("r-1"), differs.iter().copied().collect())]),
            led_by_an_older_yw: BTreeSet::new(),
        };
        let made = change(&[Checks], &[]).made_despite(&runs, &nobody);
        assert_eq!(made.is_err(), is_in_the_way, "{differs:?}");
    }
}

#[test]
fn a_change_is_made_all_the_same_when_every_run_in_its_way_was_named() {
    let checks = change(&[CommandsPart::Checks], &[]);
    let runs = |runs: &[&str]| runs.iter().map(|run| key(run)).collect::<BTreeSet<_>>();
    let made = |despite: &[&str]| checks.made_despite(&two_runs(), &runs(despite));
    assert_eq!(made(&["r-1", "r-2"]), Ok(runs(&["r-1", "r-2"])));
    // One that ended since it was shown is in nobody's way.
    assert_eq!(made(&["r-1", "r-2", "r-3"]), Ok(runs(&["r-1", "r-2"])));
    assert_eq!(in_the_way(&checks, &["r-1", "r-3"]).len(), 2);

    let nobody = checks.made_despite(&UnfinishedRuns::default(), &BTreeSet::new());
    assert_eq!(nobody, Ok(BTreeSet::new()));
}

#[test]
fn a_refusal_for_runs_at_work_names_one_at_least() {
    let copy = change(
        &[CommandsPart::Checks, CommandsPart::Copy],
        &[CommandsPart::Copy],
    );
    let refused = copy.made_despite(&two_runs(), &BTreeSet::new());
    let refusal = CommandsRefusal::RunsAtWork(refused.unwrap_err());
    let told = json!({ "runs_at_work": { "runs": [
        { "run": "r-1", "why": "compares" },
        { "run": "r-2", "why": "led_by_an_older_yw" },
    ] } });
    assert_eq!(on_the_wire(&refusal), told);

    let twice = json!({ "run": "r-1", "why": "compares" });
    for runs in [json!([]), json!([twice, twice])] {
        let told = json!({ "runs": runs });
        assert!(serde_json::from_value::<RunsInTheWay>(told).is_err());
    }
}
