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

## `[run]`

How a run works.

| Key | Takes | What it says |
|---|---|---|
| `implementer` | a text | The name of the program that does the work. When none is named, yw takes an installed one, but never one that has to be set up for runs first. |
| `reviewer` | a text | The name of the program that reviews. When none is named, yw takes one as for the implementer, and another than the implementer's where it can. |
| `implementer_profile` | the table `[run.implementer_profile]` | The options of the agent that does the work. |
| `reviewer_profile` | the table `[run.reviewer_profile]` | The options of the agent that reviews. |
| `tool_servers` | tables, each `[[run.tool_servers]]` | The tool servers that a profile can give its agent. |
| `profiles` | tables, each `[run.profiles.<name>]` | Other agents to choose for one run, 20 profiles at most. A name has 1 to 40 lowercase letters, digits, `-` and `_`, and begins with a letter or a digit. |
| `pipeline` | a text | The pipeline of every run that no label leads elsewhere. `feature` when none is named. |
| `pipelines` | tables, each `[[run.pipelines]]` | Which label leads to which pipeline. The first row whose label the item has counts. |
| `worktree` | `"standalone"` or `"pool"` | Where a run gets its worktree: `standalone` makes one for the run, unless the checkout has a pool, and `pool` takes one from the pool or starts no run. `standalone` when not set. |
| `time` | a text | How long the whole run may work, like `1h30m`. `60m` when not set. |
| `rounds` | a whole number | How many times the work may be sent back for a fix. 2 when not set. |
| `budget_usd` | a number | What the agents may spend in dollars, where their program reports a cost. 10 when not set. |
| `tokens` | a whole number | How many tokens both agents may use together, those read from a cache counted once. No limit when not set. |
| `base` | a text | What the branch starts from and the pull request goes into. `origin/main` when not set. |
| `branch_prefix` | a text | What the names of the branches begin with, 100 bytes at most and without a `/` at the end. Your handle when not set. |
| `commands` | a list of texts | The commands that the agent that does the work may run beside those of the checks. It may add arguments to them. |
| `variables` | a list of texts | The names of the variables of your terminal that every command of a run gets beside the ones all runs pass on. The agents get them too, unless yw keeps their program apart from your own setup. |
| `copy` | a list of texts | The files and folders that git ignores and every tree of a run gets from the checkout, by their paths from its top. 50 at most. |
| `prepare` | tables, each `[[run.prepare]]` | What makes a tree ready before an agent starts in it. |
| `clean_up` | tables, each `[[run.clean_up]]` | What is run each time a run lets go of a tree, for what `prepare` started or made outside it. |
| `checks` | tables, each `[[run.checks]]` | What judges the work, in the order it is run. One at least. |
| `extensions` | tables, each `[[run.extensions]]` | The programs that are plugged in. A check or an executor names one by its `extension`. |
| `executors` | tables, each `[[run.executors]]` | Other places than this machine for commands. A command of `prepare`, `checks` or `clean_up` names one in `on`. |
| `before_push` | tables, each `[[run.before_push]]` | What judges the work once more before the branch is pushed, run outside the tree. |
| `views` | tables, each `[[run.views]]` | What takes a picture of how something looks, before the work and after it. 12 at most. |
| `refs` | `true` or `false` | Whether each commit refers to the GitHub issues of the run's items, as `Refs #42`. |
| `labels` | the table `[run.labels]` | The labels of the pull request, and of issues whose delivery or closing is proven. |
| `describe` | `true` or `false` | Whether the pull request and its commits tell the title of the item and the agent's account of the work, to everybody who can read the repository, and whether every member of the project can read the story of the change. |
| `pull_request` | the table `[run.pull_request]` | How the pull request opens. |
| `ci` | the table `[run.ci]` | How the run waits for the checks on its open pull request. Without this table it does not wait. |

## `[run.implementer_profile]`, `[run.reviewer_profile]`, `[run.profiles.<name>.implementer_profile]`, `[run.profiles.<name>.reviewer_profile]`

