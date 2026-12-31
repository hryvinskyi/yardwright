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

/// The first words of options with which a program that judges tells something, changes the work or goes on
/// until it is stopped.
const NO_CHECK_OPTIONS: [&str; 14] = [
    "alter", "atleast", "clear", "fix", "generate", "help", "init", "list", "migrate", "update",
    "version", "warm", "watch", "write",
];

/// Whole options that do so.
const MORE_NO_CHECK_OPTIONS: [&str; 5] = ["--no-run", "--set-baseline", "-V", "-h", "-u"];

/// Options that begin as those do, and with which a program judges.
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

/// Whether a program that is started with these `words` judges nothing, whatever it does without them.
pub(crate) fn is_no_check(words: &[&str]) -> bool {
    words.iter().enumerate().any(|(at, word)| {
        let next = words.get(at + 1).copied().unwrap_or_default();
        let (option, value) = word.split_once('=').unwrap_or((word, next));
        let is_told = |name: &str| {
            let end = name.find(|c: char| !c.is_ascii_lowercase());
            let first = end.and_then(|end| name.get(..end)).unwrap_or(name);
            NO_CHECK_OPTIONS.contains(&first)
        };
        value != "false"
            && !CHECK_OPTIONS.contains(&option)
            && (option.strip_prefix("--").is_some_and(is_told)
                || MORE_NO_CHECK_OPTIONS.contains(&option))
    })
}

/// Whether a script that `does` this tells something, changes the work or goes on until it is stopped, by the
/// long options in it. A short one means something else to each of the programs that a script starts.
pub(crate) fn is_no_check_inside(does: &str) -> bool {
    let is_short = |word: &&str| word.starts_with('-') && !word.starts_with("--");
    let words: Vec<&str> = does
        .split_whitespace()
        .filter(|word| !is_short(word))
        .collect();
    is_no_check(&words)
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
