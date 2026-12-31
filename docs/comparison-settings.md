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

## Above all tables

What is compared, how often and for how much.

| Key | Takes | What it says |
|---|---|---|
| `title` | a text, required | What the comparison is about, in one line. |
| `settings` | a text, required | The run settings that all configurations share: the path of a file like `run.toml`, from the folder of this one. |
| `attempts` | a whole number, required | How often each configuration does each task, 10 times at most. |
| `budget_usd` | a number, required | What all attempts together may spend in dollars. An attempt begins only when all it may spend is left. |
| `configurations` | tables, each `[[configurations]]` | The ways to do the tasks, 2 to 6. The others are held against the first. |
| `tasks` | tables, each `[[tasks]]` | The tasks, 50 at most. |

## `[[configurations]]`

One of the ways to do the tasks.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What it is called: 1 to 60 letters, digits, `-`, `_` and `.`, beginning with a letter or a digit. |
| `run` | a table with keys of `[run]` | What it says otherwise than the shared settings, by the keys of `[run]`. A table is joined with the shared one, a value or a list takes the place of the shared one, and another `implementer` or `reviewer` begins without the options of the shared one. |
| `pipeline` | a text | The name of the pipeline that its attempts follow. The usual one of its settings when not set. |
| `files` | a text | A folder whose files, instructions or skills for example, are laid into the tree of its attempts before they begin. Its path goes from the folder of this file. |
| `allow_outside` | a list of texts | The tool servers and extensions it uses that may write outside an attempt, each by its name. |
| `unpriced` | `true` or `false` | Whether an agent may work in it whose program does not tell what that costs. No budget stops such an agent, so its settings have to say `tokens`. |

## `[[tasks]]`

A task whose outcome is known.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What it is called, by the rules for the name of a configuration. |
| `at` | a text, required | The commit that the work begins from, by all of its digits. |
| `title` | a text, required | The title of the work item. |
| `text` | a text, required | The file with the text of the work item as it was at that time. Its path goes from the folder of this file. |
| `known` | a text | A folder with what the team knew at that time. Every attempt finds it in its tree. |
| `solved_by` | a text | The commit that solved it, by all of its digits. It proves that the checks can pass. No agent is told of it. |
| `accept` | the table `[tasks.accept]`, required | What says whether it is done. No agent is told of it. |

## `[tasks.accept]`

What says whether a task is done.

| Key | Takes | What it says |
|---|---|---|
| `files` | a text | A folder whose files are laid over the finished work before it is judged, like hidden tests. |
| `keep` | a list of texts | The files and folders that are judged as they were before the work, whatever the agent made of them, by their paths from the top of the project. What it added there is taken out. 50 at most, and no patterns. |
| `time` | a text | How long all checks of the task may take together. `10m` when not set. |
| `checks` | tables, each `[[tasks.accept.checks]]` | The commands that judge it. All of them have to pass. One at least. |

## `[[tasks.accept.checks]]`

A command that judges a task.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two checks of a task have the same name. |
| `command` | a text, required | The command, run by `sh` at the top of the tree. The work passes when it exits with status 0. Status 75 says that something other than the work made it fail. |