The options of one agent.

| Key | Takes | What it says |
|---|---|---|
| `model` | a text | The model. The program's own choice when not set. |
| `reasoning_effort` | a text | How much the model reasons, in a word the program knows, like `high`. The program's own choice when not set. |
| `timeout` | a text | How long one turn of the agent may take, like `30m`, within the time left in the run. Only that time when not set. |
| `environment` | a table of texts | Variables for this agent alone, each with its value in quotes. |
| `tool_servers` | a list of texts | The names of the tool servers it can use. Only an agent that does the work has any. |

## `[[run.tool_servers]]`

A tool server, which has either a `command` or a `url`.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What the profiles call it: letters, digits, `-` and `_`, 40 characters at most, no two `_` in a row and none at the end. No two servers have the same name. |
| `command` | a text | The program that is the server, started without a shell. |
| `arguments` | a list of texts | What the program is given, one argument each. They go with a `command`. |
| `url` | a text | The address of the server, which begins with `http://` or `https://`. |
| `headers` | a table of texts | The headers it is sent, each with the name of the variable that holds its value. The variable stands in the `environment` of the agent or in `variables`. They go with a `url`. |

## `[run.profiles.<name>]`

Other agents for one run. It has one key at least. A role with neither a program nor options here keeps the agent of `[run]`. Any other gets only the options said here, and the program of `[run]` when none is named.

| Key | Takes | What it says |
|---|---|---|
| `implementer` | a text | The name of the program that does the work. |
| `reviewer` | a text | The name of the program that reviews. |
| `implementer_profile` | the table `[run.profiles.<name>.implementer_profile]` | The options of the agent that does the work. |
| `reviewer_profile` | the table `[run.profiles.<name>.reviewer_profile]` | The options of the agent that reviews. |

## `[[run.prepare]]`, `[[run.clean_up]]`, `[[run.before_push]]`

A command of a stage, which succeeds when it exits with status 0.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two commands of a stage have the same name. |
| `command` | a text, required | The command, run by `sh` at the top of the tree. One of `before_push` runs in a private directory outside it. |
| `on` | a text | The executor that it runs on, by its name in `[[run.executors]]`, and on this machine when none is named. A command of `before_push` names none. |

## `[[run.checks]]`

What judges the work in one check: either a `command` or an `extension`.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a person calls it. No two checks have the same name. |
| `command` | a text | The command, run by `sh` at the top of the tree. The work passes when it exits with status 0. |
| `on` | a text | The executor that the command runs on, by its name in `[[run.executors]]`, and on this machine when none is named. It goes with a `command`. |
| `extension` | a text | The extension that judges the work, by its `id`: one of yw itself, such as `yw.headers`, or one whose manifest stands in `[[run.extensions]]`. |
| `settings` | a table of texts, lists of texts, whole numbers and `true` or `false` | What the extension is set to. They go with an `extension`. `yw extension check` tells which settings one takes. |

## `[[run.extensions]]`

A program that is plugged in. It is used when a check or an executor names it. Once one of them does, every manifest listed has to be there and in order.

| Key | Takes | What it says |
|---|---|---|
| `manifest` | a text, required | The full path of its manifest. The manifest and the program lie outside the checkout and its worktrees. |
| `variables` | a list of texts | The names of the variables of your terminal that it gets, beside those that all runs pass on: the same ones that its manifest asks for. |

## `[[run.executors]]`

Another place than this machine for commands of a run, which an extension lends.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What a command calls it in `on`: 1 to 40 lowercase letters, digits and `-`, a letter or a digit first. No two executors have the same name. |
| `extension` | a text, required | The extension that lends the place, by its `id`. Its manifest stands in `[[run.extensions]]`. |
| `settings` | a table of texts, lists of texts, whole numbers and `true` or `false` | What the extension is set to. `yw extension check` tells which settings one takes. |
| `needs` | the table `[run.executors.needs]` | What the place has to have. A place that lacks any of it is not used, and the run waits for you. |

