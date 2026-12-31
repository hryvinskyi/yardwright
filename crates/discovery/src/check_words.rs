//! Which scripts judge the work, by the words of their names.

const CHECKS: [&str; 36] = [
    "analyse",
    "analyze",
    "arch",
    "audit",
    "check",
    "checks",
    "clippy",
    "cs",
    "deptrac",
    "e2e",
    "eslint",
    "infection",
    "integration",
    "lint",
    "mutation",
    "pest",
    "phpcs",
    "phpstan",
    "phpunit",
    "psalm",
    "qa",
    "spec",
    "stan",
    "stylelint",
    "test",
    "tests",
    "tsc",
    "typecheck",
    "types",
    "unit",
    "validate",
    "verify",
    "vet",
    "vitest",
    "jest",
    "mypy",
];

/// Those of them that need more than the code, such as a browser or the network, or take hours.
const NEED_MORE: [&str; 4] = ["audit", "e2e", "infection", "mutation"];

/// Words of a script that goes on until it is stopped, changes the work or sends it somewhere.
const NO_CHECKS: [&str; 26] = [
    "apply", "bless", "clean", "debug", "deploy", "dev", "fix", "generate", "init", "install",
    "open", "prepare", "publish", "push", "record", "release", "serve", "server", "setup", "start",
    "stop", "ui", "update", "upgrade", "watch", "write",
];

/// What an option has a program do that judges without it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Instead {
    /// It changes the work, or goes on until it is stopped.
    Changes,
    /// It tells something, or clears what it keeps for itself.
    Tells,
}

/// Such options, by their first words.
const INSTEAD: [(&str, Instead); 14] = [
    ("alter", Instead::Changes),
    ("atleast", Instead::Tells),
    ("clear", Instead::Tells),
    ("fix", Instead::Changes),
    ("generate", Instead::Changes),
    ("help", Instead::Tells),
    ("init", Instead::Changes),
    ("list", Instead::Tells),
    ("migrate", Instead::Changes),
    ("update", Instead::Changes),
    ("version", Instead::Tells),
    ("warm", Instead::Tells),
    ("watch", Instead::Changes),
    ("write", Instead::Changes),
];

/// More of them, whole.
const MORE_INSTEAD: [(&str, Instead); 5] = [
    ("--no-run", Instead::Tells),
    ("--set-baseline", Instead::Changes),
    ("-V", Instead::Tells),
    ("-h", Instead::Tells),
    ("-u", Instead::Changes),
];

/// Options that begin as those do, and with which a program judges all the same.
const CHECK_OPTIONS: [&str; 3] = ["--clearMocks", "--fix-dry-run", "--list-different"];

/// What a script is by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Judges {
    /// Its name is the word of a check.
    Surely,
    /// Its name has such a word beside others, or is that of a check which may not run on every machine.
    Perhaps,
    /// Its name has none.
    Unknown,
    /// It is no check.
    Never,
}

/// Words that stand before the program that a step of a script starts.
const STARTERS: [&str; 7] = ["@php", "bunx", "exec", "npx", "php", "pnpm", "yarn"];

/// What the word `at` this place among the `words` has a program do.
fn instead(words: &[&str], at: usize) -> Option<Instead> {
    let next = words.get(at + 1).copied().unwrap_or_default();
    let (option, value) = words[at].split_once('=').unwrap_or((words[at], next));
    if value == "false" || CHECK_OPTIONS.contains(&option) {
        return None;
    }
    let first = option.strip_prefix("--").map(|name| {
        let end = name.find(|c: char| !c.is_ascii_lowercase());
        end.and_then(|end| name.get(..end)).unwrap_or(name)
    });
    let by_first = INSTEAD.iter().find(|(word, _)| first == Some(*word));
    let known = by_first.or_else(|| MORE_INSTEAD.iter().find(|(whole, _)| *whole == option));
    known.map(|(_, instead)| *instead)
}

/// Whether a program that is started with these `words` judges nothing, whatever it does without them.
pub(crate) fn is_no_check(words: &[&str]) -> bool {
    (0..words.len()).any(|at| instead(words, at).is_some())
}

/// The steps by which a script judges that `does` this. One that changes the work or never ends has none.
pub(crate) fn judging_steps(does: &[String]) -> Vec<&str> {
    let mut judging = Vec::new();
    for step in does.iter().flat_map(|does| does.split("&&")) {
        for step in step.split(';').map(str::trim) {
            let mut words = step
                .split_whitespace()
                .skip_while(|word| STARTERS.contains(word) || word.contains('='));
            let Some(program) = words
                .next()
                .and_then(|program| program.split('/').next_back())
            else {
                continue;
            };
            let words: Vec<&str> = words.collect();
            match instead_in_step(program, &words) {
                Some(Instead::Changes) => return Vec::new(),
                Some(Instead::Tells) => {}
                None => judging.push(step),
            }
        }
    }
    judging
}

/// What the `program` does that a step of a script starts with these `words`, where that is not to judge.
fn instead_in_step(program: &str, words: &[&str]) -> Option<Instead> {
    let changes = match program {
        "php-cs-fixer" => words.contains(&"fix") && !words.contains(&"--dry-run"),
        "phpcbf" => true,
        "prettier" | "tsc" => words.contains(&"-w"),
        _ => false,
    };
    if changes {
        return Some(Instead::Changes);
    }
    // These mean something else to a program that only starts the one which judges.
    let is_foreign = |word: &str| {
        let is_short = word.starts_with('-') && !word.starts_with("--");
        is_short || (word == "--init" && !CHECKS.contains(&program))
    };
    let words: Vec<&str> = words
        .iter()
        .copied()
        .filter(|word| !is_foreign(word))
        .collect();
    let all = || (0..words.len()).filter_map(|at| instead(&words, at));
    all()
        .find(|instead| *instead == Instead::Changes)
        .or_else(|| all().next())
}

/// What the script `name` is.
pub(crate) fn judges(name: &str) -> Judges {
    let name = name.to_ascii_lowercase();
    let words = || name.split([':', '-', '_', '.', '/']);
    if words().any(|word| NO_CHECKS.contains(&word)) {
        return Judges::Never;
    }
    let as_one = name.replace(['-', '_'], "");
    if CHECKS.contains(&as_one.as_str()) {
        return if NEED_MORE.contains(&as_one.as_str()) {
            Judges::Perhaps
        } else {
            Judges::Surely
        };
    }
    if words().any(|word| CHECKS.contains(&word)) {
        return Judges::Perhaps;
    }
    Judges::Unknown
}
