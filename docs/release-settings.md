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

## `[[candidates]]`

One way to join changes and check them.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two candidates have the same name. |
| `base` | a text | What the changes are joined to, like `origin/main`. Either this or `base_tag`. |
| `base_tag` | a text | A pattern for tags, like `v*`: the changes are joined to the last release, which is the tag of that kind with the highest version. A word that means a version is only tried out makes it lower: `v2.0-rc.1`, `v2.0b1` and `v2.0-next.3` are lower than `v2.0`. Higher is one with a word for what comes after a release, like `v2.0-p1` or `v2.0-hotfix1`, with a number, like `v2.0-1`, or with anything behind a `+`. Single letters count by the alphabet: `v1.1b` comes after `v1.1a`. With a word that is not known, the later tag is the one that holds the commit of the other. |
| `recipient` | a text, required | Who gets the result, in a word of the project's own: a shared test build, a release. |
| `trials` | a whole number | How many trials with commands one check may make. 25 when not set. |
| `timeout` | a text | How long all trials of one check may take together, like `6h`. `2h` when not set. |
| `variables` | a list of texts | The names of the variables of your terminal that `prepare` and `checks` get beside the ones that all runs pass on. These commands run the code of the changes. |
| `clean` | `true` or `false` | Whether every trial starts from a new tree. Otherwise one finds what git ignores of the trial before. |
| `changes` | the table `[candidates.changes]` | What lists the changes. Without this table they are named when the check starts. |
| `prepare` | tables, each `[[candidates.prepare]]` | What makes the tree ready before the checks, in this order. |
| `checks` | tables, each `[[candidates.checks]]` | What judges the changes, in this order. One at least. |
| `publication` | the table `[candidates.publication]` | What publishes the candidate once it is approved. Without this table it is checked and not published. |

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

## `[candidates.publication]`

The program that publishes a candidate once it is approved, and what a person is told of the way back.

| Key | Takes | What it says |
|---|---|---|
| `manifest` | a text, required | The full path of the manifest of the program. The manifest and the program lie outside the checkout and its worktrees. |
| `settings` | a table of texts, lists of texts, whole numbers and `true` or `false` | What the program is set to, by the names that its manifest gives. An approval holds for these settings only. The proposal shows them to the whole project: a secret belongs in a variable. |
| `variables` | a list of texts | The names of the variables of your terminal that the program gets: the same ones that its manifest asks for. Whoever proposes the candidate or publishes it has them in the terminal. |
| `timeout` | a text | How long yw waits for the version to work after the request to publish it was accepted, like `1h`. `30m` when not set. The same command waits on after that. |
| `way_back` | a text | How the version before it is brought back, in up to 2000 characters. Whoever approves the candidate reads it, and yw runs none of it. |
| `from_browser` | `true` or `false` | Whether an approved candidate may also be published from the browser, by a checkout that listens (`yw run listen`). With `false` it is published in a terminal only. `false` when not set. |
| `by_hand` | tables, each `[[candidates.publication.by_hand]]` | What does not come back with the version before it. |

## `[[candidates.publication.by_hand]]`

Files whose change an older version does not take back, such as the migrations of a database. When a candidate changes one of them, whoever approves it is told so. A file holds 20 of these tables at most for each candidate.

| Key | Takes | What it says |
|---|---|---|
| `files` | a list of texts, required | Patterns for the files, from the top of the repository, like `migrations/**`. One at least. |
| `what` | a text, required | What a person has to do then, in up to 2000 characters. |
