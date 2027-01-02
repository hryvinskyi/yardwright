//! The pages that tell what the keys of the files say that a person writes.

use super::described::{Page, Within};

/// What the page of `run.toml` begins with.
const RUN_INTRODUCTION: &str = "\
# The keys of `.git/yw/run.toml`

Every key that [the settings of runs](../README.md#settings-gitywruntoml) take, table by table; the names of the programs
that agents work with stand there. A table in two pairs of brackets, such as `[[run.checks]]`, stands in the file once
for each thing it describes. A duration is made of whole numbers followed by `d`, `h`, `m` or `s`, with no spaces, like
`1h30m`. When it is not set, a key that takes `true` or `false` is `false`, and a list is empty.

yw refuses a file with a key that is not here or a value that breaks a rule. A mistake in `pipeline` or
`[[run.pipelines]]` stops only runs that have not begun. `yw run preflight` says what is wrong with the file.

More is told of [variables and tool servers](operations.md#the-rules-of-these-settings), of [the files that git does not
keep](operations.md#give-a-tree-the-files-git-does-not-keep), of [pipelines](operations.md#give-runs-an-order-of-their-own)
and of [how the settings work together](operations.md#local-runs).

This page is rendered from the code by `cargo xtask surface` and is not edited by hand.
";

/// The keys of `run.toml`.
pub const RUN: Page = Page {
    file: "docs/run-settings.md",
    of: "run.toml",
    introduction: RUN_INTRODUCTION,
    tables: &[
        Within {
            at: "run",
            named: "Table",
        },
        Within {
            at: "run.pipelines[]",
            named: "LabelledPipeline",
        },
    ],
    taken: &[
        ("Table", "pipeline", "a text"),
        ("Table", "pipelines", "tables, each `[[run.pipelines]]`"),
        (
            "PullRequestTable",
            "template",
            "`true`, `false` or `\"own\"`",
        ),
        (
            "CheckTable",
            "settings",
            "a table of texts, lists of texts, whole numbers and `true` or `false`",
        ),
        (
            "ExecutorSettings",
            "settings",
            "a table of texts, lists of texts, whole numbers and `true` or `false`",
        ),
        ("Needs", "tools", "a table of texts"),
        ("ProfileTable", "environment", "a table of texts"),
        ("ServerTable", "command", "a text"),
        ("ServerTable", "arguments", "a list of texts"),
        ("ServerTable", "url", "a text"),
        ("ServerTable", "headers", "a table of texts"),
    ],
};

/// What the page of `release.toml` begins with.
const RELEASE_INTRODUCTION: &str = "\
# The keys of `.git/yw/release.toml`

Every key of the file that says how changes are joined, checked and published, table by table. [Check changes that go
out together](releases.md) tells how to write one and what yw does with it, and [Approve and publish a
release](publishing.md) how the result goes out.

A table in two pairs of brackets stands in the file once for each thing it describes, below the `[[candidates]]` that it
belongs to. A duration is made of whole numbers followed by `d`, `h`, `m` or `s`, with no spaces, like `1h30m`. When it
is not set, a key that takes `true` or `false` is `false`, and a list is empty.

yw refuses a file with a key that is not here or a value that breaks a rule. `yw candidate show` says what is wrong with
the file, and runs none of its commands but the one that lists the changes.

This page is rendered from the code by `cargo xtask surface` and is not edited by hand.
";

/// The keys of `release.toml`.
pub const RELEASE: Page = Page {
    file: "docs/release-settings.md",
    of: "release.toml",
    introduction: RELEASE_INTRODUCTION,
    tables: &[Within {
        at: "candidates[]",
        named: "CandidateTable",
    }],
    taken: &[
        ("StepTable", "command", "a text, required"),
        ("StepTable", "extension", "nothing"),
        ("StepTable", "settings", "nothing"),
        (
            "PublicationTable",
            "settings",
            "a table of texts, lists of texts, whole numbers and `true` or `false`",
        ),
    ],
};

/// What the page of `comparison.toml` begins with.
const COMPARISON_INTRODUCTION: &str = "\
# The keys of `comparison.toml`

Every key of the file that says what is compared, table by table. [Compare agents on tasks you know the outcome
of](comparisons.md) tells how to write one and what yw does with it.

The file begins with `contract = 1`, which says by which rules it is written. Every path in it goes from the folder that
it lies in, but for those of `keep`, which go from the top of the project. A table in two pairs of brackets, such as
`[[tasks]]`, stands in the file once for each thing it describes, and `[tasks.accept]` below the `[[tasks]]` that it
belongs to. A duration is made of whole numbers followed by `d`, `h`, `m` or `s`, with no spaces, like `1h30m`. When it
is not set, a key that takes `true` or `false` is `false`, and a list is empty.

yw refuses a file with a key that is not here or a value that breaks a rule. `yw compare check` says what is wrong with
the file and starts no agent.

This page is rendered from the code by `cargo xtask surface` and is not edited by hand.
";

/// The keys of `comparison.toml`.
pub const COMPARISON: Page = Page {
    file: "docs/comparison-settings.md",
    of: "comparison.toml",
    introduction: COMPARISON_INTRODUCTION,
    tables: &[Within {
        at: "",
        named: "File",
    }],
    taken: &[
        ("File", "title", "a text"),
        ("File", "settings", "a text"),
        ("ConfigurationTable", "name", "a text"),
        ("ConfigurationTable", "run", "a table with keys of `[run]`"),
        ("ConfigurationTable", "files", "a text"),
        ("TaskTable", "name", "a text"),
        ("TaskTable", "at", "a text"),
        ("TaskTable", "title", "a text"),
        ("TaskTable", "text", "a text"),
        ("TaskTable", "known", "a text"),
        ("TaskTable", "solved_by", "a text"),
        ("AcceptTable", "files", "a text"),
        ("AcceptTable", "keep", "a list of texts"),
        ("AcceptTable", "time", "a text"),
    ],
};
