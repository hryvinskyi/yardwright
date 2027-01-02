# Write a program that judges the work of a run

`yw run` lets a check be a shell command: status 0 means that the work passes. A program that is plugged in can say
more: which rule the work breaks, in which file and line, what it looked at, and that it could not judge at all. yw
calls such a program an *extension*.

You can make one in two ways. Both read the same request and print the same answer:

| | A program | A WebAssembly module |
|---|---|---|
| Written in | Any language that reads and prints text. | A language that compiles to WASI preview 1, such as Rust. |
| Reaches | All that the person who runs yw can reach. | The files of the work, and those only to read them. |
| Runs on | The systems that you build or write it for. | Every macOS and Linux machine, from one file. |
| Take it | When it asks a service, or starts another program, such as `git`. | For everything else. Whoever plugs it in has to trust it with less. |

One check is built into yw and needs neither: [`yw.headers`](operations.md#check-the-licences-of-the-files) looks for
allowed licences.

This page is for whoever writes an extension. It needs a yw newer than 0.9.1 and macOS or Linux. Whoever runs yw plugs
it in, as [Have a program judge the work](operations.md#have-a-program-judge-the-work) tells. An extension can also
publish a release: [Write a program that publishes a release](release-programs.md) is about that. It can lend a place
for commands: [Write a program that lends a place for commands](environment-programs.md) is about that. And it can [say
what a project consists of](#say-what-a-project-consists-of), for `yw init`.

- For a first result, go through [Your first check](#your-first-check). Its first six steps take Python 3.8 or newer and
  `git`, and no server.
- To write it in Rust, or as a module, go on with [Write it in Rust](#write-it-in-rust).
- For what an extension has to keep to, read [How a call goes](#how-a-call-goes) and
  [Judge the work](#judge-the-work).

## Your first check

This one judges whether each source file names an allowed licence in one of its first ten lines.

1. Make a folder **outside** the checkout, and put the program in it as `headers`:

   ```python
   #!/usr/bin/env python3
   """Judges whether each source file names an allowed licence in one of its first ten lines."""
   import itertools
   import json
   import os
   import re
   import sys

   request = json.loads(sys.stdin.readline())
   work = request["params"]
   allow, endings = work["settings"]["allow"], tuple(work["settings"]["endings"])

   # These are the files of the work. The folder holds others too, such as installed libraries.
   with open(work["files"], "rb") as opened:
       names = [os.fsdecode(name) for name in opened.read().split(b"\0")[:-1]]

   looked_at, findings = 0, []
   for name in names:
       if not name.endswith(endings):
           continue
       looked_at += 1
       with open(os.path.join(work["tree"], name), encoding="utf-8", errors="replace") as opened:
           lines = list(itertools.islice(opened, 10))
       # What stands after the licence closes a comment.
       found = [re.search(r"SPDX-License-Identifier:\s*(.*?)[^\w)+]*$", line) for line in lines]
       named = [(number, match[1]) for number, match in enumerate(found, 1) if match and match[1]]
       if not named:
           text = "The first ten lines name no licence. Allowed: " + ", ".join(allow)
           findings.append({"file": name, "rule": "licence-header", "text": text})
       for number, licence in named:
           if licence not in allow:
               text = f"The licence {licence} is not allowed. Allowed: " + ", ".join(allow)
               findings.append({"file": name, "line": number, "rule": "licence-header", "text": text})

   if looked_at == 0:
       result = {"outcome": "incomplete", "reason": "No file ends with " + " or ".join(endings)}
   elif findings:
       result = {"outcome": "violated", "covered": f"{looked_at} files", "findings": findings}
   else:
       result = {"outcome": "passed", "covered": f"{looked_at} files"}
   print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}))
   ```

2. Put its manifest beside it, as `extension.toml`:

   ```toml
   contract = 1
   id = "example.headers"
   version = "1.0.0"
   protocols = [1]
   program = "headers"
   operations = ["check"]

   [settings]
   allow = { type = "texts", required = true }
   endings = { type = "texts", required = true }
   ```

3. In that folder, ask whether yw can plug it in. This does not start the program:

   ```sh
   chmod +x headers
   yw extension check extension.toml
   ```

   It looks at the manifest, and whether the file of the program is there and may be started. It prints what the
   manifest says, and ends with status 0:

   ```text
   example.headers 1.0.0 can be plugged in.
   It is a program, and can do on this machine whatever you can. yw ends it when its time is up, with all that it started.
   Operations: check
   Protocol: 1
   Settings:
     allow: a list of texts, needed
     endings: a list of texts, needed
   Variables: none
   ```

4. Write down how it has to judge some work, as `cases.toml` in the same folder:

   ```toml
   contract = 1

   [[cases]]
   name = "Every file names an allowed licence"
   settings = { allow = ["MIT"], endings = [".rs", ".php"] }
   outcome = "passed"

   [cases.files]
   "src/lib.rs" = "// SPDX-License-Identifier: MIT\n"
   "src/Cart.php" = "<?php\n/* SPDX-License-Identifier: MIT */\n"
   "README.md" = "Nothing here\n"

   [[cases]]
   name = "One licence is not allowed, and one is missing"
   settings = { allow = ["MIT"], endings = [".rs", ".php"] }
   outcome = "violated"
   findings = [
       { file = "src/Cart.php", line = 2, rule = "licence-header" },
       { file = "src/lib.rs", rule = "licence-header" },
   ]

   [cases.files]
   "src/lib.rs" = "pub fn add() {}\n"
   "src/Cart.php" = "<?php\n/* SPDX-License-Identifier: GPL-3.0-only */\n"

   [[cases]]
   name = "There is no such file"
   settings = { allow = ["MIT"], endings = [".rs"] }
   files = { "README.md" = "Nothing here\n" }
   outcome = "incomplete"
   ```

5. Try the program on them:

   ```sh
   yw extension test extension.toml
   ```

   For each case yw makes a repository with these files, calls the program some times and compares the answers:

   ```text
   Every file names an allowed licence: ok
   One licence is not allowed, and one is missing: ok
   There is no such file: ok
   example.headers 1.0.0: 3 of 3 cases in order.
   ```

6. Have it judge a repository of your own. Write the settings to a file, `settings.toml`:

   ```toml
   allow = ["MIT"]
   endings = [".py"]
   ```

   Then, in the checkout of the repository, with the full path of the program's folder:

   ```sh
   yw extension call <folder>/extension.toml --settings <folder>/settings.toml
   ```

   For a repository in which `hello.py` is the only file with that ending and names no licence, it prints this and ends
   with status 1:

   ```text
   hello.py: The first ten lines name no licence. Allowed: MIT (licence-header)
   example.headers 1.0.0: the work breaks its rules in the places above.
   It covered: 1 files
   Commit: <the commit that was judged>
   ```

7. Plug it in. This step is for a checkout in which [runs already work](../README.md#what-a-run-needs). Do you have
   none? Then give the folder to whoever runs yw, and show them
   [Have a program judge the work](operations.md#have-a-program-judge-the-work). Otherwise add this to
   `.git/yw/run.toml` of the checkout:

   ```toml
   [[run.extensions]]
   manifest = "<folder>/extension.toml"

   [[run.checks]]
   name = "headers"
   extension = "example.headers"
   settings = { allow = ["MIT"], endings = [".py"] }
   ```

   Then ask in the checkout whether a run could be judged by it:

   ```sh
   yw run preflight
   ```

   The line `Checks live only` counts the check among the required ones. When something is in the way, the line says
   `Checks blocked`, and the reason stands below it.

From then on every run of the checkout is judged by the program too. What it finds goes back to the agent.

## Write it in Rust

The crate `yw-extension-kit` reads the request, prints the answer and makes the list of files into files. You write one
function that gets the work and gives a verdict. It is the same for a program and for a module. This needs Rust 1.99.1
or newer.

1. Make a crate **outside** the checkout. `<version>` is the one that `yw --version` prints:

   ```sh
   cargo new headers
   cd headers
   cargo add --git https://github.com/hryvinskyi/yardwright --tag v<version> yw-extension-kit
   cargo add serde --features derive
   ```

2. Put this into `src/main.rs`. It judges as the Python program of [Your first check](#your-first-check) does:

   ```rust
   //! Judges whether each source file names an allowed licence in one of its first ten lines.

   use std::process::ExitCode;

   use serde::Deserialize;
   use yw_extension_kit::{Finding, Unjudged, Verdict, Work, WorkFile, serve};

   #[derive(Deserialize)]
   struct Settings {
       allow: Vec<String>,
       endings: Vec<String>,
   }

   fn judge(work: &Work<'_>) -> Result<Verdict, Unjudged> {
       let set: Settings = work.settings()?;
       let allowed = set.allow.join(", ");
       let is_source = |file: &WorkFile<'_>| set.endings.iter().any(|ending| file.ends_with(ending));
       let (mut looked_at, mut findings) = (0, Vec::new());
       for file in work.files().filter(is_source) {
           looked_at += 1;
           let mut found = |line, text| {
               let (file, rule) = (file.name()?.to_owned(), "licence-header".to_owned());
               findings.push(Finding { file, line, rule, text });
               Ok::<(), Unjudged>(())
           };
           let content = file.read()?;
           let content = String::from_utf8_lossy(&content);
           let lines = (1..).zip(content.lines().take(10));
           let named: Vec<_> = lines.filter_map(|(at, line)| Some((at, licence(line)?))).collect();
           if named.is_empty() {
               found(None, format!("The first ten lines name no licence. Allowed: {allowed}"))?;
           }
           for (at, licence) in named {
               if !set.allow.contains(&licence) {
                   let text = format!("The licence {licence} is not allowed. Allowed: {allowed}");
                   found(Some(at), text)?;
               }
           }
       }
       let covered = format!("{looked_at} files");
       Ok(if looked_at == 0 {
           Verdict::Incomplete(format!("No file ends with {}", set.endings.join(" or ")))
       } else if findings.is_empty() {
           Verdict::Passed { covered }
       } else {
           Verdict::Violated { covered, findings }
       })
   }

   /// The licence that a line names, without what closes the comment there.
   fn licence(line: &str) -> Option<String> {
       let (_, after) = line.split_once("SPDX-License-Identifier:")?;
       let closes = |letter: char| !letter.is_alphanumeric() && !matches!(letter, ')' | '+');
       let licence = after.trim_start().trim_end_matches(closes);
       (!licence.is_empty()).then(|| licence.to_owned())
   }

   fn main() -> ExitCode {
       serve(judge)
   }
   ```

   A function that returns an error with `?` does not let the work pass. For a file that is missing or whose name is not
   UTF-8, the kit answers `incomplete`, and for one that it cannot read, `broken`.

3. Build it as a module:

   ```sh
   rustup target add wasm32-wasip1
   cargo build --release --target wasm32-wasip1
   ```

4. Put the manifest into the folder of the crate, as `extension.toml`. It names a `module` in the place of a `program`:

   ```toml
   contract = 1
   id = "example.headers"
   version = "1.0.0"
   protocols = [1]
   module = "target/wasm32-wasip1/release/headers.wasm"
   operations = ["check"]

   [limits]
   memory_mib = 64

   [settings]
   allow = { type = "texts", required = true }
   endings = { type = "texts", required = true }
   ```

5. Copy `cases.toml` of the first check into the folder, and try the module on it:

   ```sh
   yw extension test extension.toml
   ```

   It ends with the same line as there: `example.headers 1.0.0: 3 of 3 cases in order.`

To have a program and no module, build with `cargo build --release`, and write `program = "target/release/headers"` in
the place of `module` and `[limits]`.

The kit is a part of yw's repository and is not on crates.io. A program that is written with it speaks the protocols of
its version of yw.

## How a call goes

- **One call is one process.** yw starts the program, gives it one request on its standard input and reads one answer
  from its standard output. Then the program ends with status 0. The next call finds nothing of it in memory.
- **It is called after the agent committed.** The folder with the work stands at that commit, and `commit` names it.
  The work is judged again after each change, so a program is called several times for one run.
- **The folder also holds files that git ignores**, such as what `[[run.prepare]]` made there and what `copy` put
  there. They are no part of the work. The list in `files` names those that are.
- **A program works in the folder of its manifest**, not in the one with the work. A module has no such folder, and
  [cannot read](#what-a-module-can-do) what lies beside its manifest. A path in an answer is one from the top of the
  work.
- **It changes nothing in the work.** yw looks at the tree after each call. A changed one ends the run.
- **It has the time that the run has left.** `seconds_left` says how much that is. When the time is up, the run fails,
  and yw ends the program with everything it started: with `SIGTERM`, and with `SIGKILL` 10 seconds later. It does the
  same when somebody stops the run.
- **It leaves nothing behind.** When the program ends, yw ends what still works in its process group. A process that
  the program gave a session of its own goes on: end that one yourself.
- **It finds out what is so, and the run decides what follows.** A program does not send anything back to the agent,
  open a pull request or end a run.

What the program prints on standard error is kept with the run, for whoever looks for a failure. It is no part of the
answer.

## Judge the work

Answer with one of five outcomes:

| Outcome | When | What the run does |
|---|---|---|
| `passed` | The work keeps your rules. | It goes on to the next check. |
| `violated` | The work breaks a rule. Name each place in `findings`. | The agent gets the findings and puts them right. This takes one of the run's fix rounds. |
| `incomplete` | There is not enough to judge by, such as a lock file that is missing. | It is held up until a person goes on with it. The reason is told to them. |
| `broken` | Your program could not do its work, such as a service that does not answer. | It calls the program again after 1 minute, and once more after another 5. Then it is held up. |
| `asks` | A person has to decide something first. | It is held up, and the question is told to them. |

- **Never answer `passed` for work that you did not look at.** `covered` says what you looked at, and the run keeps it
  with the result.
- **Write a finding for the agent that puts it right.** It sees the file, the line, the text and the name of the rule,
  and nothing else of your program. The findings of one check reach it up to 8 KiB, and then as a number of those left.
- **`incomplete`, `asks` and `broken` cost the agent nothing.** It is not asked to change anything.
- **The question and the reason of `incomplete` are kept on the server**, where the person whose run it is reads them.
  The reason of `broken` stays on the machine, in the file with the answer. Name no secret in either, and no path of the
  machine in what goes to the server.

A program that answers nothing usable counts as `broken`: one that ends with another status than 0, prints no JSON or
more than one answer, or breaks a rule of [the answer](#the-answer).

## What a module can do

yw runs a module itself. The module needs no runtime on the machine, and it gets nothing but this:

- **The folder with the work and the list of its files, for reading.** It sees all that the folder holds, also what git
  ignores and the files that `copy` put there. A link that leads out of the folder is not followed.
- **The variables that both sides name.** None of the others reach it, not even `HOME` and `PATH`.
- **Its settings and its `arguments`**, and the clock and random numbers of the machine.

yw refuses everything else, and the module gets the error of WASI for it: to write, rename or delete a file, to change
its date, to open a connection. There is no call to start a program, so a module cannot use `git`.

- It cannot read a file that lies beside its manifest. Build a list of yours into the module, or take it as a setting.
- Do not read `.git` in the folder with the work. In a run it is a file that names a folder outside.

| Limit | How much | When it goes beyond |
|---|---|---|
| Its file | 64 MiB | It cannot be plugged in. |
| Its memory | `memory_mib`, 256 MiB when the manifest does not say | It is ended, and the run takes that as `broken`. |
| The answer | 1 MiB | What is more is not written, and the answer counts as `broken`. |
| Standard error | 8 MiB | What is more is not written. |
| Its time | What the run has left | It is ended at once, and the run fails. |

- `memory_mib` limits the memory of the module. The process that runs it can use several times as much.
- It has one memory, and tables of 100,000 elements at most. The instructions of WebAssembly for SIMD are not known.
- yw interprets a module, so it computes many times slower than a program. To read files and compare texts, that is
  enough.
- On macOS a module cannot be given files from a RAM disk. The work must not lie on one, and neither must the files of
  the call. `yw extension call` and `test` make those in `TMPDIR`. Mount no RAM disk below the work either: yw does not
  tell of one there before the call, and the module is ended when it comes to it.

## Try it on cases

`yw extension test <manifest>` reads `cases.toml` beside the manifest, or the file that `--cases` names. The file begins
with `contract = 1`. Each `[[cases]]` takes these keys:

| Key | Takes | What it says |
|---|---|---|
| `name` | a text, required | What the case is called. No two cases have one name. |
| `outcome` | an outcome, required | How the work has to be judged. |
| `findings` | a list | With `violated`: the places that have to be found, all of them, each with its `file`, its `rule` and its `line`. Without `line`, any line will do. The texts are not compared. When you leave `findings` out, no place is. |
| `files` | a table | What is in each file of the work, by its path. All of them are in the commit. |
| `settings` | a table | What the check is set to. |
| `variables` | a table | What the variables hold that the manifest names. yw does not take these from your terminal, so put made-up values here. A program still gets the [usual ones](#variables-and-secrets), `HOME` among them. |
| `seconds_left` | a whole number | How much time it has, 1 to 3600 seconds. Without it, 60. |
| `now` | a date and a time with its offset | For a module: the moment at which its calendar stands still, such as `2026-01-31T12:00:00Z`, written without quotes. |
| `services` | a list | For a program: what stands in for the services that it asks. |

A service is an HTTP server on your machine, without TLS. The extension gets its address in a variable that the
manifest names, so read the address of a real service from a variable too. A request that the case has no answer for
gets the status 404, and is told:

```toml
[[cases.services]]
variable = "LICENCES_URL"
answers = [
    { path = "/allowed", body = '["MIT"]', headers = { content-type = "application/json" } },
    { method = "POST", path = "/seen", status = 201 },
]
```

An answer takes `path`, which is required, and `method` (`GET` without it), `status` (200 to 599, `200` without it),
`headers` and `body`. What the extension asks for after a `?` is a part of `path`. An answer with the status 204 or 304
has no `body`.

**What every case shows beside its outcome.** yw calls the extension up to seven times for each case, and looks whether
it keeps six rules:

- The same request gets the same answer. An answer rests on the work and not on the time, on chance or on an earlier
  call.
- After a call that was stopped halfway, the answer is still the same.
- Keys of the request that the extension does not know change nothing.
- The work is not changed.
- Nothing that the extension started goes on after it.
- Work does not pass while a service that the extension asks refuses every connection, or takes one and says nothing.

What yw does not see here:

- An extension that is done within a tenth of a second is not stopped halfway.
- A process that goes on and has closed its standard error is not noticed.

An extension that keeps the answers of a service in a file for later calls can pass while the service is away. yw tells
that as a fault. Have such an extension keep them by the commit.

The command ends with 0 when all cases are in order, 1 when one is not, 2 when the extension cannot be plugged in or
the file cannot be read, and 3 when you stop it. With `--json` it prints one object with all cases.

## Call it on a checkout

`yw extension call <manifest>` has the extension judge the commit that a checkout stands at, once and as a run would. It
asks no server and reads no settings of the project.

| Option | What it says |
|---|---|
| `--tree <folder>` | The checkout. Without it, the one that you are in. |
| `--settings <file>` | A TOML file with the settings of the check. |
| `--seconds <number>` | How long it may work. Without it, 600. |
| `--keep <folder>` | Leaves the request, the list of files, the answer and what was printed on standard error in this folder. It is new or empty, and lies outside the checkout. |

The variables that the manifest names are taken from your terminal. A checkout with uncommitted changes is refused,
because the request promises that the folder stands at the commit. So is one in which git was told not to look for the
changes of a file, or to look for the files in another folder, and a run waits then. New files that git does not know
are not judged, and the command names them.

Some changes are not seen, because the settings of git say that they are none:

- Git can change files as they are committed and checked out: by a filter, as the one of Git LFS, by the rules for the
  ends of lines, and by an encoding. A file counts as unchanged as long as git makes the committed text of it.
- With `core.fileMode` set to `false`, git does not look whether a file became executable.

An agent can set all of these up without a commit. At the top of the checkout, the first command shows the settings, and
the second one names each attribute that a file has, wherever it is set:

```sh
git config --show-origin --get-regexp '^(filter\.|core\.(autocrlf|eol|filemode))'
git ls-files | git check-attr --stdin --all
```

| Status | What it means |
|---|---|
| 0 | The work passed. |
| 1 | The work breaks a rule. |
| 2 | The extension was not called: it cannot be plugged in, or the checkout or the settings do not allow a call. |
| 4 | There is no verdict: `incomplete`, `broken` or `asks`, no answer that can be read, no time left, or the work was changed. |

Such a call differs from one in a run:

- `context` holds the name of the folder as `project`, a made-up `run`, `1` as `attempt` and `check` as `step`.
- The folder is your checkout as it is. Nothing of `[[run.prepare]]` or `copy` was made in it.
- Nothing calls the extension again when it answers `broken`.

## The manifest

A TOML file of 64 KiB at most. It takes no other keys than these.

| Key | Takes | What it says |
|---|---|---|
| `contract` | `1`, required | The rules that the manifest is written for. |
| `id` | a text, required | What tells the extension from every other: two words or more of lowercase letters, digits and `-`, with dots between them, 100 characters at most. A check names it as its `extension`. An `id` that begins with `yw.` is refused: such a name is one of yw's own checks. |
| `version` | a text, required | The version of the extension: 1 to 50 letters, digits, `.`, `-` and `+`. |
| `protocols` | a list of whole numbers, required | The versions of the request and the answer that the extension understands. yw speaks `1`. |
| `program` | a text | The file to start, by its path from the folder of the manifest, in it or below it. It is executable and no link. yw does not look for it in `PATH`. |
| `module` | a text | The WebAssembly module to run, by its path from the folder of the manifest, in it or below it. It is no link. A manifest names either a `program` or a `module`. |
| `arguments` | a list of texts | What it is started with. |
| `operations` | a list of texts, required | What it can do: `check` to judge the work of a run, `discover` to [say what a project consists of](#say-what-a-project-consists-of), `publish` and `published` together to [publish a release](release-programs.md), and `provide`, `execute` and `release` together to [lend a place for commands](environment-programs.md). A module can `check` and `discover`. |
| `variables` | a list of texts | The names of the environment variables that it needs. |
| `[limits]` | a table | For a module: `memory_mib`, the memory that it may have, from 1 to 1024 MiB. Without it, 256. yw refuses `[limits]` beside a `program`, because it cannot hold a program to them. |
| `[settings]` | a table | The settings that it takes: the name of each, with its `type` and whether it is `required`. |

A setting has one of these types. yw compares what a check says with them before a run begins, and refuses a setting
that the manifest does not name.

| `type` | A value in `run.toml` |
|---|---|
| `boolean` | `true` |
| `integer` | `10` |
| `text` | `"strict"` |
| `texts` | `["MIT", "Apache-2.0"]` |

## The request

One line of JSON, by [JSON-RPC 2.0](https://www.jsonrpc.org/specification). `id` is a text, and the answer repeats it.
`method` is `check`. `params` holds:

| Key | What it is |
|---|---|
| `protocol` | The version of the request and the answer, a whole number: the newest that yw and the manifest both name. |
| `check` | The name of the check in `run.toml`. One program can make several checks. |
| `tree` | The folder with the work, as a full path. |
| `commit` | The full id of the commit that the folder stands at. |
| `files` | A file with the names of the work's files, as a full path. It is there for this call only. |
| `settings` | What the check is set to, by the names of the manifest. A setting that the check does not name is not there. |
| `seconds_left` | How many seconds are left for the call. |
| `context` | Texts by their names: `project`, `run`, `step`, and `attempt`, which counts from 1 and grows with each fix round. |

More keys can be added within a protocol. Pass over those you do not know.

The list in `files` names the regular files of the commit, by their paths from the top of the work. A byte of zero ends
each name, and a name need not be UTF-8. Links and submodules are not in it. In a sparse checkout a file of the list may
not be in the folder: answer `incomplete` when you need it.

## The answer

One JSON object on standard output, 1 MiB at most, with `"jsonrpc": "2.0"`, the `id` of the request and a `result`:

| Key of `result` | Takes | When |
|---|---|---|
| `outcome` | `passed`, `violated`, `incomplete`, `broken` or `asks` | Always. |
| `covered` | a text | With `passed` and `violated`: what the program looked at. |
| `findings` | a list with one finding or more | With `violated`, and only then. |
| `reason` | a text | With `incomplete` and `broken`. |
| `question` | a text | With `asks`. |

A finding has these keys:

| Key | Takes | What it says |
|---|---|---|
| `file` | a text, required | The file, by its path from the top of the work, such as `src/main.py`: no `/` first, no `./`, no `..` and no `//`. |
| `line` | a whole number | The line, counted from 1. |
| `rule` | a text, required | The name that the program gives the rule. |
| `text` | a text, required | What is wrong there. |

`covered`, `reason`, `question` and the texts of a finding are shown on one line, up to 500 characters of each. Instead
of a `result`, a program can answer with an `error` of JSON-RPC. The run takes that as `broken`.

## The forms as JSON Schemas

An editor can check a file against these, and a program can make types from them:

| Schema | Of what |
|---|---|
| [`extension.schema.json`](schemas/extension.schema.json) | The manifest. |
| [`cases.schema.json`](schemas/cases.schema.json) | The file with cases. |
| [`check-request.schema.json`](schemas/check-request.schema.json) | The line that an extension reads. |
| [`check-answer.schema.json`](schemas/check-answer.schema.json) | The line that it prints. |
| [`discover-request.schema.json`](schemas/discover-request.schema.json) | The line that it reads when it is to look at a project. |
| [`discover-answer.schema.json`](schemas/discover-answer.schema.json) | The line that it prints then. |
| [`provide-request.schema.json`](schemas/provide-request.schema.json) | The line that it reads when it is to make a place ready. |
| [`provide-answer.schema.json`](schemas/provide-answer.schema.json) | The line that it prints then. |
| [`execute-request.schema.json`](schemas/execute-request.schema.json) | The line that it reads when it is to run a command there. |
| [`execute-answer.schema.json`](schemas/execute-answer.schema.json) | The line that it prints then. |
| [`release-request.schema.json`](schemas/release-request.schema.json) | The line that it reads when it is to give the place up. |
| [`release-answer.schema.json`](schemas/release-answer.schema.json) | The line that it prints then. |

A schema does not know every rule. That `findings` go with `violated` only, for example, stands in the description of
the key. What is asked and answered when a release is published has no schema.

## Say what a project consists of

[`yw init`](operations.md#have-the-run-settings-made-for-you) knows some kinds of projects. For another one, an
extension with the operation `discover` tells of its parts and of the commands that judge them. This one knows Zig:

1. In a folder outside the project, write the manifest `extension.toml`:

   ```toml
   contract = 1
   id = "example.zig"
   version = "1.0.0"
   protocols = [1]
   program = "look"
   operations = ["discover"]
   ```

2. Beside it, put the program `look`, and make it executable with `chmod +x look`:

   ```python
   #!/usr/bin/env python3
   """Says which folders of a project are built with Zig, and how each of them is tested."""
   import json
   import os
   import sys

   request = json.loads(sys.stdin.readline())
   with open(request["params"]["files"], "rb") as opened:
       names = [os.fsdecode(name) for name in opened.read().split(b"\0")[:-1]]

   components, commands = [], []
   for name in names:
       root, file = os.path.split(name)
       if file != "build.zig":
           continue
       components.append({"root": root, "kind": "zig", "file": name, "covers": ["zig"]})
       commands.append({
           "stage": "check", "root": root, "kind": "zig", "name": "test",
           "commands": ["zig build test"], "file": name, "certainty": "usual",
       })

   result = {"components": components, "commands": commands}
   print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}))
   ```

3. In the project, look with it:

   ```sh
   yw init --look --extension <path of extension.toml>
   ```

   Its parts and commands stand among the others, with its name:

   ```text
   To judge the work:
     [ ] zig build test
           told by example.zig, usual for zig: build.zig
           id: example.zig/check:.:zig:test
   ```

The request has the form of [the other one](#the-request) with `discover` as its `method`. `params` holds `protocol`,
`tree`, `files` and `seconds_left`, which is 30 at most. The folder is the one that the person works in. New files are
in the list. A file of the list can be gone. It can also be a link that leads out of the project, so look before you
open it.

These files are not in the list, and nothing in the request says so:

- what git ignores, and the files of a repository within the repository
- a file whose name is not UTF-8, and every file after the first 200,000
- in a folder that is no git repository: links, hidden folders, and folders with the name `node_modules`, `target` or
  `vendor`

`result` holds two lists, `components` and `commands`, with 200 entries at most in each. The
[schema](schemas/discover-answer.schema.json) names every key. Keep to these rules:

- Paths go from the top of the project. `root` is empty for the top itself.
- `kind`, and `name` of a command, are one word each, because a person types them. A word has the letters `a` to `z`,
  large or small, digits and `_-./:@+`, and does not begin with `-`. Write `csharp`, not `c#`.
- A command is started in its `root`. Name several in `commands` when the project does not decide between them: the
  person does then. A command has 900 bytes at most, and those of its `root` are counted with it.
- `stage` is `prepare` for what makes a tree ready, and `check` for what judges the work.
- `certainty` is `named` when the project names the command, and `usual` when such projects usually have it.
- `covers` holds the ends of the names of the files that belong to the component, such as `zig` or `html.twig`. yw no
  longer tells them as files that it does not know.
- Leave out a key that has no value. `null` is not a value here.

An answer with a path, a word, a length or a value that these rules do not allow is refused as a whole, and `yw init`
says why. `stage` and `certainty` get another value only with another version of the protocol.

yw leaves out what names a file that is not in the list or a text that cannot be shown as it is, and says how much that
was. It takes no command of an extension unless the person asks for it with `--take`. When a program cannot look, it
prints the reason on standard error, and `yw init` goes on without it.

In Rust, `serve_look` of the kit does the reading and the printing for a function that gets the `Project` and gives a
`DiscoverAnswer`. `open` of a file follows no link: for a link, and for a file that is gone, it gives an error, with
which the look ends when the function hands it on with `?`.

## Variables and secrets

A program gets few variables of the terminal that yw was started in: `HOME`, `PATH`, `USER`, `LOGNAME`, `SHELL`,
`TMPDIR`, `TERM`, `LANG`, `LC_ALL`, `LC_CTYPE` and the `XDG_` folders. yw adds `YW_RUN`, the run's name, and settings
that keep `git` from signing in to a remote. In `PATH` only the folders outside the checkout and its worktrees stay. A
module gets none of these.

For a check, a token or another variable has to be named twice: in `variables` of the manifest by you, and in
`variables` of `[[run.extensions]]` by whoever runs yw. When it is named in one of them only, or the terminal has no
value, no run that changes the code begins.

`yw init --extension` and `yw extension call` read no run settings for this. The person names the manifest there, and
the program gets every variable that the manifest names. When the terminal has no value for one of them, the extension
is not started.

Settings are no place for a secret: yw keeps them with the run.

## Treat the work as something a stranger wrote

An agent wrote what is in `tree`, and the program works as the person who runs yw. yw does not keep the program from
the network or from other files of that person.

- Read the files of the work. Do not run them, and do not load a configuration from the work that can run code.
- `git` reads the configuration of the repository, which can name programs. When you call it there, turn off what you
  do not need, such as `-c core.fsmonitor=false`.
- A name in the folder can be a link that leads out of it. For `check`, no name in `files` is a link. For `discover`,
  one can be. Look where a link leads before you follow it.

## Release a new version

- Raise `version` with every change, and install each version into a folder of its own. A run is judged to its end by
  the extension it began with: when the manifest, the program or the module changes, the runs under way cannot go on
  until the old version is back.
- yw knows the manifest and the file of the program or the module by their SHA-256. It does not see a change in a
  library that a program loads. Keep the libraries in the folder of the version too.
- Name a new protocol in `protocols` beside the old one, so that the program works with an older yw as well.

## When it does not work

`yw run`, `yw run listen`, `yw run preflight` and `yw doctor` say what is in the way before anything begins:

| Message | What to do |
|---|---|
| `… is not there`, `… is no regular file` | Correct the path in `[[run.extensions]]`, or `program` or `module` in the manifest. |
| `the manifest has to be named by its full path` | Write the path in `[[run.extensions]]` from the `/` on. `~` is not known there. |
| `what runs it cannot be used: …` | A module and a check of yw are run by yw itself. The file of yw lies in the checkout or a worktree of it, or a link there leads to it, so the work could change it. Install yw in a folder outside, and start it by a path that does not lead through the checkout. |
| `… is not executable` | `chmod +x` the program. A module needs no such right. |
| `… lies in …, where the work is done: put it in a folder outside` | Move the program and its manifest out of the checkout and its worktrees. A link into them does not help. |
| `… leads through …, where the work is done: name it by a path that stays outside` | The file lies outside, but a link in the checkout is on the way to it, and the work could change that link. Name the file by its own path. |
| `the program is a link; …`, `the module is a link; …` | Name the file itself. When the program needs the link, as the interpreter of a virtual environment does, name a script that starts it. |
| `its id begins with 'yw.', …` | Give it an `id` that begins with a name of your own. |
| `it understands the protocols …, and only 1 is spoken here` | Name `1` in `protocols` and speak it. |
| `The check '…' names the extension '…', and no manifest in run.extensions is of it` | Compare `extension` in the check with `id` in the manifest. |
| `The extension '…' does not take the settings of the check '…': …` | Correct `settings` in the check, or `[settings]` in the manifest. |
| `The extension '…' asks for the variable …` | Name it in `variables` of `[[run.extensions]]`. |
| `The extension '…' does not ask for the variable …, which run.extensions gives it` | Name it in `variables` of the manifest, or take it out of `[[run.extensions]]`. |
| `The extension '…' gets the variable …, and the terminal that yw was started in has none or an empty one` | Export it in that terminal and start yw again. |
| `the manifest cannot be used: …` | The rest names the line or the key, and what is wrong there. [The manifest](#the-manifest) has every key. |

`yw extension check` does not start anything. So these come only from `yw extension call` and `yw extension test`:

| Message | What to do |
|---|---|
| `The module cannot be run: …` | The file is no module, it needs more memory at its start than `memory_mib`, or it uses something that yw does not have, such as SIMD. Build it for WASI preview 1 without SIMD, or raise `memory_mib`. |
| `…, where temporary files go, lies where the work is done` | Set `TMPDIR` to a folder outside the checkout and its worktrees. |
| `git is told not to look for changes of …` | Undo that with `git update-index --no-assume-unchanged <file>` or `--no-skip-worktree <file>`, and look what changed with `git diff`. Commit what you want to keep. Only then bring the other files back with `git checkout -- <file>`: it deletes the changes for good. |
| `git is told to look for the files of this work in another folder` | `git config --show-origin core.worktree` names the file with that setting. Take it out there, then go on as in the row above. |
| `git does not look at what stands in $Id: …$` | The files have the attribute `ident`, and somebody wrote in the place that git fills in. Delete the files and check them out again. |
| `… is on a disk whose files a module cannot be given` | The folder is on a RAM disk of macOS. When it is one in `TMPDIR`, set `TMPDIR` to a folder on another disk. When it is the checkout, move the checkout. |

A run that is held up says why in `yw run status`:

| Message | What to do |
|---|---|
| `the extension '…' failed each time: it could not be run: …`, or `(exit status: 127)` in its place | The first line of a script names a program that is not on the machine, or that stands in the checkout. |
| `the extension '…' says each time that it failed itself` | It answered `broken`. The file that the message names holds the reason. |
| `the extension '…' failed each time: …` | The message names the files with what the program printed. [Call it on the checkout](#call-it-on-a-checkout) to see the same. |
| `The check '…' was not made, since nothing says that the tree holds what the commit does: …` | An agent or a command hid a change from git. The message says how to undo that. Do it, then make the tree what the commit has, because a run that goes on with changed files ends. `git status` names the files. Use `git checkout -- <file>` for a changed one, and move a new one, marked `??`, out of the tree. Then use `yw run resume <run>`. |
| `The check '…' was not made: yw was updated while the run was at work, …` | Use `yw run resume <run>`. When the new yw has another version of a check of its own, the run goes on only with the earlier yw, and the next row holds. |
| `the extension '…' is not the one any more that the run works with` | Its manifest, its program or its module changed, or is gone. Put the version back that the message names, then use `yw run resume <run>`. |
