//! What the programs of a run printed, read in the browser and in a terminal of the run's machine.

use yw_domain::run::output::OutputNumber;
use yw_domain::run::step::RunStepBody;

use super::super::publication::tells_a_story;
use super::*;

/// What the machine that listens tells of the outputs of the run `key`, with this part of one.
fn outputs(browser: &Browser, key: &str, part: Value) -> Value {
    asked_of(browser, key, &json!({"want": "outputs", "part": part}))
}

#[test]
fn an_output_is_read_in_the_browser_while_its_program_works_and_once_it_was_stopped() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    write(&lab.bin, "prints-implement", "I read the bill.\n");
    let (item, _) = new_item(&lab, 220);
    let key = at_work(&lab, &item);
    let _listener = Listener::start(&lab, &[]);
    let browser = browser(&lab);

    let end_of = |number: u32| json!({"number": number, "place": "end"});
    let working = outputs(&browser, &key, end_of(1));
    let output = &working["outputs"][0];
    assert_eq!(
        (&output["number"], &output["end"]),
        (&json!(1), &Value::Null)
    );
    assert_eq!(output["stage"], "implementing");
    assert_eq!(working["part"]["text"], "I read the bill.\n");
    assert_eq!(outputs(&browser, &key, end_of(99))["part"], Value::Null);

    let stopped = lab.yw(&["run", "stop", &key]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    let ended = outputs(&browser, &key, Value::Null);
    assert_eq!(ended["outputs"][0]["end"], "stopped");
    assert_eq!(ended["part"], Value::Null);
}

#[test]
fn a_program_nobody_saw_end_is_over_while_the_run_goes_on() {
    let lab = lab(true);
    let _ends = Ends(&lab);
    let (item, _) = new_item(&lab, 222);
    let key = at_work(&lab, &item);
    let agent = lab.bin.join("agent");
    for pid in [lab.journal(&key).with_file_name("driver"), agent.clone()] {
        let pid = fs::read_to_string(pid).unwrap();
        let killed = Command::new("kill").args(["-KILL", pid.trim()]).status();
        assert!(killed.unwrap().success());
    }
    fs::remove_file(&agent).unwrap();
    let mut resumed = lab
        .process(&["run", "resume", &key])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    thread::spawn(move || resumed.wait());
    until("the agent works again", || agent.exists());
    let log = lab.yw(&["run", "log", &key, "--json"]).stdout;
    let log: Value = serde_json::from_slice(&log).unwrap();
    assert_eq!(log.get("story"), Some(&Value::Null), "nothing is published");
    let outputs = log["outputs"].as_array().unwrap().iter();
    let printed = outputs.filter(|output| output["stream"] != "err");
    let ends: Vec<_> = printed.map(|output| output["end"].clone()).collect();
    assert_eq!(ends, [json!("unknown"), Value::Null]);
}

