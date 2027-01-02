# Write a program that lends a place for commands

The commands of a run usually work on the machine of whoever runs yw. A program of yours can lend them another place: a
container, or a folder on another machine. The program makes the place ready, runs commands there and gives the place
up. yw decides when to call it, compares the place with what the project needs, and keeps note of each place until it
is given up.

This page is for whoever writes that program. It needs a yw newer than 0.10.0 and macOS or Linux. The program can be
written in any language: it reads one line of JSON and prints one. [Run commands in another
place](operations.md#run-commands-in-another-place) tells how it is plugged in and used.

- To have a container or a folder on another machine, take [the two that are ready](#two-that-are-ready).
- To see how such a program works, go through [Your first program](#your-first-program).
- To write your own, read [What the program has to keep to](#what-the-program-has-to-keep-to).

## Two that are ready

[`examples/places`](https://github.com/hryvinskyi/yardwright/tree/main/examples/places) in the repository of yw has one
program, `lend`, with two manifests. It takes Python 3.8 or newer and git. Copy the folder to a place **outside** your
checkout, and change what you need.

| Manifest | `id` | Lends | Settings |
|---|---|---|---|
| `container.toml` | `example.container` | A container of an image, made with the `docker` command. | `image` |
| `remote.toml` | `example.remote` | A folder on a Linux machine, reached with `ssh`. | `host`, as `ssh` takes it, and `folder`, where the places lie. A path that does not begin with `/` counts from the home folder there: write `places`, not `~/places`. |

- The image, or the machine, has `sh`, `tar`, `xargs` and `setsid`. The user of the image may make the folder `/yw`:
  `root` may, and most images have that user.
- `ssh` has to sign in without a question and without your SSH agent. Try it with
  `env -u SSH_AUTH_SOCK ssh -o BatchMode=yes <host> true`. To use the agent, name `SSH_AUTH_SOCK` as the last point says
  of `DOCKER_HOST`.
- The program answers for `isolation`, `network`, `tools` and `memory_mib`, but for no `services`. A container has the
  network, unless the project needs `network = "none"`. The machine always has it.
- It copies the files that git knows. The files of a submodule are not among them, and neither is `.git`: a command that
  asks git for something fails there.
- It asks a tool for its version with `--version`, and then with `version`.
- A command ends when the program is stopped or the connection breaks. Something that the command left working behind
  it goes on until the container is removed. On the other machine it goes on even after that: stop it with a command of
  `[[run.clean_up]]` that has the same `on`.
- It has the variables that yw passes on, and `DOCKER_HOST` is none of them. When your `docker` needs it, name it in
  `variables` of the manifest and of `[[run.extensions]]`.

## Your first program

This one lends a folder of its own on the same machine. That keeps nothing apart, but it shows all that such a program
does. It takes Python 3.8 or newer and git.

1. Make a folder **outside** the checkout, and put the program in it as `lend`:

   ```python
   #!/usr/bin/env python3
   """Lends a folder of its own on this machine, with a clone of the work in it."""
   import json
   import os
   import pathlib
   import shutil
   import subprocess
   import sys
   import uuid

   request = json.loads(sys.stdin.readline())
   asked = request["params"]
   place = pathlib.Path.home() / "yw-places" / asked["name"]
   handle = place / ".git" / "handle"


   def git(*words):
       subprocess.run(["git", "-C", str(place), *words], check=True, stdout=sys.stderr)


   def provide():
       place.mkdir(parents=True, exist_ok=True)
       git("init", "--quiet")
       git("fetch", "--quiet", asked["tree"], "HEAD")
       # What earlier commands made stays. Files that the work has no more go.
       git("checkout", "--quiet", "--force", "--detach", asked["commit"])
       if not handle.exists():
           handle.write_text(uuid.uuid4().hex)
       return {"outcome": "ready", "handle": handle.read_text(),
               "offers": {"isolation": "none", "network": "open"}}


   def execute():
       if not handle.exists() or handle.read_text() != asked["handle"]:
           return {"outcome": "lost", "reason": "the place is gone"}
       # The answer goes to the standard output, so what the command prints goes to the standard error.
       ran = subprocess.run(["sh", "-c", asked["command"]], cwd=place, env={**os.environ, **asked["variables"]},
                            stdin=subprocess.DEVNULL, stdout=sys.stderr)
       status = ran.returncode if ran.returncode >= 0 else 128 - ran.returncode
       return {"outcome": "ended", "status": status}


   def release():
       if place.exists():
           shutil.rmtree(place)
       return {"outcome": "released"}


   result = {"provide": provide, "execute": execute, "release": release}[request["method"]]()
   print(json.dumps({"jsonrpc": "2.0", "id": request["id"], "result": result}))
   ```

2. Put its manifest beside it, as `extension.toml`:

   ```toml
   contract = 1
   id = "example.folder"
   version = "1.0.0"
   protocols = [1]
   program = "lend"
   operations = ["provide", "execute", "release"]
   ```

3. In that folder, have yw look at it. This starts nothing of it:

   ```sh
   chmod +x lend
   yw extension check extension.toml
   ```

4. Ask it for a place as yw does. `<checkout>` is the full path of a checkout, and `<commit>` is what
   `git -C <checkout> rev-parse HEAD` prints:

   ```sh
   echo '{"jsonrpc": "2.0", "id": "1", "method": "provide", "params": {"protocol": 1, "name": "yw-try-1", "tree": "<checkout>", "commit": "<commit>", "needs": {}, "settings": {}, "seconds_left": 60, "context": {}}}' | ./lend
   ```

   It prints a line like this, with a handle of its own:

   ```json
   {"jsonrpc": "2.0", "id": "1", "result": {"outcome": "ready", "handle": "5f0c…", "offers": {"isolation": "none", "network": "open"}}}
   ```

5. Run a command there. `<handle>` is the one that was printed:

   ```sh
   echo '{"jsonrpc": "2.0", "id": "2", "method": "execute", "params": {"protocol": 1, "name": "yw-try-1", "handle": "<handle>", "command": "ls", "variables": {}, "settings": {}, "seconds_left": 60}}' | ./lend
   ```

   The files of the work are listed on the standard error, and this is the answer:

   ```json
   {"jsonrpc": "2.0", "id": "2", "result": {"outcome": "ended", "status": 0}}
   ```

6. Give the place up again:

   ```sh
   echo '{"jsonrpc": "2.0", "id": "3", "method": "release", "params": {"protocol": 1, "name": "yw-try-1", "settings": {}, "seconds_left": 60}}' | ./lend
   ```

   ```json
   {"jsonrpc": "2.0", "id": "3", "result": {"outcome": "released"}}
   ```

7. Name the manifest in `.git/yw/run.toml`, as [Run commands in another
   place](operations.md#run-commands-in-another-place) shows.

## What the program has to keep to

yw can be killed, the network can fail and the computer can sleep, all in the middle of a call.

1. **The same name is the same place.** yw asks for the same `name` again after a break, and each time the work has a
   new commit. Bring that place to the commit, and never make a second one beside it.
2. **Bring the files of the commit, and leave the rest.** A file that the work has no more goes. What commands made
   there, such as installed libraries, stays.
3. **A place that was made anew has another handle.** yw then runs the commands of `[[run.prepare]]` there again. With
   the handle of an earlier place, `execute` runs nothing and answers `lost`.
4. **Say only what is so.** yw compares `offers` with what the project needs, and takes what you leave out for what is
   not there. So ask a tool for its version instead of repeating the one in `needs`.
5. **Say `ended` only when the command ended by itself.** A command whose end you do not know is `lost`. To answer with
   a status then would tell the agent that its work is wrong.
6. **Let no command outlive the program.** When the time is over or the run is stopped, yw sends the program `SIGTERM`
   and, 10 seconds later, `SIGKILL`, and kills what it started on this machine. That does not reach a process in a
   container or on another machine, so end it there when the connection to it closes. Do not count on `SIGTERM`: a
   connection can break without one.
7. **Keep the values of `variables` to yourself.** They can be secrets. Put them in no argument of a command, where a
   list of processes shows them, in no file and in nothing that you print. A shell that is told to `export` a name it
   does not take, such as `SHOP.TOKEN`, prints the value with its complaint: refuse such a name first.
8. **Give up only what has the name that you were given.** To be asked for that twice is no failure: nothing there is
   `released`.

## The three operations

A call is one process, as with [a program that judges the work of a run](extensions.md#how-a-call-goes). It gets one
request on its standard input, prints one answer on its standard output and ends with status 0. It works in the folder
of its manifest. What it prints on standard error is kept with the run, and `yw run log <run>` lists it.

A program that ends with another status than 0 or prints no usable answer has failed. For `provide` that counts as
`broken`, for `execute` as `lost` and for `release` as `kept`.

### `provide`

Makes the place ready with the work in it.

| Outcome | Say it when | What yw does |
|---|---|---|
| `ready`, with a `handle` and `offers` | The place stands, and the files of the commit are in it. | Compares `offers` with `needs`. When something is missing, no command runs there, and the run is held up. |
| `unfit`, with a `reason` | You cannot give a place like that, now or later. | The run is held up at once. |
| `broken`, with a `reason` | You failed. Something may have been made. | Asks again after 1 minute, and once more after another 5. Then the run is held up. |

With `ready` you can also give `stands_seconds`: for how many seconds the place stands without being asked for again.
yw asks for it once more before the first command after that time.

`offers` holds what the place has:

| Key | What it is |
|---|---|
| `isolation` | `none`: commands see the files and processes of the machine. `container`: they see neither, and share its kernel. `machine`: it is another machine, virtual or not. |
| `network` | `none`: commands reach nothing but the services of the place. `open`: they reach what lies outside. |
| `tools` | The tools by their names, each with its full version. |
| `services` | The names of the services that are up and answer. |
| `memory_mib` | The memory that commands can use, in MiB. |

### `execute`

Runs one command with a shell, at the top of the work. Nothing is on its standard input. What it prints goes to the
standard error of the program, because the standard output is for the answer.

| Outcome | Say it when | What yw does |
|---|---|---|
| `ended`, with a `status` | The command ended by itself. `status` is its exit status, from 0 to 255; after a signal it is 128 and the number of the signal. | Takes the status as that of a command on this machine. |
| `lost`, with a `reason` | You do not know how it ended: the place is gone or does not answer. | Asks for the place and runs the command again after 1 minute, and once more after another 5. Then the run is held up. |

Commands can run in one place at the same time. A command of `[[run.clean_up]]` runs once, and only where a place was
ready: it is not tried again, and no place is made for it.

### `release`

Gives the place up. All places of a run have 2 minutes for that, together.

| Outcome | Say it when | What yw does |
|---|---|---|
| `released` | Nothing is left of the place, or nothing was there. | Forgets it. |
| `kept`, with a `reason` | Something is left, or may be. | Tells the reason and keeps note of the place. `yw run resume`, `yw run stop` and `yw run delete` ask once more. |

yw asks for this also when it never heard that the place was ready. The request has no `handle` then.

## The request

One line of JSON, by [JSON-RPC 2.0](https://www.jsonrpc.org/specification). `id` is a text, and the answer repeats it.
`method` is `provide`, `execute` or `release`. The [JSON Schemas](extensions.md#the-forms-as-json-schemas) describe each
form. `params` holds:

| Key | In | What it is |
|---|---|---|
| `protocol` | all | The version of the request and the answer, a whole number: the newest that yw and the manifest both name. |
| `name` | all | What tells this place from every other: letters, digits and hyphens. |
| `settings` | all | What `run.toml` sets, by the names of the manifest. |
| `seconds_left` | all | How many seconds are left for the call. |
| `tree` | `provide` | The full path of the folder with the work, on the machine of whoever runs yw. |
| `commit` | `provide` | The full id of the commit that the folder stands at. |
| `needs` | `provide` | What the place has to have, by the [keys of the settings](run-settings.md#runexecutorsneeds). |
| `context` | `provide` | Texts by their names: `run`, the key of the run. |
| `handle` | `execute`, `release` | What you called the place when it was ready. |
| `command` | `execute` | What the shell runs. |
| `variables` | `execute` | The variables that the command gets beside those of the place: those that `variables` of `[run]` names, and those that yw sets. |

More keys can be added within a protocol. Pass over those you do not know.

## The answer

One JSON object on standard output, 1 MiB at most, with `"jsonrpc": "2.0"`, the `id` of the request and a `result`. The
`result` holds the `outcome` and what the tables above name beside it. The server keeps a `reason` that holds a run up,
and whoever runs yw reads it: name no secret there.

## The manifest and its variables

[The manifest](extensions.md#the-manifest) is the one of every program that is plugged in. `operations` names
`provide`, `execute` and `release`; yw refuses a manifest with only some of them. A WebAssembly module cannot lend a
place, because it reaches nothing outside the work.

A secret of the program itself, such as a token for the host, has to be named twice: in `variables` of the manifest,
and in `variables` of its `[[run.extensions]]`. Settings are no place for one: they stand in `run.toml`, and yw keeps
them with the run.

A run keeps the program that it began with. Put a new version into a folder of its own, and keep the old one until the
runs that use it are over and their places are given up.
