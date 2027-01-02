# Check changes that go out together

Two pull requests can pass their checks one by one and still break each other. `yw candidate` joins the changes that are
to go out at once, runs your project's own checks on the result, and when they fail finds the changes that cause it. It
merges nothing into your branches. What passed can go out from here too, once a person approved it:
[Approve and publish a release](publishing.md).

This page is for whoever puts a release or a shared test build together. You need macOS or Linux, Git 2.41 or newer, a
checkout of the project and a yw newer than 0.9.1 ([install](../README.md#install)). A server and a sign-in are needed
only when the changes name their work items.

## Check your first candidate

Run everything here at the top of the checkout. A **candidate** is a base, the changes that are joined to it, and the
commands that check the result.

1. Write `.git/yw/release.toml`, and make the folder when it is not there. Where there is a `.git/dibs`, write the file
   into that one. In a linked worktree, use the `.git` of the main checkout. The file is yours alone: Git does not track
   what is in `.git`.

   ```toml
   [[candidates]]
   name = "test-build"
   base = "origin/main"
   recipient = "staging"

   [[candidates.prepare]]
   name = "install"
   command = "npm ci"

   [[candidates.checks]]
   name = "tests"
   command = "./test.sh"
   ```

   Put the commands of your project in place of `npm ci` and `./test.sh`. They run in a new worktree, which holds only
   what Git tracks: no installed packages, no `.env`, no build output. `prepare` makes there what the checks need.

2. See what would be joined. Name each change by a branch, a tag or a commit; a branch of a remote is fetched first.

   ```sh
   yw candidate show test-build --change origin/rates --change origin/totals --change origin/taxes
   ```

   ```text
   test-build 1bd4daee6cab for staging, on origin/main at bf437c2e1447:
   1. origin/rates at 07bb2d3be291 (adds 1 commit): Read the shipping rates from a file
   2. origin/totals at f1e76ebc8623 (adds 1 commit): Round every total once
   3. origin/taxes at 1fbe25f51ffc (adds 1 commit): Add the tax to each line
   Made ready by: install
   Checked by: tests
   At most: 25 trials in 2 hours
   No change names its work item, so what blocks them there is not known.
   Nothing was joined or checked: yw candidate check does that.
   ```

   `1bd4daee6cab` is the beginning of the candidate's id. `adds` counts the commits that come in with a change and that
   neither the base nor a change above it holds. All of them go out, so look closer when a change adds more than it
   should.

3. Check them:

   ```sh
   yw candidate check test-build --change origin/rates --change origin/totals --change origin/taxes
   ```

When the candidate passes, the report ends with the commit that the changes make, and the exit status is 0:

```text
Passed: the changes join, and every check passes on the result, cd5b8cf80b618ed3668985d133a1cd2e77986ed0.
```

When `totals` and `taxes` break each other, the exit status is 1, and the report says so, with the commands that show
it. Some lines are left out here:

```text
The end of what 'tests' printed in trial 1:
   | cart total: expected 12.40, got 11.90
origin/totals, origin/taxes make 'tests' fail together. None of them can be left out of that: without it the failure is
gone. Other changes may cause the same failure too.
To see it by hand, at the top of a checkout:
  git worktree add --detach ../candidate-1bd4daee6cab bf437c2e14477b8a92ccdbc921c2b3a0878a6bdb
  cd ../candidate-1bd4daee6cab
  git merge --no-edit f1e76ebc86231d4dabd1f9189105aa37464d1598
  git merge --no-edit 1fbe25f51ffcdd62a08afcb1be3613bb5fcb4a53
  npm ci
  ./test.sh
```

To do this from a web page, see [Check from the browser](#check-from-the-browser).

## What a check does

A check makes **trials**. One trial joins some of the changes to the base, one after another, and runs the commands of
`prepare` and then all of `checks` on the result, in a worktree beside your checkout. The worktree is gone when the
check ends.

1. The first trial joins all of the changes. When everything passes, the check is over.
2. A command that fails is tried once more on the same changes, and then on the base alone. So one that fails at random,
   or without the changes too, is told as such and blamed on nobody. Changes that do not join are not tried again: Git
   answers the same every time.
3. Then yw tries fewer and fewer of the changes, until it has some that fail together. It tries them without each one in
   turn, and once more as they are. Only when all of that agrees does it say that none can be left out.

What a change needs is always joined with it and before it. yw knows of that from three places:

- the history: a branch that was begun on another one holds its commits;
- your list of the changes, where it says `needs`;
- the work items, where one waits for another. A change whose item waits for something that is neither done nor among
  the changes is refused.

A candidate is known by its base, its changes with their commits and their order, its commands and its recipient. When
one of them differs, it is another candidate, and the result of the old one says nothing of it. The commits are looked
up when a check begins; what a branch does after that changes nothing in the check.

## Set up a release

[The keys of `release.toml`](release-settings.md) lists every key with what it takes. These are the choices to make.
`variables`, `clean`, `trials` and `timeout` belong to the candidate: write them directly below `recipient`, above the
tables of its commands.

### Give the commands what they need

Every trial runs all commands of `prepare`, each only when the one before it passed.

- **Packages, private files, a build:** make them in `prepare`. What it makes is there for all checks of the trial. Copy
  a private file by its full path, as in `cp /path/to/checkout/.env .`.
- **Files that Git tracks:** a command that changes one has failed, so install in a way that leaves the lock file alone,
  such as `npm ci`. Before the next check, yw puts the file back and removes what the command added.
- **Variables:** the commands get only a few of your terminal's, such as `HOME` and `PATH`, and those that you name:
  `variables = ["DATABASE_URL"]`.
- **Databases, ports and running services:** yw resets nothing outside the worktree. Have `prepare` do that.
- **A clean start:** trials share one worktree. What Git ignores, such as a cache or a build directory, stays from one
  to the next, which makes them fast. The report marks such a trial with `(in a used tree)`. Set `clean = true` when
  leftovers can change a result.

### Have a command list the changes

With a command that lists the changes, `yw candidate check test-build` needs no `--change`. This one takes the open pull
requests with the label `ready` from GitHub. It needs the [GitHub command line](https://cli.github.com), signed in. Put
the table below the `[[candidates]]` it belongs to.

```toml
[candidates.changes]
command = '''
gh pr list --label ready --limit 100 --json number,headRefOid,title --jq '{changes: map({
  id: "#\(.number)", revision: .headRefOid, title})}'
'''
```

Any command will do that prints this within five minutes:

```json
{"changes": [
  {"id": "#41", "revision": "07bb2d3be2912229cacef8e582e4583cc35d1fe3", "title": "Read the shipping rates from a file"},
  {"id": "#42", "revision": "f1e76ebc86231d4dabd1f9189105aa37464d1598", "needs": ["#41"], "item": "gh:acme/widgets#12"}
]}
```

| Key | Value |
|---|---|
| `id` | What you call the change, on one line. No two changes share one. |
| `revision` | The full name of its commit. A commit that is not in the checkout is fetched from the remote of the base. |
| `needs` | Optional. The ids of the changes that have to go out before it. |
| `item` | Optional. The work item it was made for, which the project has to have in yw. |
| `title` | Optional. What it is about. The first line of the commit's message is taken otherwise. |

The changes are joined in the order of the list, but for what they need. Other keys are ignored.

To leave a change of the list out, give `--without '#42'`. A branch that was begun on `#42` can bring some of its
commits all the same. When that branch holds all of `#42`, yw refuses. When `#42` has grown since, the report says how
much goes out: `4 of the 5 commits of #42 go out with #43`. Leave both out, or bring `#43` onto the base without `#42`
first.

Name the `item` when your project's issues are work items in yw. Then yw asks the server what each item waits for, and
`yw candidate tell` can write on them. This takes a [sign-in](../README.md#configuring-a-client). For issues that a pull
request closes, add `closingIssuesReferences` to the `--json` list of the command above, and write this in place of its
`title`:

```text
title, item: (.closingIssuesReferences[0] | if . then "gh:\(.repository.owner.login)/\(.repository.name)#\(.number)" else null end)
```

### Choose what the changes are joined to

- `base = "origin/main"` joins them to a branch: a shared test build, or a release from what is merged and what is not.
- `base_tag = "v*"` joins them to the last release: the tag of that kind with the highest version. `v1.10` is higher
  than `v1.9`. A word that means a version is only tried out makes it lower: `v2.0-rc.1`, `v2.0b1` and `v2.0-next.3`
  are lower than `v2.0`. Higher is one with a word for what comes after a release, like `v2.0-p1`, `v2.0-hotfix1` or
  `v2.0-sp2`, with a number, like `v2.0-1`, or with anything behind a `+`. Single letters count by the alphabet: `v1.1b`
  is higher than `v1.1a`. With a word that yw does not know, like `v2.0-acme1`, or with two different words behind one
  version, the commits decide: the last release is the tag that holds the commits of the others. When none does, yw
  names two of them and joins nothing. A tag on something else than a commit is no release. yw asks the remote `origin`
  for its tags, or the only remote when it has another name, and counts those that only your checkout has too: when a
  tag was deleted at the remote, delete it here with `git tag -d`. `yw candidate show` names the tag. For an older line
  of versions, write its own pattern, like `v1.*`. What was merged after the tag and before a branch began comes in with
  that branch, and counts among what it adds. A change that is merged already may be named too, by its commit.

A change that the base holds already is listed as such and not joined.

### Give it enough time

A check may make 25 trials in 2 hours. When it begins to look for the cause, yw prints how many more trials that can
take: two changes to blame out of ten take up to 12, after the three that came before. With checks of 20 minutes, that
is 5 hours:

```toml
timeout = "6h"
```

What was not reached can be tried later, with `--continue`.

### Name the checks

yw compares which check fails, and not why. When `tests` fails for two reasons, it can take one for the other. Several
checks with names of their own, such as `unit tests` and `checkout tests`, tell more than one that runs everything.

All checks of a trial run, also after one failed. The cause is looked for of the first that fails; the report names the
others.

### Say when a failure is nobody's fault

End a command with exit status 75 when something it needs is out of order, such as a package server that does not
answer. yw runs it again after one minute and after five more, and then gives the trial no answer. An answer that is
missing is never counted against a change.

## Read the result

| The report says | What it means | What to do |
|---|---|---|
| `Passed: …` | The changes join, and every check passes on the result. | Release them in your own way, or [have them approved and published](publishing.md). The commit that is named holds them all: `git worktree add --detach ../test-build <commit>` puts it in a folder. |
| `… makes 'tests' fail by itself.` | One change is enough for the failure. | Correct it, or check the rest with the command that the report gives. |
| `… make 'tests' fail together. None of them can be left out of that …` | Without any one of them the failure is gone. | Correct one of them, or check the rest with a command that the report gives. |
| `… Whether it takes all of them is not known: …` | The failure is there with these changes, and may be there with fewer. Below stands what was not tried, or did not tell. | Where the report gives a command with `--continue`, go on with it. Where a trial did not tell, read how it ended. |
| `… does not join the base` | The change and the base disagree on the files that are named. | Bring it up to date with the base. |
| `… does not join the base with …, which it needs` | The change and the base disagree once the change it needs is joined. | Bring both up to date with the base. |
| `… do not join each other` | The changes disagree on the files that are named. | Bring one of them up to date with the other. |
| `Not steady: …` | The same command failed and passed on the same commits. | Mend it. Until then no result of it can be trusted. |
| `The base fails: …` | The command fails without any of the changes too. | See first whether it lacks [something from `prepare` or a variable](#give-the-commands-what-they-need). Otherwise mend the base. |
| `No answer: …` | Something the trials need was not there, such as a program. It says nothing against the changes. | See first whether a command lacks [something from `prepare` or a variable](#give-the-commands-what-they-need). Put that right, and go on with `--continue`. |
| `No answer: … before it was known whether the changes break a check.` | A check failed, but the trials or the time ran out before it was tried once more and on the base. | Allow more [`trials` or a longer `timeout`](#give-it-enough-time), and go on with `--continue`. |

A result without one of the changes is not known until you check it: other changes can break as well.

## Go on after a check

Every candidate that was checked in the repository stays on your computer. `yw candidate list` names them, each with the
beginning of its id. `report`, `tell` and `remove` take that beginning.

```sh
yw candidate list
yw candidate report <id>
```

**Go on with a check** that was stopped, ran out of trials or time, or had a trial without an answer: give the same
command with `--continue`. What was tried is not tried again, but for trials without an answer or without a program that
the machine may have by now. `trials` and `timeout` count from the start. This holds only while the candidate is the
same. Once `origin/main` or a branch moved, yw says that nothing is kept of this candidate and checks it from the start.
For a long check, put the full commit in `base` and name the changes by their commits.

**Tell the work items** of the changes that break the candidate: `yw candidate tell <id>` writes one note on each. It
needs a [list that names the `item`](#have-a-command-list-the-changes) of the changes. A note holds the commits, whether
each of them is needed, and the commands of `release.toml` that show the failure, but nothing of what they printed.
Every member of the project reads notes, so keep secrets out of the commands. Giving the command again writes no second
note.

**Write the description of a release:** `yw candidate report <id> --notes` prints the changes as a list in Markdown,
with the title and the work item of each.

**Remove a candidate:** `yw candidate remove <id>` deletes its record, what its commands printed, and the refs that hold
its commits. Until then they stay; only another check of the same candidate without `--continue` replaces them. While
[its publication](publishing.md) is under way yw refuses, because the publication cannot be finished without them.

yw keeps the records under `candidates/` in its [state directory](../README.md#configuring-a-client), and the joined
commits under `refs/yw/candidates/` of the repository. `git push --mirror` sends these refs too.

## Check from the browser

While `yw run listen` runs in the checkout, you check, propose and remove its candidates on the page **Candidates** too.
[The help of the pages](guide/candidates.md) tells how. The listener gives the same commands as you would in a terminal,
so the same rules hold, and each list shows what the other way made. This is what differs:

- **Variables** come from the terminal or the service in which the listener was started. The page names those that are
  missing there. End the listener and start it again after you set one.
- **Branches** are taken from the remote of the `base` in `run.toml`, as they stand there when the check begins. Without
  a `run.toml` that is the remote of the scenario's `base`, or with `base_tag` `origin` or the only remote. A branch
  that is only on your computer, and a pull request from a fork, cannot be picked: name them with `--change` in a
  terminal.
- **The commands of `release.toml`** are not on the page. It shows their names, and the end of what the failed ones
  printed. `yw candidate report <id>` shows the rest.
- **A check goes on** when the listener ends. The next listener tells the page what came of it.

Only you see the candidates of your machine there, until you propose one. [Who can start a run on your
machine](operations.md#who-can-start-a-run-on-your-machine) says what somebody with your sign-in could do.

## What to know before you rely on it

- The commands run the code of every change, with your rights on this computer. Git finds no stored sign-in and no SSH
  key there, but the code can get around that: this is no sandbox. Check only changes whose authors you trust.
- A change can weaken a check that reads its rules from the worktree. A result says that the checks passed as the joined
  changes have them.
- The changes that are found are enough to cause the failure. Others can cause the same one.
- One check runs at a time in a repository. When yw itself is killed (`kill -9`), a command it started can run on for a
  while. The next check removes the worktree.

## Exit status and JSON

| Status | Meaning |
|---|---|
| 0 | The candidate passed; for the other commands, it is done. |
| 1 | The candidate did not pass, another check runs in this repository, or `tell` has nothing to write or nowhere to write it. |
| 2 | Nothing was checked: the file, the list or the changes cannot be used, or a remote refused. |
| 3 | There is no answer: something the check needs was not there, the trials or the time ran out too early, you stopped it, the server cannot be reached, or a remote did not answer in time. |

With `--json` every command prints its answer as JSON. That of `check` and `report` holds the `candidate`, its `verdict`
with a `kind` (`passed`, `broken`, `unsteady`, `base_fails` or `no_answer`), `is_minimal`, every one of the `trials`,
the directory of their `outputs`, the commands that `reproduce` the failure, and those that lead on as `next`.

## When nothing is checked

| Message | What to do |
|---|---|
| `There is no ….git/yw/release.toml. …` | Write the file, as [above](#check-your-first-candidate). |
| `….git/yw/release.toml is not valid: …` | Correct what the message names. |
| `… has no candidate release. It has: test-build.` | Give a name that stands in the file. |
| `No command lists the changes of test-build. Name each with --change.` | Name the changes, or add a [command that lists them](#have-a-command-list-the-changes). |
| `The command that lists the changes failed (exit status: 1): …` | Run the command by hand at the top of the checkout. It gets few of your variables: name the others it needs, such as a token, in `variables` of `[candidates.changes]`. |
| `… is no commit here` | Correct the name of the change or the base. A commit or a tag has to be in the checkout: run `git fetch` first. |
| `… could not be fetched: the remote has no such branch, or does not let you read it` | Check the name, your network and your sign-in with `git fetch`. |
| `there is no change to join: none is listed, the base holds them already, or they are left out` | Nothing waits to go out. If something should, see what the command that lists the changes prints. |
| `#42 needs #41, which is left out (…); leave #42 out as well, or neither` | Do one of the two. |
| `#42 needs item …, which none of the changes brings (…)` | The work item of the change waits for another. Add the change that brings it, or correct the item when it does not wait. |
| `#42 is listed for the item gh:acme/widgets#12, which the project does not have.` | Have the list leave `item` out for such a change, or bring the issue into the project with `yw new gh:acme/widgets#12`. |
| `no tag is like v*; correct base_tag, or name a base` | Nothing was released under such a tag yet. Write the pattern of your tags, or `base` with a branch or a commit. |
| `which of the tags v2.0-acme1 and v2.0 is the later release is not known, and neither holds the commit of the other; name a base` | Run `git fetch --tags`, and write the right tag as `base` in place of `base_tag`. Or write a pattern that fits only one of them. |
| `the commit of the tag v2.0 is not here, and the remote did not give it` | Run `git fetch origin tag v2.0`, or with the name of your only remote in place of `origin`. When the remote does not have that tag, delete it here with `git tag -d v2.0`. |
| `the tags like v* could not be read: none of the remotes … is called origin` | yw does not guess which of several remotes has your releases. Rename that one: `git remote rename <its name> origin`. |
| `#42 is at …, which is not here, and none of the remotes … is called origin` | yw does not guess which remote has the commit either. Fetch it with `git fetch <the remote>`, or rename that remote as above. |
| `#42 is at …, which is not here, and the remote did not give it` | Check that the branch of the change is pushed, and that you may read it with `git fetch`. |
| `the tags like v* could not be read: …` | Check your network and your sign-in with `git ls-remote --tags origin`, or with the name of your only remote in place of `origin`. When it asks for a password, store the sign-in: yw never asks for one. |
| `… have no commit in common here; a shallow clone may not show the one they have` | Run `git fetch --unshallow`. |
| `Another candidate of this repository is being checked. Wait for it, or stop it.` | Wait, or press Ctrl+C where it runs. |
| `Joining changes without the settings of this machine takes Git 2.41 or newer, and this is …` | Update Git. |
