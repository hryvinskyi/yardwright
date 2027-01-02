//! `yw run pipelines`: what a run in a checkout can follow, and where its run settings lead.

use std::fs;
use std::process::{Command, Output};

use serde_json::json as fields;

use crate::support::{API_REMOTE, json, make_checkout, status, text, write};

const QUICK: &str = "contract = 1\ntitle = \"No review\"\n\
    [[steps]]\nname = \"write\"\ndoes = \"work\"\n\
    [[steps]]\nname = \"checks\"\ndoes = \"checks\"\n";

const SORTED: &str = "contract = 2\ntitle = \"Sorted first\"\n\
    [[steps]]\nname = \"triage\"\ndoes = \"answer\"\ninstructions = \"Say what it is.\"\n\
    outcomes = [\"bug\", \"slow\", \"question\"]\n\
    [[steps]]\nname = \"fix\"\ndoes = \"work\"\nwhen = { triage = [\"bug\", \"slow\"] }\n\
    [[steps]]\nname = \"checks\"\ndoes = \"checks\"\nwhen = { triage = [\"bug\", \"slow\"] }\n\
    [[steps]]\nname = \"links\"\ndoes = \"checks\"\nrun = [{ name = \"links\", command = \"true\" }]\n\
    when = { triage = [\"bug\", \"slow\"] }\n\
    [[steps]]\nname = \"review\"\ndoes = \"review\"\nbeside = true\n\
    when = { triage = [\"bug\", \"slow\"] }\n";

const DECIDED: &str = "contract = 2\ntitle = \"You decide\"\n\
    [[steps]]\nname = \"look\"\ndoes = \"answer\"\ninstructions = \"Say what is wrong.\"\n\
    [[steps]]\nname = \"way\"\ndoes = \"decision\"\nquestion = \"Mend it?\"\noutcomes = [\"mend\", \"tell\"]\n\
    [[steps]]\nname = \"fix\"\ndoes = \"work\"\nwhen = { way = [\"mend\"] }\n\
    [[steps]]\nname = \"checks\"\ndoes = \"checks\"\nattempts = 3\nwhen = { way = [\"mend\"] }\n\
    [[steps]]\nname = \"style\"\ndoes = \"checks\"\nrun = [{ name = \"style\", command = \"true\" }]\n\
    when_changed = [\"web/**\", \"*.css\"]\nwhen = { way = [\"mend\"] }\n";

