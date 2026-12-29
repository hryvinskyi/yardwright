//! The commands that runs execute on a machine, changed by whoever has the code of its terminal.

use super::*;

/// The ask to have the commands be `wanted`, by a person who was shown those that `seen` tells and who
/// makes the change `despite` these runs.
fn wish(key: &str, seen: &Value, wanted: &Value, despite: &[&str]) -> String {
    let ask = json!({
        "about": "commands", "want": "change", "key": key, "seen": seen, "wanted": wanted,
        "despite": despite,
    });
    ask.to_string()
}

impl Page<'_> {
    /// What tells the commands as they are now.
    fn seen(&self) -> Value {
        self.reads()["commands"]["stands"]["digest"].clone()
    }

    /// The answer to somebody who just read the commands and wants them to be these.
    fn changes(&self, key: &str, wanted: &Value, despite: &[&str]) -> Value {
        let told = self.asks(&wish(key, &self.seen(), wanted, despite));
        told["commands"].clone()
    }
}

/// The one check of the file, made of the one that is there.
fn check(name: &str, command: &str) -> Value {
    json!({"checks": [{"was": 0, "name": name, "command": command}]})
}

fn says(lab: &Lab) -> String {
    fs::read_to_string(settings(lab)).unwrap()
}

/// The refusal of a change that these runs are in the way of.
fn at_work_are(runs: &[(&str, &str)]) -> Value {
    let mut runs = runs.to_vec();
    runs.sort_unstable();
    let runs = runs
        .iter()
        .map(|(run, why)| json!({"run": run, "why": why}));
    json!({"refused": {"runs_at_work": {"runs": runs.collect::<Vec<_>>()}}})
}

#[test]
fn a_change_is_made_once_in_the_file_and_the_terminal_names_its_part_and_no_command() {
    let lab = lab(true);
    let before = format!(
        "[run]\nbase = \"main\"\nimplementer = \"claude-code\"\n\n# What proves the books.\n\
         [[run.checks]]\nname = \"ledger\"\ncommand = \"{COMMAND}\" # the slow one\n"
    );
    fs::write(settings(&lab), &before).unwrap();
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let seen = page.seen();
    let wanted = check("ledger", "./scripts/check --all");
    let (number, ask) = page.sealed(&wish("commands-1", &seen, &wanted, &[]));
    let told = page.opened(&number, &answer(&browser, &ask));
    let stands = &told["commands"]["stands"];
    let command = &stands["checks"]["rows"][0]["command"];
    assert_eq!(command, "./scripts/check --all", "{told}");
    assert_eq!(stands["made"], json!(["commands-1"]), "{told}");
    assert_eq!(says(&lab), before.replace(COMMAND, "./scripts/check --all"));
    let line = listener.says("changed from the browser");
    assert!(line.contains(": checks. "), "{line}");
    for command in ["blue-heron", "--all"] {
        assert!(!listener.printed().contains(command), "{command}");
    }

    // The person puts their file back. The same ask again leaves it so, and so does the same change in
    // an ask of its own, as of a page whose answer was lost.
    fs::write(settings(&lab), &before).unwrap();
    assert_eq!(page.opened(&number, &answer(&browser, &ask)), told);
    let again = page.asks(&wish("commands-1", &seen, &wanted, &[]));
    assert_eq!(again["commands"]["stands"]["digest"], seen, "{again}");
    assert_eq!(says(&lab), before);
    let made = settings(&lab).with_file_name("run.toml.changes");
    assert_eq!(fs::read_to_string(made).unwrap(), "commands-1\n");
}

#[test]
fn a_run_at_work_is_in_the_way_of_what_it_compares_and_of_a_key_that_its_yw_does_not_know() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let works = at_work(&lab, &lab.item(251, "Round the bill"));
    let before = says(&lab);
    let (_listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let compares = at_work_are(&[(&works, "compares")]);
    assert_eq!(page.changes("c-1", &check("tests", "true"), &[]), compares);

    let journal = fs::read_to_string(lab.journal(&works)).unwrap();
    without_mark(&lab, &works, "knows_copy_and_clean_up");
    let copies = |file: &str| json!({"copy": [{"was": null, "text": file}]});
    let older = at_work_are(&[(&works, "led_by_an_older_yw")]);
    let ledger = copies("config/ledger.toml");
    assert_eq!(page.changes("c-2", &ledger, &[]), older);
    assert_eq!(says(&lab), before);

    fs::write(lab.journal(&works), journal).unwrap();
    let copied = |told: &Value| told["stands"]["copy"]["rows"].clone();
    let told = page.changes("c-3", &ledger, &[]);
    assert_eq!(copied(&told), json!(["config/ledger.toml"]), "{told}");
    // Its yw cannot read the file as it is, and another path makes that no worse.
    without_mark(&lab, &works, "knows_copy_and_clean_up");
    let told = page.changes("c-4", &copies("config/books.toml"), &[]);
    assert_eq!(copied(&told), json!(["config/books.toml"]), "{told}");
}