## `[run.executors.needs]`

What a place has to have. What is not said does not matter.

| Key | Takes | What it says |
|---|---|---|
| `isolation` | `"none"` or `"container"` or `"machine"` | How far it is kept apart, at least. |
| `network` | `"none"` or `"open"` | What of the network it reaches, exactly. |
| `tools` | a table of texts | The tools, each with the version that its own begins with: `8.3` takes `8.3.12` and not `8.30`. |
| `services` | a list of texts | The services that commands reach there, by name. |
| `memory_mib` | a whole number | The memory, in MiB, at least. |

## `[[run.views]]`

A command that takes a picture of how something looks.

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What it is called: 1 to 40 lowercase letters, digits and `-`, a letter or a digit first. No two views have the same name. |
| `command` | a text, required | The command, run by `sh` at the top of the tree. It leaves a PNG file at the path in `YW_VIEW_FILE`. |
| `needed` | `true` or `false` | Whether the run waits for a person when there is no picture after the work. |
| `timeout` | a text | How long the command may take. `5m` when not set. |

## `[run.labels]`

The labels of the work of a run. Each has to be there already. The run adds `pr`, and `yw run reconcile` adds `delivered` and `closed` once their verifier proves them.

| Key | Takes | What it says |
|---|---|---|
| `pr` | a text | The label of the pull request that a run opened. |
| `delivered` | a text | The label of an issue whose work is proven to be in a release. It needs `delivered_verifier`. |
| `closed` | a text | The label of an issue that the factory is proven to have closed. It needs `closed_verifier`. |
| `delivered_verifier` | the table `[run.labels.delivered_verifier]` | The program that proves that a release holds the work. |
| `closed_verifier` | the table `[run.labels.closed_verifier]` | The program that proves that the factory closed the issue. |

## `[run.labels.delivered_verifier]`, `[run.labels.closed_verifier]`

A program that proves what a label says, held to its path and the digest of its file.

| Key | Takes | What it says |
|---|---|---|
| `program` | a text, required | The absolute path of the program, outside the checkouts. |
| `sha256` | a text, required | The SHA-256 digest of the program's file, in 64 lowercase hexadecimal digits. |
| `timeout` | a text, required | How long one issue may take, like `10s`. A minute at most. |

## `[run.pull_request]`

How a run opens its pull request.

| Key | Takes | What it says |
|---|---|---|
| `draft` | `true` or `false` | Whether it opens as a draft, which a person marks ready for review. |
| `template` | `true`, `false` or `"own"` | Which template the agent's account of the work fills: `true` for the repository's, `"own"` for yours in `.git/yw/pull_request.md`. It needs `describe = true`. None when not set. |

## `[run.ci]`

How a run waits for GitHub's checks on the commit it published.

| Key | Takes | What it says |
|---|---|---|
| `timeout` | a text | How long one commit is waited for. `2h` when not set. |
| `every` | a text | How often GitHub is asked. `30s` when not set. |
| `required` | a list of texts | The checks that must have accepted the commit, beside every other that started. |
| `person` | a list of texts | The checks whose refusal is yours to settle, never the agent's. |
| `bring_in_base` | `true` or `false` | Whether the base is brought into the pull request when only checks of `person` refuse the commit and the newest commit of the base passes them. It needs a name in `person`, and Git 2.41 or newer. |
| `reruns` | a whole number | How many times refused and cancelled jobs run again on one commit. 0 when not set. |
| `comment` | a text | What is said on the pull request once for each accepted commit: one line that names the commit as `{commit}`. Nothing when not set. |

## `[[run.pipelines]]`

Which pipeline the runs of items with a label follow.

| Key | Takes | What it says |
|---|---|---|
| `label` | a text, required | The label, of the item in yw or of its issue on GitHub. Neither case nor the number of spaces tells two labels apart. |
| `use` | a text, required | The name of the pipeline: `feature`, or that of a file `.git/yw/pipelines/<name>.toml`. |
