//! Programs outside, from the entry in the settings of this machine to the words of an answer.
#![cfg(unix)]

use std::fmt::Write as _;
use std::fs;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use yw_code_graph::Languages;
use yw_code_model::digest::Digest;
use yw_code_model::gaps::StopReason;
use yw_code_model::names::RelativePath;
use yw_code_model::reader::Budget;

use super::{Checkout, status, text};

pub(super) const SEND: &str = "<?php\nfunction send() {}\n";
const CLIENT: &str = "<?php\nfunction run() { send(); }\n";

/// A call that two functions fit.
fn undecided() -> Checkout {
    Checkout::of(&[("one.php", SEND), ("two.php", SEND), ("client.php", CLIENT)])
}

/// Writes a shell script. Another process writes it: a file that is open for writing here could not be
/// started by any thread of the tests.
pub(super) fn script(checkout: &Checkout, name: &str, body: &str) -> PathBuf {
    let file = checkout.root.path().canonicalize().unwrap().join(name);
    let mut writes = Command::new("/bin/sh")
        .args(["-c", "cat > \"$1\" && chmod 755 \"$1\"", "sh"])
        .arg(&file)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = writes.stdin.take().unwrap();
    input
        .write_all(format!("#!/bin/sh\n{body}").as_bytes())
        .unwrap();
    drop(input);
    assert!(writes.wait().unwrap().success());
    file
}