#[test]
fn a_change_made_despite_the_runs_it_names_keeps_them_from_going_on_until_it_is_taken_back() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let item = lab.item(252, "Skip refunds of zero");
    fs::write(lab.bin.join("crash-review"), "").unwrap();
    let cut_off = lab.yw(&["run", &item]);
    assert!(!cut_off.status.success(), "{}", text(&cut_off.stdout));
    let cut_off = Lab::key(&cut_off);
    let before = says(&lab);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let usual = page.reads()["commands"]["stands"]["checks"]["rows"][0]["command"].clone();
    let other = check("tests", "true");
    let first = at_work_are(&[(&cut_off, "compares")]);
    assert_eq!(page.changes("d-1", &other, &[]), first);

    // Another run began since the person was told of the first.
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let asks = Lab::key(&lab.yw(&["run", &lab.item(253, "Round the bill")]));
    let both = at_work_are(&[(&cut_off, "compares"), (&asks, "compares")]);
    assert_eq!(page.changes("d-2", &other, &[&cut_off]), both);
    assert_eq!(says(&lab), before);

    let runs = [cut_off.as_str(), &asks];
    let told = page.changes("d-3", &other, &runs);
    assert_eq!(told["stands"]["made"], json!(["d-3"]), "{told}");
    let line = listener.says("changed from the browser");
    for words in [&cut_off, &asks, "publishes nothing", "goes on once"] {
        assert!(line.contains(words), "{words}: {line}");
    }
    let resumed = lab.yw(&["run", "resume", &cut_off]);
    assert!(!resumed.status.success(), "{}", text(&resumed.stdout));
    let why = text(&resumed.stderr);
    assert!(why.contains("Restore its original run settings"), "{why}");
    assert_eq!(lab.creates(), 0);
    let work = format!("{}:refund.rs", lab.branch(&item));
    assert!(git(&lab.api, &["show", &work]).contains("skip_zero"));

    // It gives both runs back what they began with, and so is in the way of neither.
    let told = page.changes("d-4", &check("tests", usual.as_str().unwrap()), &[]);
    assert!(told["stands"].is_object(), "{told}");
    let mut lines = Vec::new();
    until("the terminal tells of the second change", || {
        let printed = listener.printed().clone();
        let told = printed
            .lines()
            .filter(|line| line.contains("changed from the browser"));
        lines = told.map(str::to_owned).collect();
        lines.len() == 2
    });
    assert!(runs.iter().all(|run| !lines[1].contains(run)), "{lines:?}");
    // A yw from before these keys of the settings led it until now.
    let marks = [
        "knows_copy_and_clean_up",
        "knows_environment_and_tool_servers",
    ];
    for mark in marks {
        without_mark(&lab, &cut_off, mark);
    }
    let resumed = lab.yw(&["run", "resume", &cut_off]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.creates(), 1);
    let record: Value = serde_json::from_slice(&fs::read(lab.journal(&cut_off)).unwrap()).unwrap();
    for mark in marks {
        assert_eq!(record[mark], true, "{mark}");
    }
}

#[test]
fn a_change_that_cannot_be_made_is_refused_with_what_is_in_its_way() {
    let lab = lab(true);
    with_the_command(&lab);
    let before = says(&lab);
    let (mut listener, code) = taking_commands(&lab);
    let browser = browser(&lab);
    let page = Page::typed(&browser, &code);
    let field = json!({
        "place": {"part": "checks", "row": 0, "field": "command"}, "why": "empty",
    });
    let refused = page.changes("e-1", &check("ledger", ""), &[]);
    assert_eq!(refused, json!({"refused": {"field": field}}));
    assert_eq!(says(&lab), before);

    let seen = page.seen();
    let by_hand = before.replace(COMMAND, "./scripts/check --quick");
    fs::write(settings(&lab), &by_hand).unwrap();
    let other = check("ledger", "true");
    let refused = page.asks(&wish("e-2", &seen, &other, &[]));
    let stands = &page.reads()["commands"]["stands"];
    assert_eq!(refused["commands"]["refused"]["changed"], *stands);
    assert_eq!(says(&lab), by_hand);

    let elsewhere = settings(&lab).with_file_name("elsewhere.toml");
    fs::rename(settings(&lab), &elsewhere).unwrap();
    symlink(&elsewhere, settings(&lab)).unwrap();
    let refused = page.changes("e-3", &other, &[]);
    assert_eq!(refused, json!({"refused": "linked"}));
    assert_eq!(fs::read_link(settings(&lab)).unwrap(), elsewhere);
    assert_eq!(says(&lab), by_hand);
    fs::remove_file(settings(&lab)).unwrap();

    // Only the last refusal is news at the terminal, which alone says the reason for it.
    assert!(!listener.printed().contains("from the browser, and was not"));
    let mixed = before.replacen('\n', "\r\n", 1);
    fs::write(settings(&lab), &mixed).unwrap();
    let refused = page.changes("e-4", &other, &[]);
    assert_eq!(refused, json!({"refused": "not_written"}));
    let line = listener.says("from the browser, and was not");
    assert!(line.contains("ends some of its lines"), "{line}");
    assert!(!listener.printed().contains("blue-heron"));
    assert_eq!(says(&lab), mixed);
}