#[test]
fn the_log_of_a_run_tells_its_story_and_what_its_programs_printed_and_prints_one_of_them() {
    let lab = lab(true);
    tells_a_story(&lab);
    let path = lab.api.join(".git/yw/run.toml");
    let settings = fs::read_to_string(&path).unwrap();
    let counts = "[[run.checks]]\nname = \"counts\"\ncommand = \"echo 6 passed\"\n";
    fs::write(&path, format!("{settings}{counts}")).unwrap();
    let item = lab.item(221, "Count the tests");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);

    let log: Value =
        serde_json::from_slice(&lab.yw(&["run", "log", &key, "--json"]).stdout).unwrap();
    let report = lab.journal(&key).with_file_name("report.json");
    let report: Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_eq!(log["story"]["why"], "They cost a fee.");
    assert_eq!(log["story"], report["report"]["story"]);
    let listed = log["outputs"].as_array().unwrap();
    let count = listed.iter().find(|output| output["program"] == "counts");
    let count = count.unwrap();
    assert_eq!(
        (&count["stage"], &count["end"]),
        (&json!("checking"), &json!("passed"))
    );
    let number = count["number"].to_string();
    let print = |number: &str| lab.yw(&["run", "log", &key, "--output", number]);
    assert_eq!(text(&print(&number).stdout), "6 passed\n");
    let shown = text(&lab.yw(&["run", "log", &key]).stdout);
    let story = "Count the tests\nWhy: They cost a fee.\nWhat changed:\n\
        - Refunds of zero are free.\n- The fee is shown.\n\
        Checked: tests, counts\nPull request: acme/api#7\n\n";
    assert!(shown.starts_with(story), "{shown}");
    let status = lab.yw(&["run", "status", "--json"]).stdout;
    let status: Value = serde_json::from_slice(&status).unwrap();
    assert_eq!(status[0], log["run"]);
    assert_eq!(status[0].get("story"), None);
    let status = text(&lab.yw(&["run", "status"]).stdout);
    assert!(
        status.starts_with(&key) && !status.contains("They cost a fee."),
        "{status}"
    );
    let line = shown.lines().find(|line| line.contains(": counts,"));
    let line = line.unwrap().trim_start();
    assert!(line.starts_with(&format!("{number} ")), "{line}");

    let steps = lab.server.run_steps(&lab.alice, &key).unwrap();
    let told = steps.into_iter().find_map(|step| match step.body {
        RunStepBody::Checked { name, whole, .. } if name.as_str() == "counts" => whole,
        _ => None,
    });
    assert_eq!(
        told.map(OutputNumber::get).map(|told| told.to_string()),
        Some(number)
    );

    let none = print("99");
    assert!(!none.status.success());
    assert!(text(&none.stderr).contains("has no output 99"), "{none:?}");
}

/// A view whose command leaves a picture two pixels wide and one high.
const PICTURED: &str = r#"
[[run.views]]
name = "refund"
command = '''printf '\211PNG\r\n\032\n\0\0\0\015IHDR\0\0\0\002\0\0\0\001' > "$YW_VIEW_FILE"'''
"#;

#[test]
fn what_was_printed_long_ago_is_deleted_only_once_the_run_is_over_and_the_log_says_so() {
    let lab = lab(true);
    append(&lab, PICTURED);
    let ran = lab.yw(&["run", &lab.item(223, "Skip refunds of zero")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let pictures = lab.journal(&key).with_file_name("views");
    let both = ["refund-before.png", "refund-after.png"].map(|name| pictures.join(name));
    let list = lab.journal(&key).with_file_name("records").join("outputs");
    let written = fs::read_to_string(&list).unwrap();
    let mut long_ago = String::new();
    for line in written.lines() {
        let mut line: Value = serde_json::from_str(line).unwrap();
        for what in line.as_object_mut().unwrap().values_mut() {
            what["at"] = json!("2020-03-01T10:00:00Z");
        }
        long_ago.push_str(&format!("{line}\n"));
    }
    fs::write(&list, long_ago).unwrap();
    let print = || lab.yw(&["run", "log", &key, "--output", "1"]);

    assert!(lab.yw(&["run", "status"]).status.success());
    assert!(print().status.success(), "the run waits for a person");
    assert!(both.iter().all(|picture| picture.exists()));

    fs::write(lab.bin.join("state"), "MERGED").unwrap();
    let pull = "acme/api#7";
    let merged = lab.server.report_merge(&lab.alice, pull, "main", START);
    merged.unwrap();
    for _ in ["it is settled", "and then over"] {
        assert!(lab.yw(&["run", "status"]).status.success());
    }
    let gone = print();
    assert!(!gone.status.success());
    assert!(!pictures.exists());
    let why = text(&gone.stderr);
    assert!(why.contains("not on this machine any more"), "{why}");
    let log = text(&lab.yw(&["run", "log", &key]).stdout);
    let line = log
        .lines()
        .find(|line| line.trim_start().starts_with("1  "));
    assert!(line.unwrap().ends_with(" bytes, deleted"), "{log}");
}