/// A program that does these operations and answers each method with one text of JSON-RPC. `WORD` in an
/// answer stands for what the file holds that its first argument names. It leaves its process id in
/// the file that its second one names.
fn guide(checkout: &Checkout, operations: &[&str], answers: &[(&str, Value)]) -> PathBuf {
    let hello = json!({"result": {
        "protocol": 1, "adapter": {"id": "guide", "version": "1.2"},
        "languages": ["php"], "operations": operations,
    }});
    let mut cases = String::new();
    for (method, answer) in [("initialize", hello)].iter().chain(answers) {
        // Without the brace that opens it.
        let rest = answer.to_string().split_off(1);
        writeln!(cases, "    *'\"method\":\"{method}\"'*) rest='{rest}' ;;").unwrap();
    }
    let body = format!(
        "word=$(cat \"$1\" 2>/dev/null)
if [ -n \"$2\" ]; then echo $$ > \"$2\"; fi
while read -r line; do
  id=$(printf '%s' \"$line\" | sed -n 's/.*\"id\":\\([0-9]*\\).*/\\1/p')
  case \"$line\" in
{cases}    *) rest='\"result\":null}}' ;;
  esac
  printf '{{\"jsonrpc\":\"2.0\",\"id\":%s,%s\\n' \"$id\" \"$rest\" | sed \"s/WORD/$word/g\"
done
"
    );
    let program = script(checkout, "guide", &body);
    allow(checkout, &program, operations);
    program
}

/// One that leads every name to the function of `one.php`.
fn leads_to_one(checkout: &Checkout) -> PathBuf {
    let target = json!({"result": {"locations": [{
        "path": "one.php", "digest": Digest::of(SEND.as_bytes()), "span": {"start": 15, "end": 19},
    }]}});
    guide(checkout, &["definition"], &[("definition/at", target)])
}

/// A program that reads `one.php`, and says that it declares the function which its argument names.
/// Gives the entry without the argument.
pub(super) fn reads_one(checkout: &Checkout) -> String {
    let path = RelativePath::parse("one.php").unwrap();
    let languages = Languages::standard();
    let adapter = languages.of(&path).unwrap();
    let facts = adapter.extract(&path, SEND.as_bytes(), &Forever).unwrap();
    let facts = serde_json::to_string(&facts)
        .unwrap()
        .replace("send", "WORD");
    let facts: Value = serde_json::from_str(&facts).unwrap();
    let file = json!({"path": "one.php", "digest": Digest::of(SEND.as_bytes()), "facts": facts});
    let no_index = json!({"error": {"code": -32_002, "message": "it has no index"}});
    let answers = [
        ("facts/version", no_index),
        ("facts/fetch", json!({"result": {"files": [file]}})),
    ];
    guide(checkout, &["facts"], &answers);
    fs::read_to_string(settings(checkout)).unwrap() + "prefer = true\n"
}

/// Whether a function is found by its name.
fn finds(checkout: &Checkout, name: &str) -> bool {
    let answer: Value = checkout.json(&["explore", name]);
    answer["found"] == "yes"
}

pub(super) fn settings(checkout: &Checkout) -> PathBuf {
    checkout.repo().join(".git/yw/code.toml")
}

/// A budget that never ends.
struct Forever;

impl Budget for Forever {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

/// Writes the settings of this machine with one program.
pub(super) fn allow(checkout: &Checkout, program: &PathBuf, operations: &[&str]) {
    let digest = Digest::of(&fs::read(program).unwrap());
    let entry = format!(
        "[[adapter]]\nid = \"guide\"\nprogram = {program:?}\nsha256 = \"{digest}\"\n\
         version = \"1.2\"\nlanguages = [\"php\"]\noperations = {operations:?}\n"
    );
    let own = checkout.repo().join(".git").join("yw");
    fs::create_dir_all(&own).unwrap();
    fs::write(own.join("code.toml"), entry).unwrap();
}

#[test]
fn an_allowed_program_settles_what_the_code_leaves_open_when_the_question_asks_for_it() {
    let checkout = undecided();
    let ask = ["explore", "one.php#send"];
    let before = checkout.told(&ask);
    assert!(!before.contains("--verify"), "{before}");

    leads_to_one(&checkout);
    let open = checkout.told(&ask);
    let last = open.trim_end().lines().last().unwrap();
    assert!(last.contains("--verify"), "{open}");
    assert_eq!(
        open.strip_suffix(&format!("\n\n{last}\n")),
        before.strip_suffix('\n')
    );

    let answer: Value = checkout.json(&[&ask[..], &["--verify"]].concat());
    let [link] = answer["result"]["links"].as_array().unwrap().as_slice() else {
        panic!("{answer}")
    };
    assert_eq!(link["confidence"], "proven");
    let evidence = link["evidence"].as_array().unwrap();
    let word = evidence
        .iter()
        .find(|one| one["kind"] == "adapter")
        .unwrap();
    assert_eq!(
        (&word["id"], &word["version"], &word["local"]),
        (&json!("guide"), &json!("1.2"), &json!(true))
    );
    let told = checkout.told(&ask);
    assert!(told.contains("as guide 1.2 says"), "{told}");
}

#[test]
fn the_words_of_a_program_cannot_steer_a_terminal() {
    let checkout = undecided();
    let text = "\u{1b}[2JLetters\nare sent.";
    let overview = json!({"result": {"text": text}});
    let refusal = json!({"error": {"code": 7, "message": text}});
    let answers = [("overview", overview), ("definition/at", refusal)];
    guide(&checkout, &["overview", "definition"], &answers);
    let told = checkout.told(&["explore", "one.php#send", "--verify"]);
    assert_eq!(told.matches("Letters").count(), 2, "{told}");
    assert!(!told.contains('\u{1b}'), "{told:?}");
}

#[test]
fn an_agent_can_ask_for_the_word_of_the_programs_too() {
    let checkout = undecided();
    leads_to_one(&checkout);
    let mut serves = Command::new(env!("CARGO_BIN_EXE_yw"))
        .current_dir(checkout.repo())
        .env("YW_STATE_DIR", checkout.state())
        .args(["code", "mcp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = serves.stdin.take().unwrap();
    let hello = json!({
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "tests", "version": "1"},
    });
    let question = json!({"query": "one.php#send", "verify": true});
    for message in [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": hello}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({
            "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": {"name": "yw_explore", "arguments": question},
        }),
    ] {
        writeln!(input, "{message}").unwrap();
    }
    let output = BufReader::new(serves.stdout.take().unwrap());
    let answers = output.lines().map(|line| line.unwrap());
    let mut answers = answers.map(|line| serde_json::from_str::<Value>(&line).unwrap());
    let answer = answers.find(|one| one["id"] == 2).unwrap();
    let link = &answer["result"]["structuredContent"]["result"]["links"][0];
    assert_eq!(link["confidence"], "proven", "{answer}");
    drop(input);
    serves.wait().unwrap();
}

#[test]
fn the_list_of_programs_says_which_can_be_used_and_what_nobody_does() {
    let checkout = undecided();
    let program = leads_to_one(&checkout);
    let told = checkout.told(&["code", "adapters"]);
    for part in ["guide 1.2", "definition", "php", "can be started"] {
        assert!(told.contains(part), "{part}:\n{told}");
    }
    let state = checkout.told(&["code", "status"]);
    assert!(
        state.contains("php  references, implementations"),
        "{state}"
    );

    fs::write(&program, "#!/bin/sh\n").unwrap();
    let told = checkout.told(&["code", "adapters"]);
    assert!(told.contains("yw code adapters allow guide"), "{told}");
}

#[test]
fn settings_that_leave_a_choice_open_stop_every_question() {
    let checkout = undecided();
    leads_to_one(&checkout);
    let file = checkout.repo().join(".git/yw/code.toml");
    let entry = fs::read_to_string(&file).unwrap();
    let other = entry.replace("id = \"guide\"", "id = \"other\"");
    fs::write(&file, format!("{entry}\n{other}")).unwrap();
    let out = checkout.yw(&["explore", "one.php#send"]);
    assert_eq!(status(&out), 2);
    let refused = text(&out.stderr);
    for part in ["guide", "other", "code.toml"] {
        assert!(refused.contains(part), "{refused}");
    }
}

#[test]
fn facts_are_those_of_the_arguments_that_the_entry_gives_now() {
    let checkout = Checkout::of(&[("one.php", SEND)]);
    let entry = reads_one(&checkout);
    for word in ["lax", "strict"] {
        let argument = checkout.root.path().canonicalize().unwrap().join(word);
        fs::write(&argument, word).unwrap();
        let entry = format!("{entry}arguments = [{argument:?}]\n");
        fs::write(settings(&checkout), entry).unwrap();
        assert!(finds(&checkout, word), "{word}");
    }
}

#[test]
fn facts_of_a_script_that_changed_without_a_word_stay_until_all_is_read_anew() {
    let checkout = Checkout::of(&[("one.php", SEND)]);
    let entry = reads_one(&checkout);
    let argument = checkout
        .root
        .path()
        .canonicalize()
        .unwrap()
        .join("a-script");
    let entry = format!("{entry}arguments = [{argument:?}]\n");
    fs::write(settings(&checkout), entry).unwrap();
    fs::write(&argument, "before").unwrap();
    assert!(finds(&checkout, "before"));
    fs::write(&argument, "after").unwrap();
    assert!(finds(&checkout, "before"));
    checkout.told(&["code", "sync"]);
    assert!(!finds(&checkout, "after"));
    checkout.told(&["code", "index"]);
    assert!(finds(&checkout, "after"));
}

#[test]
fn nobody_is_allowed_a_program_without_a_terminal() {
    let checkout = undecided();
    let program = leads_to_one(&checkout);
    fs::remove_file(checkout.repo().join(".git/yw/code.toml")).unwrap();
    let program = program.to_str().unwrap();
    let out = checkout.yw(&["code", "adapters", "allow", "guide", "--program", program]);
    assert_ne!(status(&out), 0);
    assert!(text(&out.stderr).contains("terminal"));
    assert!(!checkout.repo().join(".git/yw/code.toml").exists());
}

#[test]
fn a_program_ends_with_the_command_that_a_signal_ends() {
    let checkout = undecided();
    let id = checkout.root.path().canonicalize().unwrap().join("id");
    // It says nothing, hears nothing, and ends by itself in the end.
    let body = format!("echo $$ > {id:?}.new; mv {id:?}.new {id:?}; exec sleep 60\n");
    allow(
        &checkout,
        &script(&checkout, "silent", &body),
        &["definition"],
    );
    let mut asks = Command::new(env!("CARGO_BIN_EXE_yw"))
        .current_dir(checkout.repo())
        .env("YW_STATE_DIR", checkout.state())
        .args(["explore", "one.php#send", "--verify"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let wait = |is_so: &mut dyn FnMut() -> bool| {
        let began = Instant::now();
        while !is_so() {
            assert!(began.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait(&mut || id.exists());
    let program = fs::read_to_string(&id).unwrap();
    let runs = || {
        let mut asks = Command::new("kill");
        asks.args(["-0", program.trim()]).stderr(Stdio::null());
        asks.status().unwrap().success()
    };
    let runs = &runs;
    assert!(runs());
    let own = asks.id().to_string();
    let sent = Command::new("kill").args(["-TERM", &own]).status();
    assert!(sent.unwrap().success());
    assert!(!asks.wait().unwrap().success());
    wait(&mut || !runs());
}
