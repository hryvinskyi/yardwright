# Keep a count from growing

Some numbers in a repository may only go down: silenced warnings, the entries of a baseline, calls of a function that
is on its way out. `yw ratchet` counts them in a change and refuses the change when it raises one. It needs Git and a
yw newer than 0.9.1 ([install](../README.md#install)), and no server, sign-in or project build.

This page is for whoever sets the rules of a repository and for whoever a check has just refused.

## Count something

1. Put `.yw-ratchet.toml` in the root of the repository:

   ```toml
   [[count]]
   name = "silenced lints"
   files = ["src/**/*.rs"]
   match = '#!?\[(allow|expect)\('
   instead = "Fix what the lint reports."

   [[count]]
   name = "PHPStan baseline"
   files = ["phpstan-baseline.neon"]
   sum = 'count: (\d+)'
   instead = "Fix the errors, and take their entries out of the baseline."
   ```

2. On a branch, run it in the checkout:

   ```sh
   yw ratchet --base main
   ```

A branch that silences one lint and removes one error from the baseline gets this answer, and exit status 1:

```text
Since 43dff98d345f:
silenced lints: 1 more
  src/lib.rs: 0 to 1
  Instead: Fix what the lint reports.
PHPStan baseline: 1 fewer
yw: This change raises 1 count that may only go down.
```

The numbers the repository has today need no record. The change is compared with the commit it starts from, so what
one change lowers, the next cannot raise again.

## What a count says

| Key | Value |
|---|---|
| `name` | What the count is called. No two counts share a name. |
| `files` | Patterns of the files to count in, from the root of the repository. `*` stays within one directory, `**` goes through any number of them, and `{js,ts}` is either. |
| `match` | A regular expression. Every place that fits it counts as one. |
| `sum` | A regular expression with one group in parentheses around a whole number. The numbers are added up. |
| `instead` | Optional. What to do instead of raising the count. It is printed when the count grows. |

A count has either `match` or `sum`. The expressions are those of Rust's
[`regex`](https://docs.rs/regex/latest/regex/#syntax): no look-ahead and no back-references. `^` and `$` stand for the
beginning and the end of a line.

## What is compared

- The change begins at the commit where the branch left `--base`, which is `origin/HEAD` when you name none. What
  happened on the base branch since then does not matter.
- The other side is the files on disk: committed, staged, edited and new ones. Files that Git ignores are left out.
- Only the sum over all files that `files` names decides, so moving code from one of them to another raises nothing.
- The rules are those of the commit the change starts from. A branch that removes a count, or edits its pattern, is
  still measured by the old one, and the answer says that the file is changed. A count that the branch adds holds at
  once.

To let a count grow after all, change the rules in one pull request and use the room in the next.

## Run it for every change

In GitHub Actions, the checkout needs the history, because the commit where the branch began is looked up in it. Run it
on `pull_request`: on a push to `main` there is nothing to compare with.

```yaml
- uses: actions/checkout@v7
  with:
    fetch-depth: 0
- run: |
    curl -fsSL https://github.com/hryvinskyi/yardwright/releases/latest/download/install.sh | sh
    echo "$HOME/.local/bin" >> "$GITHUB_PATH"
- run: yw ratchet --base origin/main
```

As a required check of `yw run`, in the `run.toml` of the checkout:

```toml
[[run.checks]]
name = "ratchet"
command = "yw ratchet --base origin/main"
```

The agent that did the work reads the answer of a failed check, so `instead` is written for it as much as for a
person.

## Exit status and JSON

| Status | Meaning |
|---|---|
| 0 | No count is higher. |
| 1 | At least one count is higher. |
| 2 | Nothing was measured: the rules or the base cannot be used. |

`yw --json ratchet` prints the commit compared with as `base`, `changes_the_rules`, and for each of the `counts` its
`change` and the `files` with the count `before` and `now`.

## When nothing is measured

| Message | What to do |
|---|---|
| `There is no commit 'origin/HEAD' here.` | Name the branch the change is for, as in `--base origin/main`. If it is not in the clone, fetch it first; in GitHub Actions, `fetch-depth: 0` does. |
| `'main' and this change have no commit in common; a shallow clone may lack it.` | Fetch the history with `git fetch --unshallow`, or `fetch-depth: 0` in GitHub Actions. |
| `There is no .yw-ratchet.toml, so nothing says what is counted.` | Add the file to the root of the repository. |
| `.yw-ratchet.toml: …` | Correct what the message names in the file. |
| `.yw-ratchet.toml of the commit compared with: …` | The file on the base branch is at fault, and the branch that corrects it gets this message too. Merge the correction without this check. |
