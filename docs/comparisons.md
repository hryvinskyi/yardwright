# Compare agents on tasks you know the outcome of

Is another model worth its price? Does a new instruction help, or does it break what worked? `yw compare` has two or
more configurations of agents do the same tasks, which your team solved before. It judges every piece of work by checks
that the agents do not see, and shows what was accepted, what broke, how long it took and what it cost. It pushes
nothing, opens no pull request and changes nothing in your checkout.

This page is for whoever sets up the agents of a project. You need macOS or Linux, a yw newer than 0.9.1
([install](../README.md#install)), a full clone of the project, and the
[settings of runs](../README.md#runs-a-work-item-taken-to-a-pull-request) with which `yw run` works there. A comparison
needs no server and no sign-in to yw. **Its agents cost money**, up to a budget that you set.

## Make your first comparison

Run everything here at the top of the checkout. A **configuration** is one way to do the work: an agent's program, its
model, its instructions, the steps of the run. A **task** is a change that your project has already, together with the
commit before it. An **attempt** is one configuration doing one task once.

This example compares two models on a fault that was mended long ago: a refund of zero was charged a fee.

1. Make a folder for the comparison. Where there is a `.git/dibs`, make it in that one. In a linked worktree, use the
   `.git` of the main checkout. Git does not track what is in `.git`, so no agent finds it in its tree.

   ```sh
   mkdir -p .git/yw/comparisons/models/hidden/tests
   cp .git/yw/run.toml .git/yw/comparisons/models/run.toml
   ```

   The copy holds what all configurations share. Set `budget_usd` under its `[run]` to what one attempt may cost, `2` in
   this example. Without that key it is 10 dollars.

2. Find the commit that solved the task, and the one before it:

   ```sh
   git log --oneline -- src/lib.rs
   git rev-parse <solution> <solution>^
   ```

   Put the commit from the list in place of `<solution>`. The second line of the answer is where the work begins.

3. Write what the agents are told into `.git/yw/comparisons/models/zero-refund.md`. Say what was known at that time, and
   nothing of the solution:

   ```text
   A refund of zero is charged the fee of 30 cents. It has to be free.
   ```

4. Write the hidden check. It asks for what the task was about **and** for what worked before. Here it is the test
   `.git/yw/comparisons/models/hidden/tests/accept.rs`:

   ```rust
   #[test]
   fn only_a_refund_of_zero_is_free() {
       assert_eq!([shop::fee(0), shop::fee(50), shop::fee(1000)], [0, 30, 40]);
   }
   ```

5. Write `.git/yw/comparisons/models/comparison.toml`, with your two commits by all of their digits:

   ```toml
   contract = 1
   title = "Which model keeps the fees right"
   settings = "run.toml"
   attempts = 2
   budget_usd = 10

   [[configurations]]
   name = "careful"
   run.implementer_profile.model = "example-model"

   [[configurations]]
   name = "quick"
   run.implementer_profile.model = "example-quick"

   [[tasks]]
   name = "zero-refund"
   at = "c1859e14a10375f88a33d8fa0130031c36c9dead"
   title = "Charge nothing for a refund of zero"
   text = "zero-refund.md"
   solved_by = "53a5522e167989e3194afca8a73837fef268af14"

   [tasks.accept]
   files = "hidden"
   checks = [{ name = "fees", command = "cargo test --offline --quiet --test accept" }]
   ```

   Put models that your agent's program knows in place of `example-model` and `example-quick`, and the command of your
   project in place of `cargo test …`.

6. Look at the tasks. This starts no agent and costs nothing:

   ```sh
   yw compare check models
   ```

   ```text
   Which model keeps the fees right: careful, quick
   4 attempts: 1 task, done 2 times by each of the 2 configurations.
   All attempts together may cost $10.00. One begins only when all that it may cost is left.
   Agents and commands work as you: they can read what you can, this checkout too.

   zero-refund: can be compared
   ```

   `can be compared` means that the hidden check refused the state before the work and accepted the known solution.

7. Make the comparison. yw says once more what it may cost, and asks before it begins:

   ```sh
   yw compare run models
   ```

The attempts are made one after the other. At the end stands the report. Some lines are left out here, and paths are cut
short:

```text
Comparison c-370ff401: Which model keeps the fees right, begun 2026-12-31 07:00 UTC
4 attempts asked for, 4 made, 4 with a verdict. $8.42 of $10.00 left.

careful
  accepted: 2 of 2 made, 2 with a verdict
  time: median 4s, from 4s to 4s
  cost: $1.23; $0.615 for each accepted one

quick
  not as careful: run.implementer_profile.model
  accepted: 0 of 2 made, 2 with a verdict
  time: median 2s, from 2s to 2s
  cost: $0.35; none was accepted

quick beside careful, turn by turn: only of careful 2
  regression on zero-refund: careful has 2 accepted, quick 0

Attempts:
  1 zero-refund by careful, turn 1: was accepted (4s, $0.615)
  2 zero-refund by quick, turn 1: was not accepted: the check 'fees' failed (exit status: 101). What it printed is in …
```

The second model made small refunds free as well. Its work passed the project's own tests, and only the hidden check
shows what it broke.

## What an attempt is

1. yw makes a new repository beside your checkout. It holds the history up to the commit in `at`, and nothing later. Its
   one branch is `main`. It has no tag and no remote, so a command that names `origin/main` fails there. The files that
   the settings `copy` are brought from your checkout, as they are at that moment. A `.yw.toml` among them stays behind:
   every attempt has one of its own, which leads to no server.
2. The agents work there as in a [run](operations.md#local-runs): `prepare`, the work, the project's own checks, the
   review and its rounds, within the limits of the settings. It stops where a run would push. The commands of
   `before_push` are not run, and the report says so.
3. The finished work is taken into a second repository. yw lays the files of `accept` over it, prepares it by the shared
   settings, and runs the checks of the task there. What a configuration says of `prepare` or of its own checks changes
   nothing in how it is judged.
4. The commands of `clean_up` run, and both repositories are deleted before the next attempt begins. What stays is the
   record, what the programs printed, and the work as a patch.

The attempts take turns: each configuration does the task once before any of them does it again, and another one begins
each time. So a slow hour of a provider does not fall on one of them alone.

An attempt has no server of yw and no token of yours for it. Of the variables of your terminal, agents and commands get
those that they get in a run, and none that begins with `YW_` or `DIBS_`. yw sets a few of its own for them, such as
`YW_STATE_DIR`, which names a folder of the attempt.

## Set up a comparison

[The keys of `comparison.toml`](comparison-settings.md) lists every key with what it takes. These are the choices to
make.

### Choose the tasks

A comparison says something of the tasks in it, and of no others. Take changes like those that you want done.

- **The checks decide.** Have them ask for what the change was about and for what it could break. When a task has no
  check for that, the comparison does not see it. The tests that came with the solution are a good beginning:
  `git show <solution>:<path>` prints one.
- **`solved_by`** names the commit that solved the task. yw proves with it that the checks can pass. Without it a
  refusal can also mean that the check is wrong, and the report says that nobody showed otherwise.
- **`keep`** names tracked files that are judged as they were before the work, such as `keep = ["tests"]`. An agent that
  weakens a test gains nothing by that. The report names the files that it changed. Write the paths from the top of the
  project: nobody tells you of one that names nothing.
- **`known`** is a folder with what your team knew at that time, such as notes that are not in the repository. Every
  attempt finds its files in the tree. The known solution is judged without them, so put what the checks need into
  `files` of `[tasks.accept]`.
- **Exit status 75** of a check says that something other than the work made it fail, such as a package server that does
  not answer. yw runs it again after one minute and after five more. After that the attempt has no verdict, and counts
  against nobody.

`yw compare check` names a task that cannot be compared, with the reason. `yw compare run` leaves such a task out.

### Describe the configurations

The first configuration is the one that the others are held against, so begin with what you use today. Each names only
what differs from the shared settings:

- **`run`** takes the keys of [`[run]`](run-settings.md): `run.reviewer_profile.model`, `run.time`, `run.budget_usd`.
- **`pipeline`** names another order of steps, one of the checkout's own
  [pipelines](operations.md#give-runs-an-order-of-their-own). One in which a person approves something is refused,
  because nobody is there to do it.
- **`files`** is a folder that is laid into the tree before the work, such as other instructions or skills. They are not
  part of the work.

Change one thing at a time. When two things differ, the report lists both and says that it does not know which of them
made the difference.

A tool server or an extension can write outside the attempt, to a shared database for example. So yw refuses a
configuration that uses one until you name it in `allow_outside`. What it changes there stays, and the next attempt
finds it. This holds for every extension, also for a module and for the checks of yw itself, which write nowhere.

### Say how often and for how much

- **`attempts`** says how often each configuration does each task, up to 10 times. An agent does not do the same thing
  twice, so one attempt says little. Two configurations, five tasks and three attempts make 30 attempts.
- **`budget_usd`** at the top limits all attempts together, and the `budget_usd` of the run settings limits one. An
  attempt begins only when all that it may cost is left. When that is no longer so, the comparison ends, and the report
  names what was not made. To have all of them made, set it a little above the number of attempts times the
  limit of one.
- An attempt whose price nobody knows, because it ran out of time for example, counts by its whole limit.
- **`time`** in the run settings limits one attempt until its work is done: `prepare`, the agents and the project's own
  checks. Without that key it is `60m`. Judging comes on top: `prepare` once more, and the checks of the task, which
  have 10 minutes together unless `time` in `[tasks.accept]` says otherwise. Attempts are never made side by side, so
  the whole can take their number times all of that.

A few programs do not tell what their work costs, and no budget can stop them. yw refuses such a configuration until it
has `unpriced = true` and a limit in `run.tokens`.

## Read the report

| The report says | What it means | What to do |
|---|---|---|
| `accepted: 3 of 5 made, 4 with a verdict` | Five attempts were made. The checks accepted three and refused one. Of the fifth nothing is known. | Look under `Without a verdict` for the reason. |
| `cost: $1.23; $0.615 for each accepted one` | What all attempts of the configuration cost, as its programs tell it, and that sum divided by the accepted ones. Attempts that were not accepted or have no verdict are in it. | Compare the second number: a cheap model that fails often is not cheap. |
| `time: median 4s, from 4s to 4s` | How long the attempts with a verdict worked. Judging them is not in it. | Mind that attempts which a limit ended are in it too. |
| `ended by a limit` | The time, the money or the tokens of an attempt were used up. That counts as not accepted. | Read the attempt. Give all configurations more, when the limit was too tight for the task. |
| `needed a person` | The agent asked a question. That counts as not accepted. | Say in the text of the task what it asked for, or take it as the answer: this configuration needs you. |
| `its environment failed` | Something the attempt needs did not work, such as a command of `prepare`, or a file of `copy` that is gone. It counts for nobody. | Mend it, and compare again: `resume` does not make such an attempt a second time. |
| `undetermined` | It ended in a way that says nothing of the work: the program gave no usable answer, something changed files that Git tracks, or the finished work could not be made ready for the checks of the task, or they did not end in their time. It counts for nobody. | Read what was printed. When the checks were too slow, raise `time` in `[tasks.accept]`. A configuration that often ends so is hard to rely on, whatever its share of accepted work. |
| `regression on …` | The first configuration was accepted more often on this task, and no attempt without a verdict can explain that. | Compare the patches of the two. |
| `possible regression on …` | The same, but attempts without a verdict could explain it. | See why they have no verdict, and compare again with more `attempts`. |
| `under other conditions than …` | The configuration had another limit, other checks or the like, and not only another agent. | Do not read the difference as one of the agents. |
| `not made: the budget does not reach for it` | What was left did not cover the limit of the next attempt. | Compare again with a larger `budget_usd`. |
| `does not count` | You stopped the attempt, or it could not begin, or something that the comparison is made from changed meanwhile. In the last two cases the line below says what. | Mend what the line names, and go on with `resume`. It makes the attempt again when the budget still reaches for it. |

`improvement` and `possible improvement` say the same the other way round. yw does not say which configuration is
better: with a handful of attempts that is for you to judge. When the configurations do not have the same number of
verdicts, hold them against each other turn by turn, as the line `quick beside careful` does, and not by their totals.

The folder that the report names last has one folder for each attempt, by its number, with the work in `work.patch` and
what the programs printed. Look at the work that was accepted too: checks see only what they ask for.

## Go on, compare again, delete

Every comparison that was begun stays on your computer. `yw compare list` names them with their keys, such as
`c-370ff401`. For `show`, `resume` and `delete` the first digits of a key are enough.

- **`yw compare show <key>`** shows the report again. While the comparison is under way, it shows what has ended so far.
- **`yw compare resume <key>`** goes on with a comparison that you stopped with Ctrl+C, that was cut off, or that yw
  stopped because no attempt came to a verdict. **It begins at once, without asking**, and can spend what is left of the
  budget. The attempt that was under way is made again, and what it may have cost counts. What has ended is not done
  again, also where it has no verdict.
- **`yw compare run models`** once more makes a new comparison. The report names other comparisons that were made from
  exactly the same, and those with the same tasks but other settings or versions.
- **`yw compare delete <key>`** deletes the records, the patches and what was printed. It runs no command of `clean_up`.
  After `kill -9` or a power cut only `resume` runs them. It then begins the next attempt: press Ctrl+C there when you
  only want to delete.

A comparison goes on only from what it began with. When a task, a configuration, the settings, or the version of yw, Git
or an agent's program is another one, yw names that and stops. It looks after it has tried the tasks, before and after
each attempt, and at `resume`. An attempt during which something changed does not count. What it cost is spent, and
`resume` makes it again when the budget still reaches for it. So leave the files of the comparison alone while it runs,
and switch off the updates of your agents' programs.

yw notices a change in `comparison.toml`, in the shared settings or in a file of `pipelines` only at `resume`. One in
the files of `copy`, in a tool server or in the program of an extension it does not notice at all.

yw keeps all this under `comparisons/` in its [state directory](../README.md#configuring-a-client). The records hold the
names of variables and no values, but a program can print a value, and an agent can write one into its work.

## What to know before you rely on it

- **An attempt is no sandbox.** Agents, `prepare` and checks work with your rights and your home directory. An agent
  that looks for it can read your checkout, with the solution and the hidden checks in it, and the patches of earlier
  attempts. yw does not show them to it, but the path of its tree and the variable `YW_STATE_DIR` lead there.
- **The network stays open.** When the solution is public, an agent can find it there. A model may also have learned it.
  Tasks that nobody outside your team knows say more.
- **The limit of an attempt can be passed by a little.** A program tells what it spent when it has answered, so the last
  answer can go above.
- **The checks run the code that an agent wrote**, on your computer, as any test run does.
- **A comparison that yw could not end by itself**, because of `kill -9` or a power cut, leaves its repositories behind.
  `resume` cleans up after them and goes on. For that it has to read the files of the comparison and what is kept of it.
  When it cannot, it says where the repositories are and leaves them there.

## Exit status and JSON

| Status | Meaning |
|---|---|
| 0 | It is done. For `run` and `resume`: every attempt that the budget reaches for was made, whatever came of it. |
| 1 | A task would be left out, or all of them were; you did not agree; another process works with the comparison; something that it is made from has changed; a program did not say its version; or `show` has nothing to show yet. |
| 2 | The file or the checkout cannot be used, no such comparison is there, nobody could be asked, or yw could not go on, because a folder cannot be written for example. What was made before that is kept. |
| 3 | You stopped it, or as many attempts in a row as there are configurations ended without a verdict. `resume` goes on. |

With `--json` every command prints its answer as JSON. That of `run`, `resume` and `show` holds the counts of each
configuration, and how each compares to the first, under `shows`; every one of the `attempts`; the sums and versions
that the comparison was made from under `inputs`; and `money_left`. Money is in millionths of a dollar, and time in
milliseconds.

`run --yes` agrees without being asked, for a script.

## When nothing is compared

| Message | What to do |
|---|---|
| `There is no comparison models: …` | Give the name of a folder in `.git/yw/comparisons`, or the path of one. |
| `… is not valid: …` | Correct what the message names. |
| ``… an attempt of `quick` may cost more than the whole comparison`` | Raise `budget_usd` at the top, or set a smaller one in the run settings. |
| ``… the configuration `quick`: it uses the tool server …, which can write outside the attempt. …`` | Name it in `allow_outside` when it may, or [leave it out](#describe-the-configurations). |
| ``… the configuration `quick`: it names its implementer, and the shared settings have implementer_profile …`` | Name the `implementer` in the shared settings too, so that yw knows which program the options there are for. The same goes for the `reviewer`. |
| `The configuration quick: … does not tell what its work costs …` | Set `unpriced = true` and [a limit for its tokens](#say-how-often-and-for-how-much). |
| `This clone is shallow, …`, `This clone is partial: …` | Run `git fetch --unshallow` in a shallow clone. In place of a partial one, work in a full clone. |
| `zero-refund: would be left out: … is a submodule …`, `… is kept by Git LFS …` | Choose another task: yw does not fetch what lies elsewhere. |
| `zero-refund: would be left out: nothing is known of it before the work: …` | The tree of that commit could not be made ready, or a check could not run or did not end in time. The end of the message says which. Your `prepare` and `copy` of today have to work on the old commit too. For slow checks, raise `time` in `[tasks.accept]`. |
| `zero-refund: would be left out: its checks accept it before anything is done` | The checks do not ask for what the task was about. Add that. |
| `zero-refund: would be left out: its checks do not accept …` | The known solution does not pass. Run the check by hand on that commit; it may lack a [file, a variable](run-settings.md) or a command of `prepare`. |
| `Another process works with comparison …` | Wait for it, or stop it. |
| `… did not say its version when it was asked, …` | Run the program with `--version` by hand. When it answers, give the command again, or go on with `resume` when the comparison had begun. |
| `Something that the comparison is made from has changed since it began: …` | Put it back, or begin a new comparison. |