#[test]
fn every_pipeline_is_listed_and_where_the_settings_lead_with_why_one_cannot_be_followed() {
    let place = tempfile::tempdir().unwrap();
    let api = place.path().join("api");
    // Nobody is signed in, no server answers there, and no `gh` is on the path.
    make_checkout(&api, "http://127.0.0.1:9", "acme", Some("api"), API_REMOTE);
    let yw = |args: &[&str]| -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(&api)
            .env_clear()
            .env("HOME", place.path());
        command.args(args).output().unwrap()
    };
    write(&api, ".git/yw/pipelines/quick.toml", QUICK);
    let unjudged = QUICK.replace("does = \"checks\"", "does = \"review\"");
    write(&api, ".git/yw/pipelines/unjudged.toml", &unjudged);
    write(&api, ".git/yw/pipelines/sorted.toml", SORTED);
    write(&api, ".git/yw/pipelines/decided.toml", DECIDED);

    let own_plan = ".git/yw/pipelines/plan-first.toml";
    write(&api, own_plan, QUICK);

    let unset = yw(&["--json", "run", "pipelines"]);
    assert_eq!(status(&unset), 0);
    let unset = json(&unset);
    let files = unset["pipelines"].as_array().unwrap().iter();
    let files: Vec<_> = files.map(|pipeline| pipeline["file"].as_str()).collect();
    let described = [
        "decided.toml",
        "plan-first.toml",
        "quick.toml",
        "sorted.toml",
        "unjudged.toml",
    ]
    .map(Some);
    assert_eq!(files, [&[None], &described[..]].concat(), "{unset}");
    let why = unset["unusable_settings"].as_str().unwrap();
    assert!(why.contains("run.toml does not exist"), "{why}");

    fs::remove_file(api.join(own_plan)).unwrap();
    write(
        &api,
        ".git/yw/run.toml",
        "[run]\npipeline = 'quick'\n[[run.checks]]\nname = 'tests'\ncommand = 'true'\n\
         [[run.pipelines]]\nlabel = 'bug'\nuse = 'gone'\n",
    );
    let rule = "step 'write': a step of checks comes right after each step that does work";
    let listed = yw(&["--json", "run", "pipelines"]);
    assert_eq!(status(&listed), 0);
    let mut listed = json(&listed);
    let directory = listed["directory"].take();
    assert!(
        directory.as_str().unwrap().ends_with(".git/yw/pipelines"),
        "{directory}"
    );
    let step = |name: &str, does: &str| fields!({"name": name, "does": does});
    let when = fields!({"triage": ["bug", "slow"]});
    let mend = fields!({"way": ["mend"]});
    let sorted = |name: &str, does: &str| fields!({"name": name, "does": does, "when": when});
    assert_eq!(
        listed,
        fields!({
            "directory": null,
            "pipelines": [
                {
                    "name": "feature", "file": null, "unfit": null,
                    "title": "Work, the required checks and a review",
                    "steps": [step("work", "work"), step("checks", "checks"), step("review", "review")],
                },
                {
                    "name": "plan-first", "file": null, "unfit": null,
                    "title": "A plan you approve first",
                    "steps": [
                        step("plan", "answer"), step("agreed", "approval"), step("build", "work"),
                        step("checks", "checks"), step("review", "review"),
                    ],
                },
                {
                    "name": "decided", "file": "decided.toml", "unfit": null, "title": "You decide",
                    "steps": [
                        step("look", "answer"),
                        {
                            "name": "way", "does": "decision", "question": "Mend it?",
                            "outcomes": ["mend", "tell"],
                        },
                        {"name": "fix", "does": "work", "when": mend},
                        {"name": "checks", "does": "checks", "when": mend, "attempts": 3},
                        {
                            "name": "style", "does": "checks", "when": mend,
                            "when_changed": ["web/**", "*.css"],
                        },
                    ],
                },
                {
                    "name": "quick", "file": "quick.toml", "unfit": null, "title": "No review",
                    "steps": [step("write", "work"), step("checks", "checks")],
                },
                {
                    "name": "sorted", "file": "sorted.toml", "unfit": null, "title": "Sorted first",
                    "steps": [
                        {"name": "triage", "does": "answer", "outcomes": ["bug", "slow", "question"]},
                        sorted("fix", "work"), sorted("checks", "checks"), sorted("links", "checks"),
                        {"name": "review", "does": "review", "when": when, "beside": true},
                    ],
                },
                {
                    "name": "unjudged", "file": "unjudged.toml", "unfit": rule, "title": null,
                    "steps": [],
                },
            ],
            "rows": [
                {"label": "bug", "pipeline": "gone", "unfit": "there is no gone.toml"},
                {"label": null, "pipeline": "quick", "unfit": null},
            ],
            "unusable_settings": null,
        })
    );
    let listed = text(&yw(&["run", "pipelines"]).stdout);
    for part in [
        "work, checks, review",
        "quick: No review",
        "write (work), checks",
        "triage (answer), fix (work) when triage is bug or slow, checks when triage is bug or slow, \
         links (checks) when triage is bug or slow, review at the same time when triage is bug or slow\n",
        "look (answer), way (decision), fix (work) when way is mend, checks when way is mend at most 3 times, \
         style (checks) when way is mend for web/** and *.css\n",
        rule,
        "there is no gone.toml",
    ] {
        assert!(listed.contains(part), "{listed}");
    }
}

#[test]
fn a_pipeline_is_shown_with_its_ways_and_tried_without_a_run() {
    let place = tempfile::tempdir().unwrap();
    let api = place.path().join("api");
    make_checkout(&api, "http://127.0.0.1:9", "acme", Some("api"), API_REMOTE);
    write(&api, ".git/yw/pipelines/decided.toml", DECIDED);
    let yw = |args: &[&str]| -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(&api)
            .env_clear()
            .env("HOME", place.path());
        command
            .args(["run", "pipelines"])
            .args(args)
            .output()
            .unwrap()
    };
    let shown = text(&yw(&["show", "decided"]).stdout);
    for part in [
        "decided: You decide\nFrom ",
        "  1. look (answer)\n     Say what is wrong.\n",
        "     asks you: Mend it?\n     comes to mend or tell\n",
        "     style has to pass: true\n",
        "  when way is mend: look, way, fix, checks, style; ends with a pull request\n  \
         when way is tell: look, way; ends with its answer, and no pull request\n",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }

    let tried = text(
        &yw(&[
            "try",
            "decided",
            "--outcome",
            "way=mend",
            "--changed",
            "a.rs",
        ])
        .stdout,
    );
    assert_eq!(
        tried,
        "A run that follows decided\n  look (answer) taken\n  way (decision) taken, and waits for you\n  \
         fix (work) taken\n  checks (checks) taken\n  style (checks) left out: none of its files changed\n\
         It ends with a pull request.\n"
    );
    let open = text(&yw(&["try", "decided"]).stdout);
    for part in [
        "fix (work) not known: say what way comes to with --outcome\n",
        "What it ends with is not known yet.\n",
    ] {
        assert!(open.contains(part), "{part}: {open}");
    }
    let refused = yw(&["try", "decided", "--outcome", "way=sell"]);
    assert_eq!(status(&refused), 2);
    let why = text(&refused.stderr);
    assert!(
        why.contains("'way' comes to mend or tell, and not to 'sell'"),
        "{why}"
    );
}
