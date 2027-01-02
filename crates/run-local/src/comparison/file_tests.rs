use yw_domain::run::copied::CopiedPath;

use super::*;

const BEGUN: &str = "4f0c4f0c4f0c4f0c4f0c4f0c4f0c4f0c4f0c4f0c";
const SOLVED: &str = "9a1b9a1b9a1b9a1b9a1b9a1b9a1b9a1b9a1b9a1b";
const SHARED: &str = "[[run.checks]]\nname = \"build\"\ncommand = \"make\"\n";

/// A file with two configurations and one task, which says no more than it has to.
fn least() -> String {
    format!(
        "contract = 1\ntitle = \"A quicker model\"\nsettings = \"../../run.toml\"\nattempts = 3\n\
         budget_usd = 60\n\
         [[configurations]]\nname = \"now\"\n\
         [[configurations]]\nname = \"quick\"\n\
         [[tasks]]\nname = \"round\"\nat = \"{BEGUN}\"\ntitle = \"Round each line\"\ntext = \"round.md\"\n\
         [tasks.accept]\nchecks = [{{ name = \"hidden\", command = \"make hidden\" }}]\n"
    )
}

/// The file with this `text`, which lies in a folder of its own.
fn read(text: &str) -> Result<ComparisonFile, ComparisonError> {
    ComparisonFile::parse(text, Path::new("/comparisons/quick"))
}

/// Why the file is refused in which `one` text stands in the place of another.
fn refused(one: &str, other: &str) -> String {
    let file = least();
    assert_eq!(file.matches(one).count(), 1, "{one}");
    let compared = read(&file.replace(one, other));
    let compared = compared.and_then(|file| file.over(SHARED));
    compared.unwrap_err().to_string()
}

#[test]
fn a_comparison_has_what_the_file_says_and_the_usual_where_it_says_nothing() {
    let least = read(&least()).ok().unwrap();
    assert_eq!(
        least.settings(),
        Path::new("/comparisons/quick/../../run.toml")
    );
    let compared = least.over(SHARED).unwrap();
    assert_eq!(compared.title.as_str(), "A quicker model");
    assert_eq!(compared.plan.turns(), 3);
    assert_eq!(compared.plan.budget(), Money::from_micros(60_000_000));
    let limits = compared.plan.configurations().iter();
    let limits: Vec<_> = limits
        .map(|one| (one.name.as_str(), one.limit.micros()))
        .collect();
    assert_eq!(limits, [("now", 10_000_000), ("quick", 10_000_000)]);
    let usual = &compared.configurations[1];
    assert_eq!(usual.pipeline, PipelineName::feature());
    assert!(usual.differences.is_empty(), "{:?}", usual.differences);
    let command = |name: &str, command: &str| CheckCommand {
        name: name.to_owned(),
        command: command.to_owned(),
        on: None,
    };
    let mut task = KnownTask {
        name: Name::parse("round").unwrap(),
        at: CommitSha::parse(BEGUN).unwrap(),
        title: Title::parse("Round each line").unwrap(),
        text: "/comparisons/quick/round.md".into(),
        known: None,
        solved_by: None,
        accept: Acceptance {
            files: None,
            keep: CopiedPaths::default(),
            time: Duration::from_secs(10 * 60),
            checks: vec![command("hidden", "make hidden")],
        },
    };
    assert_eq!(compared.tasks, [task.clone()]);

    let whole = self::least().replace(
        "[tasks.accept]\n",
        &format!(
            "known = \"round/known\"\nsolved_by = \"{SOLVED}\"\n[tasks.accept]\nfiles = \"round/accept\"\n\
             keep = [\"Makefile\"]\ntime = \"3m\"\n"
        ),
    );
    let compared = read(&whole).and_then(|file| file.over(SHARED));
    task.known = Some("/comparisons/quick/round/known".into());
    task.solved_by = Some(CommitSha::parse(SOLVED).unwrap());
    task.accept.files = Some("/comparisons/quick/round/accept".into());
    task.accept.keep = CopiedPaths::try_from(vec!["Makefile".to_owned()]).unwrap();
    task.accept.time = Duration::from_secs(3 * 60);
    assert_eq!(compared.unwrap().tasks, [task]);
}

