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

/// Words of a script that goes on until it is stopped, changes the work or sends it somewhere.
const NO_CHECKS: [&str; 26] = [
    "apply", "bless", "clean", "debug", "deploy", "dev", "fix", "generate", "init", "install",
    "open", "prepare", "publish", "push", "record", "release", "serve", "server", "setup", "start",
    "stop", "ui", "update", "upgrade", "watch", "write",
];

/// What a script is by its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Judges {
    /// Its name is the word of a check.
    Whole,
    /// Its name has such a word beside others.
    InPart,
    /// Its name has none.
    Unknown,
    /// It is no check.
    Never,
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
        return Judges::Whole;
    }
    if words().any(|word| CHECKS.contains(&word)) {
        return Judges::InPart;
    }
    Judges::Unknown
}
