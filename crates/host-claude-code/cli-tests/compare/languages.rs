//! The same comparison in projects of two languages, each judged by its own tools: one model does
//! the task, one breaks what the project's own check does not see, and one runs out of time.

use std::path::Path;

use super::*;

/// What an agent of each kind makes of the project's file.
struct Works<'a> {
    good: &'a str,
    bad: &'a str,
}

fn shows_who_broke_something(project: &Project<'_>, works: &Works<'_>) {
    let bench = Bench::of(project, "attempts = 1\nbudget_usd = 8");
    let lab = &bench.lab;
    let (path, _) = project.solved;
    let writes = |text: &str| format!("cat > {path} <<'TEXT'\n{text}TEXT\n");
    for (model, does) in [
        ("example-model", writes(works.good)),
        ("example-quick", writes(works.bad)),
        ("example-slow", format!("{}sleep 300", writes(works.good))),
    ] {
        fs::write(lab.bin.join(format!("as-{model}")), does).unwrap();
    }
    bench.change(
        "comparison.toml",
        "[[tasks]]",
        "[[configurations]]
name = 'slow'
run.implementer_profile.model = 'example-slow'
run.time = '4s'
[[tasks]]",
    );
    let ran = lab.yw(&["compare", "run", "models", "--yes"]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));

    let told = text(&ran.stdout);
    let shown = bench.shown();
    assert_eq!(counts(&shown, "careful"), json!([1, 1, 1]), "{told}");
    assert_eq!(counts(&shown, "quick"), json!([1, 1, 0]), "{told}");
    assert_eq!(counts(&shown, "slow"), json!([1, 1, 0]), "{told}");
    for line in [
        "zero by quick, turn 1: was not accepted: the check 'behaviour' failed",
        "regression on zero: careful has 1 accepted, quick 0",
        "zero by slow, turn 1: was not accepted, ended by a limit",
        "and more: the price of 1 attempt is not known",
    ] {
        assert!(told.contains(line), "{line}: {told}");
    }
}

#[test]
fn a_comparison_in_a_rust_project_shows_who_broke_something() {
    let rustc = Path::new(env!("CARGO")).with_file_name("rustc");
    let tests = |file: &str| {
        format!(
            "mkdir -p target && \"{}\" --edition 2021 --test {file} -o target/tests && target/tests",
            rustc.display()
        )
    };
    let project = Project {
        begins: &[
            (".gitignore", "target/\n"),
            (
                "src/fee.rs",
                "pub fn fee(cents: u64) -> u64 {\n    30 + cents / 100\n}\n",
            ),
            (
                "tests/fee.rs",
                "#[path = \"../src/fee.rs\"]
mod shop;

#[test]
fn a_refund_costs_its_share() {
    assert_eq!(shop::fee(1000), 40);
}
",
            ),
        ],
        solved: (
            "src/fee.rs",
            "pub fn fee(cents: u64) -> u64 {
    if cents == 0 {
        return 0;
    }
    30 + cents / 100
}
",
        ),
        check: &tests("tests/fee.rs"),
        accept: (
            "tests/accept.rs",
            "#[path = \"../src/fee.rs\"]
mod shop;

#[test]
fn only_a_refund_of_zero_is_free() {
    assert_eq!([shop::fee(0), shop::fee(50), shop::fee(1000)], [0, 30, 40]);
}
",
        ),
        judged_by: &tests("tests/accept.rs"),
    };
    let works = Works {
        good: "pub fn fee(cents: u64) -> u64 {
    if cents > 0 { 30 + cents / 100 } else { 0 }
}
",
        bad: "pub fn fee(cents: u64) -> u64 {
    if cents < 100 { 0 } else { 30 + cents / 100 }
}
",
    };
    shows_who_broke_something(&project, &works);
}

#[test]
fn a_comparison_in_a_php_project_shows_who_broke_something() {
    let found = Command::new("sh")
        .args(["-c", "command -v php"])
        .output()
        .unwrap();
    if !found.status.success() {
        eprintln!("not run: this machine has no php");
        return;
    }
    let php = text(&found.stdout);
    let tests = |file: &str| format!("\"{}\" {file}", php.trim());
    let project = Project {
        begins: &[
            (
                "src/fee.php",
                "<?php
function fee(int $cents): int
{
    return 30 + intdiv($cents, 100);
}
",
            ),
            (
                "tests/fee.php",
                "<?php
require __DIR__ . '/../src/fee.php';
exit(fee(1000) === 40 ? 0 : 1);
",
            ),
        ],
        solved: (
            "src/fee.php",
            "<?php
function fee(int $cents): int
{
    if ($cents === 0) {
        return 0;
    }
    return 30 + intdiv($cents, 100);
}
",
        ),
        check: &tests("tests/fee.php"),
        accept: (
            "tests/accept.php",
            "<?php
require __DIR__ . '/../src/fee.php';
exit([fee(0), fee(50), fee(1000)] === [0, 30, 40] ? 0 : 1);
",
        ),
        judged_by: &tests("tests/accept.php"),
    };
    let works = Works {
        good: "<?php
function fee(int $cents): int
{
    return $cents > 0 ? 30 + intdiv($cents, 100) : 0;
}
",
        bad: "<?php
function fee(int $cents): int
{
    return $cents < 100 ? 0 : 30 + intdiv($cents, 100);
}
",
    };
    shows_who_broke_something(&project, &works);
}