#[test]
fn a_file_that_nothing_can_be_compared_by_is_refused_with_the_place_and_the_reason() {
    let short = format!("at = \"{BEGUN}\"");
    for (one, other, place, why) in [
        ("contract = 1\n", "", "", "contract is required"),
        (
            "contract = 1",
            "contract = 2\nnew = 1",
            "contract 2",
            "knows contract 1",
        ),
        (
            "attempts = 3",
            "attempts = 3\nturns = 3",
            "line 5",
            "unknown field `turns`",
        ),
        (
            "name = \"quick\"",
            "name = \"quick\"\nmodel = \"quick\"",
            "line 10",
            "unknown field `model`",
        ),
        (
            "text = \"round.md\"",
            "text = \"round.md\"\nchecks = []",
            "line 15",
            "unknown field `checks`",
        ),
        (
            "text = \"round.md\"",
            "text = \" \"",
            "line 14",
            "a path cannot be empty",
        ),
        (&short, "at = \"4f0c4f0c\"", "line 12", "named in full"),
        (
            "budget_usd = 60",
            "budget_usd = nan",
            "budget_usd",
            "above zero",
        ),
        (
            "budget_usd = 60",
            "budget_usd = 0",
            "budget_usd",
            "above zero",
        ),
        (
            "budget_usd = 60",
            "budget_usd = 9.5",
            "`now`",
            "more than the whole comparison",
        ),
        ("attempts = 3", "attempts = 0", "task", "1 to 10 times"),
        (
            "[[configurations]]\nname = \"quick\"\n",
            "",
            "configurations",
            "has 1",
        ),
        (
            "name = \"quick\"",
            "name = \"now\"",
            "`now`",
            "two configurations",
        ),
        (
            "[tasks.accept]\n",
            "[tasks.accept]\ntime = \"0m\"\n",
            "line 16",
            "above zero",
        ),
        (
            "{ name = \"hidden\", command = \"make hidden\" }",
            "",
            "`round`",
            "names no check",
        ),
        (
            "command = \"make hidden\"",
            "command = \" \"",
            "`round`",
            "a name and a command",
        ),
        (
            "\"make hidden\" }",
            "\"make\" }, { name = \"hidden\", command = \"make hidden\" }",
            "`round`",
            "two checks are called `hidden`",
        ),
    ] {
        let said = refused(one, other);
        assert!(
            said.contains(place) && said.contains(why),
            "{other}: {said}"
        );
    }
    let twice = least();
    let (_, task) = twice.split_once("[[tasks]]").unwrap();
    let twice = read(&format!("{twice}[[tasks]]{task}"));
    let twice = twice.and_then(|file| file.over(SHARED));
    assert_eq!(
        twice.unwrap_err().to_string(),
        "two tasks are called `round`"
    );
}

#[test]
fn shared_settings_that_no_run_could_follow_are_told_apart_from_those_of_a_configuration() {
    let shared = |text: &str| {
        let file = read(&least()).ok().unwrap();
        file.over(text).unwrap_err().to_string()
    };
    let said = shared("[run]\nrounds = 1\n");
    assert!(
        said.starts_with("the settings that all configurations share: run: checks"),
        "{said}"
    );
    let lent = "[[run.extensions]]\nmanifest = '/opt/places/extension.toml'\n\
        [[run.executors]]\nname = 'php'\nextension = 'example.places'\n\
        [[run.prepare]]\nname = 'install'\ncommand = 'true'\non = 'php'\n";
    let said = shared(&format!("{SHARED}\n{lent}"));
    assert!(said.contains("'install' run on an executor"), "{said}");
    let said = refused(
        "name = \"quick\"",
        "name = \"quick\"\nrun = { rounds = 1, time = \"soon\" }",
    );
    assert!(
        said.starts_with("the configuration `quick`: run: time 'soon'"),
        "{said}"
    );
}

#[test]
fn what_is_judged_as_it_was_lies_in_the_tree() {
    let kept = |path: &str| {
        refused(
            "[tasks.accept]\n",
            &format!("[tasks.accept]\nkeep = [\"{path}\"]\n"),
        )
    };
    for path in ["../Makefile", "/etc/hosts", ".git/config"] {
        assert!(CopiedPath::parse(path).is_err());
        let said = kept(path);
        assert!(said.contains("line 16") && said.contains(path), "{said}");
    }
}
