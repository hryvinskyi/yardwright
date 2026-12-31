# Write a program that publishes a release

`yw candidate publish` has a program of your project publish what was approved. The program does two things: it asks for
the publication, and it finds out what became of one. yw decides when to call it, keeps the record on the server and
waits until the version works.

This page is for whoever writes that program. It needs a yw newer than 0.9.1 and macOS or Linux. The program can be
written in any language: it reads one line of JSON and prints one. [Approve and publish a release](publishing.md) tells
how it is plugged in and used.

## Your first program

This one publishes by pushing a tag. Something of your own, such as a workflow that starts on tags `deploy-*`, has to
deploy it. The program looks at an address of your service to see which commit works. It takes Python 3.8 or newer and
git.

1. Make a folder **outside** the checkout, and put the program in it as `release`:

   ```python
   #!/usr/bin/env python3
   """Publishes a commit by a tag that is named by the key. What the tag starts is the project's own."""
   import json
   import subprocess
   import sys
   import urllib.request

   request = json.loads(sys.stdin.readline())
   work = request["params"]
   tag = "deploy-" + work["key"]


   def git(*words):
       command = ["git", "-C", work["repository"], *words]
       limit = work["seconds_left"]
       return subprocess.run(command, stdout=subprocess.PIPE, check=True, text=True, timeout=limit).stdout


   def publish():
       # The remote takes the same tag at the same commit again and changes nothing.
       git("push", "--quiet", "origin", f"{work['commit']}:refs/tags/{tag}")
       return {"outcome": "taken", "reference": tag}


   def published():
       if not git("ls-remote", "origin", f"refs/tags/{tag}"):
           return {"outcome": "absent"}
       with urllib.request.urlopen(work["settings"]["address"], timeout=30) as answer:
           works = json.load(answer)
       if works["commit"] != work["commit"]:
           return {"outcome": "taken", "reference": tag}
       return {"outcome": "live", "version": works["version"], "commit": works["commit"]}


   result = {"publish": publish, "published": published}[request["method"]]()
   print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}))
   ```

   The service answers at the address like this, with the full commit it was built from:

   ```json
   {"version": "1.4.2", "commit": "188fd7d76955dcf093830214c6daf6b1d0235fd4"}
   ```

   It cannot tell that a deployment failed, because the address only shows what works. When yours fails, start it again,
   or [give the publication up](publishing.md#give-a-publication-up). A program that can ask its deployments answers
   `failed`.

2. Put its manifest beside it, as `extension.toml`:

   ```toml
   contract = 1
   id = "example.release"
   version = "1.0.0"
   protocols = [1]
   program = "release"
   operations = ["publish", "published"]

   [settings]
   address = { type = "text", required = true }
   ```

3. In that folder, ask it as yw does what became of a publication that nobody asked for. This changes nothing.
   `<checkout>` is the full path of a checkout with a remote `origin`:

   ```sh
   chmod +x release
   echo '{"jsonrpc": "2.0", "id": "1", "method": "published", "params": {"protocol": 1, "key": "000000000000-1", "recipient": "production", "candidate": "0", "commit": "0", "repository": "<checkout>/.git", "settings": {"address": "https://shop.example.com/version.json"}, "seconds_left": 60}}' | ./release
   ```

   It prints this line:

   ```json
   {"jsonrpc": "2.0", "id": "1", "result": {"outcome": "absent"}}
   ```

4. Name the manifest in `.git/yw/release.toml`, as [Set it up](publishing.md#set-it-up) shows. Try it first with a
   recipient that nobody uses, such as a test environment.

## What the program has to keep to

yw can be killed, the network can fail and the computer can sleep, all in the middle of a call. These four rules make
the next call safe.

1. **The same key is the same publication.** yw gives the same `key` again after a break. Do nothing a second time for
   it, and finish what was only begun. So keep the key where the work is done: in the name of a tag, in an idempotency
   key of the service you call, in a field of its record. A key that the program writes to its own disk is not there on
   another machine.
2. **Say `absent` and `refused` only when nothing was done for sure.** After either of them yw may ask for the
   publication again. When you cannot tell, answer `broken`.
3. **Say `begun` only when nothing works on it any more,** and `publish` with the same key would finish it. While
   something still works on it, the answer is `taken`. After `taken` yw never calls `publish` again: when what was
   accepted stopped halfway, the answer is `failed`.
4. **End within `seconds_left`.** yw ends the program after that. When yw itself was killed, nobody does, and yw counts
   on the program being over a minute later.

yw calls `published` before the first `publish` too, and `publish` at most once in each run of the command. When a
`publish` gave no usable answer, yw does not call it again before that call must be over.

## The two operations

A call is one process, as with [a program that judges the work of a run](extensions.md#how-a-call-goes). It gets one
request on its standard input, prints one answer on its standard output and ends with status 0. It works in the folder
of its manifest. What it prints on standard error is kept with the publication.

### `publish`

Asks for the publication. It has 5 minutes, and it does not wait for the version to work: that is what `published` is
for.

| Outcome | Say it when | What yw does |
|---|---|---|
| `taken`, with a `reference` | The request was accepted. `reference` is what it is called there, such as a tag or the address of a deployment. | Writes that down, never asks for it again, and looks with `published`. |
| `refused`, with a `reason` | Nothing was done, and nothing will be. | Ends. The candidate stays approved, and the reason is told. |
| `broken`, with a `reason` | You do not know whether something was done. | Looks with `published`. |

### `published`

Finds out what became of the publication with this key. It changes nothing and has 2 minutes.

| Outcome | Say it when | What yw does |
|---|---|---|
| `absent` | Nothing was done for this key. | Has the program publish it, once no earlier call can still work. After `taken` it only looks again: something accepted does not vanish. |
| `begun`, with a `reason` | It was done in part, and nothing works on it any more. | Calls `publish` with the same key, once no earlier call can still work. After `taken` it only looks again: something that was accepted is brought to its end where it was accepted, or the answer is `failed`. |
| `taken`, with a `reference` | It was accepted, and the version does not work yet. | Looks again, after 10, 20 and 40 seconds and then every minute, for the `timeout` of the project. |
| `live`, with a `version` and the `commit` | The version works at the recipient. `commit` is the full id of the commit it is made of. | Compares the commit with the approved one. The same: published. Another one: failed. Left out: published, and everybody is told that the program named no commit. |
| `failed`, with a `reason` | It ended, and the version does not work. | Closes the publication as failed. To try again takes a new proposal, with a new key. |
| `broken`, with a `reason` | You could not find out. | Looks again three times within a minute, and then ends with status 3. Once the request was accepted in this run, it goes on for the `timeout`. |

A program that ends with another status than 0, runs out of time or prints no usable answer counts as `broken`.

## The request

One line of JSON, by [JSON-RPC 2.0](https://www.jsonrpc.org/specification). `id` is a text, and the answer repeats it.
`method` is `publish` or `published`. `params` holds:

| Key | What it is |
|---|---|
| `protocol` | The version of the request and the answer, a whole number: the newest that yw and the manifest both name. |
| `key` | What this publication is known by: the beginning of the candidate's id, `-` and a number. Letters, digits and `-`. |
| `recipient` | Who gets it, as `release.toml` calls it. |
| `candidate` | The whole id of the candidate, 64 characters. |
| `commit` | The full id of the commit to publish. It holds all of the changes. |
| `base` | With `publish`: the full id of the commit that the changes were joined to. |
| `changes` | With `publish`: the changes in their order, each with its `name`, its `revision` and its `title`. Whoever made the change wrote the title: never run it as a command. |
| `repository` | The full path of the git folder that has the commit. |
| `settings` | What `release.toml` sets, by the names of the manifest. |
| `seconds_left` | How many seconds are left for the call. |

More keys can be added within a protocol. Pass over those you do not know.

The joined commit is in the repository of the person who publishes, and on no remote unless one change alone makes it.
A program that deploys from a remote has to push it, as the first program does.

## The answer

One JSON object on standard output, 1 MiB at most, with `"jsonrpc": "2.0"`, the `id` of the request and a `result`. The
`result` holds the `outcome` and what the tables above name beside it. `reference` and `version` are shown on one line,
up to 500 characters; a `reason` up to 2000. The server keeps them where every member of the project reads them: name no
secret there.

## The manifest, variables and secrets

[The manifest](extensions.md#the-manifest) is the one of every program that is plugged in. `operations` names both
`publish` and `published`; a program that has only one of them is refused when a candidate is proposed.

The program gets few variables of the terminal: `HOME`, `PATH`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `TERM`, `LANG`,
`LC_ALL`, `LC_CTYPE`, the `XDG_` folders, `SSH_AUTH_SOCK`, `YW_CONFIG_DIR` and `YW_STATE_DIR`. So `git` signs in to a
remote as it does for the person who publishes, but never asks for a password. In `PATH` only the folders outside the
checkout and its worktrees stay.

A token has to be named twice: in `variables` of the manifest, and in `variables` of `[candidates.publication]`. It must
have a value in the terminal of whoever proposes the candidate and of whoever publishes it. `propose` does not start the
program and compares no value, so whoever only proposes can export any text in place of the token.

Settings are no place for a secret: they stand in a file, in the records of the calls and in the proposal, where every
member of the project reads them. A proposal holds up to 100 settings and variables together, each value up to 2000
characters long when it is written as JSON.

Raise `version` with every change of the program. An approval holds for the manifest and the program file as they were,
so a changed program takes a new proposal. A publication that began can be finished only by the program that began it:
put a new version into a folder of its own, and keep the old one until its publications are over.

## When it does not work

`yw candidate propose` finds all of these but the last before anybody is asked, and `yw candidate publish` looks again:

| Message | What to do |
|---|---|
| `The program of … cannot publish: …` | The rest says what is wrong with the manifest or the file. [Extensions](extensions.md#when-it-does-not-work) explains the common ones. |
| `The program that publishes does not take its settings: …` | Correct `settings` of `[candidates.publication]`, or `[settings]` in the manifest. |
| `The program that publishes asks for the variable …` | Name it in `variables` of `[candidates.publication]`. |
| `The program that publishes does not ask for the variable …` | Name it in `variables` of the manifest too, or take it out of `release.toml`. |
| `The program that publishes gets the variable …, and this terminal has none or an empty one` | Export it in that terminal and give the command again. |
| `The program that publishes was changed while this command worked` | Put the approved version back and give the command again. A new version takes a new proposal. |

When a call fails, the message of `yw candidate publish` names the files with its answer and with what it printed on
standard error. The request has the number of the answer: `request-3` belongs to `publish-3`.
