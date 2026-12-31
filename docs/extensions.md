# Write a program that judges the work of a run

`yw run` lets a check be a shell command: status 0 means that the work passes. A program that is plugged in can say
more: which rule the work breaks, in which file and line, what it looked at, and that it could not judge at all. yw
calls such a program an *extension*.

An extension can also publish a release: [Write a program that publishes a release](release-programs.md) is about that.

This page is for whoever writes one. It needs a yw newer than 0.9.1 and macOS or Linux. The program can be written in
any language: it reads one line of JSON and prints one. Whoever runs yw plugs it in, as
[Have a program judge the work](operations.md#have-a-program-judge-the-work) tells.

## Your first check

This one judges whether each source file names an allowed licence in its first line. It takes Python 3.8 or newer.

1. Make a folder **outside** the checkout, and put the program in it as `headers`:

   ```python
   #!/usr/bin/env python3
   """Judges whether each source file names an allowed licence in its first line."""
   import json
   import os
   import sys

   request = json.loads(sys.stdin.readline())
   work = request["params"]
   tree, settings = work["tree"], work["settings"]
   endings = tuple(settings["endings"])

   # These are the files of the work. The folder holds others too, such as installed libraries.
   with open(work["files"], "rb") as opened:
       names = opened.read().split(b"\0")[:-1]

   covered, findings = 0, []
   for name in names:
       file, path = name.decode("utf-8", "replace"), os.path.join(os.fsencode(tree), name)
       if not file.endswith(endings):
           continue
       covered += 1
       with open(path, encoding="utf-8", errors="replace") as opened:
           named = opened.readline().partition("SPDX-License-Identifier:")[2].split()
       if not named or named[0] not in settings["allow"]:
           findings.append({
               "file": file,
               "line": 1,
               "rule": "licence-header",
               "text": "The first line names no allowed licence. Allowed: " + ", ".join(settings["allow"]),
           })

   if covered == 0:
       result = {"outcome": "incomplete", "reason": "No file ends with " + " or ".join(endings) + "."}
   elif findings:
       result = {"outcome": "violated", "covered": f"{covered} files", "findings": findings}
   else:
       result = {"outcome": "passed", "covered": f"{covered} files"}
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

3. In that folder, call the program as yw does, with the checkout of a repository as `tree`. The second line writes
   the list of the files, from which yw leaves out links and submodules:

   ```sh
   chmod +x headers
   git -C <checkout> ls-files -z > "$PWD/files"
   echo '{"jsonrpc": "2.0", "id": "1", "method": "check", "params": {"protocol": 1, "check": "headers", "tree": "<checkout>", "commit": "0", "files": "'"$PWD"'/files", "settings": {"allow": ["MIT"], "endings": [".py"]}, "seconds_left": 60, "context": {}}}' | ./headers
   ```

   For a repository in which `hello.py` is the only file with that ending and names no licence, it prints this line:

   ```json
   {"jsonrpc": "2.0", "id": "1", "result": {"outcome": "violated", "covered": "1 files", "findings": [{"file": "hello.py", "line": 1, "rule": "licence-header", "text": "The first line names no allowed licence. Allowed: MIT"}]}}
   ```

4. In the checkout, add the program to `.git/yw/run.toml`. `<folder of the program>` is its full path:

   ```toml
   [[run.extensions]]
   manifest = "<folder of the program>/extension.toml"

   [[run.checks]]
   name = "headers"
   extension = "example.headers"
   settings = { allow = ["MIT"], endings = [".py"] }
   ```

5. Ask in the checkout whether a run could be judged by it. This starts neither the program nor an agent:

   ```sh
   yw run preflight
   ```

   The line `Checks live only` counts the check among the required ones. When something is in the way, the line says
   `Checks blocked`, and the reason stands below it.

From then on every run of the checkout is judged by the program too. What it finds goes back to the agent.

## How a call goes

- **One call is one process.** yw starts the program, gives it one request on its standard input and reads one answer
  from its standard output. Then the program ends with status 0. It keeps nothing between two calls.
- **It is called after the agent committed.** The folder with the work stands at that commit, and `commit` names it.
  The work is judged again after each change, so a program is called several times for one run.
- **The folder also holds files that git ignores**, such as what `[[run.prepare]]` made there and what `copy` put
  there. They are no part of the work. The list in `files` names those that are.
- **It works in the folder of its manifest**, not in the one with the work. A path in an answer is one from the top of
  the work.
- **It changes nothing in the work.** yw looks at the tree after each call. A changed one ends the run.
- **It has the time that the run has left.** `seconds_left` says how much that is. When the time is up, yw ends the
  program with everything it started, and the run fails.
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
- **The reason and the question are kept on the server**, where the person whose run it is reads them. Name no secret
  and no path of the machine there.

A program that answers nothing usable counts as `broken`: one that ends with another status than 0, prints no JSON or
more than one answer, or breaks a rule of [the answer](#the-answer).

## The manifest

A TOML file of 64 KiB at most. It takes no other keys than these.

| Key | Takes | What it says |
|---|---|---|
| `contract` | `1`, required | The rules that the manifest is written for. |
| `id` | a text, required | What tells the program from every other: two words or more of lowercase letters, digits and `-`, with dots between them, 100 characters at most. A check names it as its `extension`. |
| `version` | a text, required | The version of the program: 1 to 50 letters, digits, `.`, `-` and `+`. |
| `protocols` | a list of whole numbers, required | The versions of the request and the answer that the program understands. yw speaks `1`. |
| `program` | a text, required | The file to start, by its path from the folder of the manifest, in it or below it. It is executable and no link. yw does not look for it in `PATH`. |
| `arguments` | a list of texts | What the program is started with. |
| `operations` | a list of texts, required | What the program can do: `check` to judge the work of a run, `publish` and `published` together to [publish a release](release-programs.md). |
| `variables` | a list of texts | The names of the environment variables that the program needs. |
| `[settings]` | a table | The settings that the program takes: the name of each, with its `type` and whether it is `required`. |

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
| `file` | a text, required | The file, by its path from the top of the work: no `/` first and no `..`. |
| `line` | a whole number | The line, counted from 1. |
| `rule` | a text, required | The name that the program gives the rule. |
| `text` | a text, required | What is wrong there. |

`covered`, `reason`, `question` and the texts of a finding are shown on one line, up to 500 characters of each. Instead
of a `result`, a program can answer with an `error` of JSON-RPC. The run takes that as `broken`.

## Variables and secrets

The program gets few variables of the terminal that yw was started in: `HOME`, `PATH`, `USER`, `LOGNAME`, `SHELL`,
`TMPDIR`, `TERM`, `LANG`, `LC_ALL`, `LC_CTYPE` and the `XDG_` folders. yw adds `YW_RUN`, the run's name, and settings
that keep `git` from signing in to a remote. In `PATH` only the folders outside the checkout and its worktrees stay.

A token or another variable has to be named twice: in `variables` of the manifest by you, and in `variables` of
`[[run.extensions]]` by whoever runs yw. When it is named in one of them only, or the terminal has no value, no run
that changes the code begins.
Settings are no place for a secret: yw keeps them with the run.

## Treat the work as something a stranger wrote

An agent wrote what is in `tree`, and the program works as the person who runs yw. yw does not keep the program from
the network or from other files of that person.

- Read the files of the work. Do not run them, and do not load a configuration from the work that can run code.
- `git` reads the configuration of the repository, which can name programs. When you call it there, turn off what you
  do not need, such as `-c core.fsmonitor=false`.
- A name in the folder can be a link that leads out of it. The names in `files` are none. Look where any other leads
  before you follow it.

## Release a new version

- Raise `version` with every change, and install each version into a folder of its own. A run is judged to its end by
  the program it began with: when the manifest or the program's file changes, the runs under way cannot go on until the
  old version is back.
- yw knows the manifest and the program's file by their SHA-256. It does not see a change in a library that the program
  loads. Keep the libraries in the folder of the version too.
- Name a new protocol in `protocols` beside the old one, so that the program works with an older yw as well.

## When it does not work

`yw run`, `yw run listen`, `yw run preflight` and `yw doctor` say what is in the way before anything begins:

| Message | What to do |
|---|---|
| `… is not there`, `… is no regular file` | Correct the path in `[[run.extensions]]`, or `program` in the manifest. |
| `… is not executable` | `chmod +x` the program. |
| `… lies in …, where the work is done: put it in a folder outside` | Move the program and its manifest out of the checkout and its worktrees. A link into them does not help. |
| `the program is a link; …` | Name the file itself. When the program needs the link, as the interpreter of a virtual environment does, name a script that starts it. |
| `it understands the protocols …, and only 1 is spoken here` | Name `1` in `protocols` and speak it. |
| `The check '…' names the extension '…', and no manifest in run.extensions is of it` | Compare `extension` in the check with `id` in the manifest. |
| `The extension '…' does not take the settings of the check '…': …` | Correct `settings` in the check, or `[settings]` in the manifest. |
| `The extension '…' asks for the variable …` | Name it in `variables` of `[[run.extensions]]`. |
| `The extension '…' does not ask for the variable …, which run.extensions gives it` | Name it in `variables` of the manifest, or take it out of `[[run.extensions]]`. |
| `The extension '…' gets the variable …, and the terminal that yw was started in has none or an empty one` | Export it in that terminal and start yw again. |
| `the manifest cannot be used: …` | The rest names the line or the key, and what is wrong there. [The manifest](#the-manifest) has every key. |

A run that is held up says why in `yw run status`:

| Message | What to do |
|---|---|
| `the extension '…' failed each time: it could not be run: …`, or `(exit status: 127)` in its place | The first line of a script names a program that is not on the machine, or that stands in the checkout. |
| `the extension '…' says each time that it failed itself` | It answered `broken`. The file that the message names holds the reason. |
| `the extension '…' failed each time: …` | The message names the files with what the program printed. Call the program by hand with the line of [the first check](#your-first-check). |
| `the extension '…' is not the one any more that the run works with` | Its manifest or its program changed, or is gone. Put the version back that the message names, then use `yw run resume <run>`. |
