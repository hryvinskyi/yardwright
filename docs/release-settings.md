# The keys of `.git/yw/release.toml`

Every key of the file that says how changes are joined and checked, table by table. [Check changes that go out
together](releases.md) tells how to write one and what yw does with it.

A table in two pairs of brackets stands in the file once for each thing it describes, below the `[[candidates]]` that it
belongs to. A duration is made of whole numbers followed by `d`, `h`, `m` or `s`, with no spaces, like `1h30m`. When it
is not set, a key that takes `true` or `false` is `false`, and a list is empty.

yw refuses a file with a key that is not here or a value that breaks a rule. `yw candidate show` says what is wrong with
the file, and runs none of its commands but the one that lists the changes.

This page is rendered from the code by `cargo xtask surface` and is not edited by hand.

## `[[candidates]]`

One way to join changes and check them.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two candidates have the same name. |
| `base` | a text | What the changes are joined to, like `origin/main`. Either this or `base_tag`. |
| `base_tag` | a text | A pattern for tags, like `v*`: the changes are joined to the nearest tag of that kind that all of them come from. |
| `recipient` | a text, required | Who gets the result, in a word of the project's own: a shared test build, a release. |
| `trials` | a whole number | How many trials with commands one check may make. 25 when not set. |
| `timeout` | a text | How long all trials of one check may take together, like `6h`. `2h` when not set. |
| `variables` | a list of texts | The names of the variables of your terminal that `prepare` and `checks` get beside the ones that all runs pass on. These commands run the code of the changes. |
| `clean` | `true` or `false` | Whether every trial starts from a new tree. Otherwise one finds what git ignores of the trial before. |
| `changes` | the table `[candidates.changes]` | What lists the changes. Without this table they are named when the check starts. |
| `prepare` | tables, each `[[candidates.prepare]]` | What makes the tree ready before the checks, in this order. |
| `checks` | tables, each `[[candidates.checks]]` | What judges the changes, in this order. One at least. |

## `[candidates.changes]`

The command that lists the changes.

| Key | Takes | What it says |
|---|---|---|
| `command` | a text, required | The command, run by `sh` at the top of the checkout. It prints the changes as JSON. |
| `variables` | a list of texts | The names of the variables of your terminal that it gets, and that no other command does. |

## `[[candidates.prepare]]`, `[[candidates.checks]]`

A command on what the changes make together.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two commands of a candidate have the same name. |
| `command` | a text, required | The command, run by `sh` at the top of the tree. It passes when it exits with status 0. |
| `timeout` | a text | How long it may take, like `40m`. One that takes longer has failed. Only the time of all trials bounds it when not set. |
| `extension` | nothing | Refused here. A program that is plugged in judges the work of a run, and no candidate. |
| `settings` | nothing | Refused here, as `extension` is. |
