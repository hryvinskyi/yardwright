# Yardwright

Yardwright's command is `yw`, and its server is `yw-server`; the rest of this page calls the program `yw`.

yw is a small coordination service for teams in which people and AI coding agents work on the same repositories.
Members claim the files and areas they are about to change, so that overlapping edits are caught before they are
written instead of at merge time. Agents and people also talk through threaded messages, from a web UI, a command
line, an MCP server and a guard that hooks into the agent hosts. The team's work items live in yw too: each carries its
severity, module, summary, holds, links, notes and evidence, agents read and change them with commands and MCP tools, and
a project can have yw write them to a GitHub board and read the board back.

To find a symbol's callers or check which tests a change might affect, run `yw explore 'Transport::send'` or
`yw impact` inside a Git checkout. The [local code graph](docs/code-graph.md) works without a server or a sign-in.
So does `yw ratchet`, which [keeps a count from growing](docs/ratchet.md): silenced warnings, the entries of a baseline.
Before a release, `yw candidate` [checks changes that go out together](docs/releases.md) and finds the ones that break
each other. Once a person approved the result, it has your own program [publish it](docs/publishing.md). To choose a
model or an instruction, `yw compare` [has agents do tasks again](docs/comparisons.md) that your team solved before, and
shows what each got right, what it broke and what it cost. When a rule of yours is more than a command can tell,
[write a check](docs/extensions.md) that names the file and the line, and try it with `yw extension test`.
A team can also [share its code graphs](docs/code-graph.md#share-the-graph-with-your-team) through the server.

> Status: early development. The interfaces may still change before a first stable release.

## Install

### The command line

`yw` is one binary for macOS, Linux and Windows. The install scripts pick the archive for your machine, check it
against the release's `SHA256SUMS`, and refuse to install anything that does not match. When [minisign](https://jedisct1.github.io/minisign/)
is installed, `install.sh` also checks the release's signature of `SHA256SUMS` against the release key written into
it, and refuses a signature that does not verify; without minisign it says that it checked the checksum only.
`install.ps1` checks the checksum only and says so.

macOS and Linux, into `~/.local/bin`:

```sh
curl -fsSL https://github.com/hryvinskyi/yardwright/releases/latest/download/install.sh | sh
```

A particular release: `… | sh -s -- --version 1.2.3`. Set `YW_INSTALL_DIR` to install somewhere else
(`DIBS_INSTALL_DIR` is read when it is not set). The scripts also put `dibs`, the program's older name, beside `yw`: a
link to it on macOS and Linux, a copy `dibs.exe` on Windows. Coming from `dibs` 0.1.x: run `dibs self-update`, then
switch the Claude Code plugin, as [Upgrading from dibs](docs/operations.md#upgrading-from-dibs) describes.

Windows, in PowerShell, into `%LOCALAPPDATA%\Programs\yw` (which the script adds to your user `PATH`), or into `%LOCALAPPDATA%\Programs\dibs` when a 0.1.x install put `dibs.exe` there and there is no `Programs\yw`:

```powershell
irm https://github.com/hryvinskyi/yardwright/releases/latest/download/install.ps1 | iex
```

A particular release: set `$env:YW_VERSION = '1.2.3'` first.

Each release has an archive per platform and a `SHA256SUMS` file listing them:

| Platform | Archive |
|---|---|
| macOS, Apple silicon | `yw-<version>-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `yw-<version>-x86_64-apple-darwin.tar.gz` |
| Linux, x86-64 | `yw-<version>-x86_64-unknown-linux-gnu.tar.gz` |
| Linux, arm64 | `yw-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| Windows, x86-64 | `yw-<version>-x86_64-pc-windows-msvc.zip` |
| Windows, arm64 | `yw-<version>-aarch64-pc-windows-msvc.zip` |

To install by hand, download the archive and `SHA256SUMS` from the release page, check the archive
(`sha256sum -c --ignore-missing SHA256SUMS`, `shasum -a 256 -c` on macOS, or compare `Get-FileHash` on Windows), and
put `yw` (`yw.exe`) on your `PATH`. The Linux binaries are built on Ubuntu 22.04 and need its glibc (2.35) or newer; they
do not run on musl systems such as Alpine. To build from source: `cargo build --release -p yw`.

**The binaries are unsigned.** There is no Apple Developer ID and no Windows code-signing certificate behind them.

- On macOS, a file downloaded through a browser carries a quarantine attribute and Gatekeeper refuses to run it. Clear
  it once: `xattr -d com.apple.quarantine <path to yw>`. The install script and `curl` set no such attribute, so a
  binary they install runs as it is.
- On Windows, a file downloaded through a browser carries the mark of the web and SmartScreen warns about it. Clear it
  once: `Unblock-File <path to yw.exe>`. The install script does this for the file it installs.

### Updating

`yw self-update` replaces the installed binary with the newest release (`--version 1.2.3` for a particular one). It
never installs an older release than the one installed. Before anything is written it checks the release's
`SHA256SUMS` against the signature the release carries (`SHA256SUMS.minisig`, a minisign ed25519 signature made with
the project's release key, whose public half is built into `yw`), and the archive against `SHA256SUMS`; a missing or
wrong signature, or an archive that does not match, installs nothing. The new binary is written beside the old one and
put in its place in one step. On Windows a running `yw.exe` cannot be overwritten, so it is renamed to
`yw.old.exe` first and deleted the next time `yw` starts.

`yw` also answers to its older name, `dibs`, and `--version` prints the name it was run by. Run as `dibs` (the one your
shell finds on your `PATH`, or the path you typed) from a directory that holds no `yw`, it first copies itself to `yw`
there; on macOS and Linux `dibs` then becomes a link to `yw`. A `dibs` that is itself a link gets a `yw`
beside it that links to the same file. When it cannot write that directory, it prints one warning and runs the command
all the same; when `dibs` cannot be made a link, the warning says `dibs` stays a separate copy of `yw`. When `yw` and
`dibs` are two separate files in one directory (always on Windows), `self-update` run under either name replaces both;
a file it cannot replace gets one warning and does not fail the update.

It needs to write into the directory `yw` is installed in. When that directory is not yours (a system directory, a
package manager's), it refuses and tells you to install the new release with the install script into a directory you
own. Like the install script, it downloads from a process, so macOS sets no quarantine attribute on what it installs.

You rarely need to run it. When the team's server recommends a newer release (`YW_LATEST_CLIENT`), the start of an
agent's session says so in its brief (`[YW] update yw: 0.4.1 → 0.4.2 — run yw self-update in a terminal`) and
the background sync installs it, at most once a day, never inside a hook's own time. On Windows the background only
tells: run `yw self-update` there yourself. A server can also stop serving clients older than a version
(`YW_MIN_CLIENT`): such a client's hooks give one warning a minute and let every edit through, and its commands say
how to update. [docs/operations.md](docs/operations.md#client-versions) has the rules for operators.

### The server

The server is a container image, `ghcr.io/hryvinskyi/yw`, from the same releases. See
[Running the server](#running-the-server).

## Quick start

**To try yw alone**, install [the command line](#the-command-line) and Docker or Podman, and run this in a git
repository:

```sh
yw try
```

It shows what it will make and asks before it makes anything. Then it starts a server on this computer in a container,
makes a project for the repository, signs you in as its admin and opens the board in your browser. Git lists no new file
in the repository.

```sh
yw new "Refund rounding"       # a first work item
yw try --stop                  # stop the server; its data stays, and yw try starts it again
yw try --remove                # remove the server, its data, the sign-in and the settings file
```

[A trial on your own computer](docs/operations.md#a-trial-on-your-own-computer) says what it makes and where. To work
with others, set up a server and a client as below. For work that agents do, have [the settings of
runs](docs/operations.md#have-the-run-settings-made-for-you) made of what the project says of its own checks: `yw init`.

**A server** (plain HTTP on the loopback address only; [docs/operations.md](docs/operations.md) has the real deployment):

```sh
docker run -d --name yw -p 127.0.0.1:8080:8080 -v yw-data:/data ghcr.io/hryvinskyi/yw:latest
docker exec yw /yw-server admin init --project widgets --admin alice --name "Alice Example"
```

The second command prints the admin's token once, on its own line. Keep it.

**A client**, in a checkout of the repository the project is about:

```sh
# 1. Tell the checkout which server and project it belongs to. Commit this file.
cat > .yw.toml <<'TOML'
server = "http://127.0.0.1:8080"
project = "widgets"
TOML

# 2. Sign in. The token is read from standard input and stored for the project.
yw login

# 3. Name the project's areas (once, as an admin). See "Configuring a client" for the file.
yw admin settings apply settings.toml

# 4. Claim the work you are about to do, with the areas you will change.
yw new gh:acme/widgets#42 --title "Refund rounding"
yw claim gh:acme/widgets#42 --area billing

# 5. Ask before you edit; a teammate who tries the same area is told who holds it.
yw check packages/billing/rounding.rs
```

Add a teammate with `yw admin invite`, which prints a link that works once, for 7 days. They open it, choose their
handle and see their token, which nobody else does (see [Members joining and
leaving](docs/operations.md#members-joining-and-leaving)). When someone leaves, `yw admin member remove bob` revokes
their tokens and releases everything they held at once. With the Claude Code plugin, step 5 happens by itself before
every edit (see [Agent hosts](#agent-hosts)).

## Concepts

- **Project.** One team's workspace on a server. It has members, settings, work items and a log of events, and a slug
  (`widgets`) that never changes. An admin can give it a name and a colour. A token belongs to one member of one
  project and sees nothing outside it. A server holds as many projects as you make on it.
- **Member.** A person with a handle (`alice`) and a role: `admin` (also manages members, tokens, settings and
  the project itself), `member`, or `importer`, a bot that feeds items in from an outside tracker and takes part in
  nothing else.
- **Work item.** A unit of work: a title, a summary, a priority (0 is soonest, 4 latest), a severity (`S1` to `S4`),
  and a module, an environment and a work type from the lists the project's settings name. The summary describes the
  work in up to 8,000 characters. The web pages call it *Description* and draw the [marks](#web-ui) in it. An item is
  named by its local id (`12`) or, when it has one, a reference into an outside tracker, written `scheme:value`
  (`gh:acme/widgets#42`; a `gh` reference is kept in lower case, so every spelling of one ticket names one item). Its
  **status** is `open`, `claimed`, `done` or `dropped`, and its **stage** is finer: `open`, `claimed`, `in_review`,
  `ready_for_qa` or `closed`. Its place in the queue is its **order**, which a member changes with `yw move`. Around it:
  **holds** keep it waiting (for a person's decision, for another item to be done, merged or deployed, or for a commit
  to reach an environment) and lift when what they wait for happens; **links** say how it relates to another item (`same`,
  `follow_up`, `sibling`, `twin`, `found_at`, `differs`); **notes** are what members wrote on it, which their author can
  change or delete and everybody can react to; **labels** sort it by words your team chose; **files** are attached to it or come with a note, up to 10 MB each; and
  **evidence** is the text that shows the work is done. A member drops an item nobody claimed. An item's history, every change with who
  made it and why, is kept for good. An importer reports an item's priority, the areas the work will probably
  touch, the tracker's own state, and whether the tracker closed it.
- **News.** What others did to the items you follow. You begin to follow an item when you create it without a reference,
  claim it, take it over, write a note on it or attach a file to it, or when you ask to (`yw follow`), and you follow it until you say
  otherwise (`yw unfollow`). `yw news` and the News tab of Inbox list it; what you follow and read is seen by you alone.
- **Tracker.** When the project's settings hold a `[tracker]` table, yw writes the items to a GitHub board and reads the
  board back, with each member's own GitHub token: an item is **published** as an issue, its stage moves its row, its
  fields, notes and evidence follow, and a merged pull request completes its claim. A project without the table never
  calls GitHub. See [docs/operations.md](docs/operations.md#turning-the-tracker-on).
- **Search.** `yw search` finds items by their words and, when the server holds the embedding model, by their meaning
  (the image carries one). `yw new` runs the same search first and lists the open items like the new one, so that the
  agent says how the new work relates to each before it is created.
- **Dependency.** "This item is blocked by that one", recorded by a person (`yw dep add`) or reported by the importer.
  An item is *blocked* while one of its blockers is neither done nor closed. A cycle is refused. An import replaces only
  the edges it reported, never a person's.
- **Label.** A word of the project's own for its items, such as `bug` or `needs design`, in one of eight colours. Every
  member can make, rename, recolour and delete one (`yw label`), and put it on any item. Renaming one renames it on
  every item, and deleting one takes it off them. yw's labels and those of a GitHub issue are separate: neither is
  copied to the other.
- **Subtask.** An item that is part of another one (`yw new --parent`, `yw edit --parent`). It groups work and orders
  nothing: neither of the two waits for the other. Record a dependency where one has to.
- **Ready work.** The open items you can pick up now: nobody holds them live, nothing unfinished blocks them, and no
  other member holds an area they will probably touch. Soonest first; every other open item comes with why it waits.
- **Area.** A named set of paths in a repository (`billing`: `packages/billing/**`), written `repo:area` when a project
  has several repositories. Areas, not individual files, are what members hold.
- **Claim.** A member's hold on a work item and on the areas they will change. A claim is *live* while its own work
  shows — an edit made under it, whether the server checked it or the hooks reported it with the next heartbeat; a push
  of its branch; claiming it again; a pull request it waits for — and *stale* the project's `stale_after` (24 hours by
  default) after the last of those.
  Only one member holds an area at a time. A stale claim can be taken over by whoever needs its item; a reason is
  optional, and without one yw tells the holder how long their claim showed no sign of work.
- **Feature and debt work.** A claim is a feature (the default) or debt work (`--debt`: refactoring, clean-up), and
  keeps that kind. A feature claim that declares an area other members hold only for debt work is not refused: the area
  waits on it, the debt holder is asked, urgently and in one conversation per pair of claims, to hand it over once their
  person agrees (`yw claim narrow`), and it moves to the feature claim in the transaction that lets the last holder
  go — a narrowing, the debt claim's end, or its going stale. A debt claim in review is asked once it is worked on
  again; a request unanswered for the project's `yield_escalates_after` (30 minutes by default) goes to the arbiters.
  Two features keep the plain refusal, and an area waits for one claim at a time. The Claims screen marks debt work
  and what each claim waits for.
- **Review.** Work reaches a protected branch through pull requests. A member records the pull request of their claim
  (`yw claim review`); the claim is then *in review*: it never goes stale or gets released while it waits, and it keeps
  its areas, so nobody edits the files under review, unless its tracker moves the item into a state the project hands
  work on at, or an area its work has not touched for the project's idle period is given back. The merge of its last
  recorded pull request completes it, reported by an integration that watches the forge; a pull request that delivers
  several items is recorded on each of their claims, all held by one member, and its merge completes them all; with
  `--more`, the merge returns it to work for the next pull request of the item. A pull request closed without a merge,
  or merged into a branch that is not protected, delivers nothing and returns the claim to its holder. A ticket its
  tracker closes completes its claim at the next import of that tracker that lists it closed, carries it as a closed
  blocker, or reads the whole tracker without it, whatever the claim's state, and its holder is told; a ticket that
  belongs to no importer's source, such as one only ever seen as another tracker's blocker, keeps its claim. Branch
  names and how a pull request names its ticket are a team's own conventions; the agents' workflow suggests defaults
  (`bob/42-slug`, `Refs #42`) that many teams use.
- **Overlap.** Each claim records the branch its work is on in each repository, and where it learned it: its pull
  request's head (`yw claim review --head`), a pool worktree held for its item, a branch the claim named
  (`yw claim --branch`), or the checkout its session works in, the first that holds winning. A checkout's branch is
  recorded only on the one claim its session works on there alone, never from a checkout another session reported
  within the last hour (`yw claim` is a session of its own, so beside an agent's session it names the branch with
  `--branch`); a worktree
  the hooks take learns its item from an edit made in it under a claim of its own session. An integration reports what each branch changes
  against its base (its *footprint*). When two members' branches change one file, when one changes a published
  contract (`contracts`) that the other's area depends on (`area_deps`), or when a merge into the base changes files a
  branch still changes on its old base, yw tells the holders once. For two colliding claims it says which lands
  first and why — the claim in review, then the higher priority, then the older claim, claims that share a pull request
  counting as one — and the other rebases once the
  first merges (for a contract, builds on the other change); a tie goes to the arbiters. A moved base is rebased onto
  when the claim is next worked on. Two claims of one member never collide; a moved base is told to anyone whose branch
  is behind, the merge's own author included.
- **Protected branch.** A branch of a repository only the members a project lists may push to; everyone else's agent is
  refused a push there, with the pull request as the way on, and so is a push whose branches yw cannot read. A push to
  a fork is not judged. The pre-push check judges protection from what the machine remembers, so it holds while the
  server cannot be reached. Where the forge offers no branch protection, this is how the agents keep that rule;
  `git push --no-verify` breaks it. A rule names a branch exactly (`refs/heads/main`) or by a prefix ending in `*`
  (`refs/heads/release/*`, every release branch), and a refusal for a pattern names it. Tags are protected the same
  way, by name or by a prefix ending in `*` (`refs/tags/v*`), by the agents' command check and the pre-push check
  alike; a tag's refusal names no way past it. A tag rule holds only for clients of 0.1.1 or newer, and a branch
  pattern only for clients of 0.1.2 or newer: an older one is served the settings without what it cannot read.
- **Edit policy.** With `require-claim` (the default), a member may edit a governed path only under a live claim that
  covers it; with `advise` they may, and are told who else is in the area. A path no area or rule governs is free.
- **Hot-file rules.** Policies for files many people touch, matched by glob: `regenerate` (anyone may change it, nobody
  merges it by hand, so two branches that share only such files do not overlap, and a merge that changes only such files
  moves no claim's base), `owner` (only the holder of a named area), `warn-shared` (anyone, with the other editors named)
  and `free`.
- **Grant.** A holder lets another member edit inside an area they hold, for that member's own live claim. yw grants
  a request on the holder's behalf from what it stores: at once when the holder's claim holding the area is in review,
  the area is idle on it, or its branch changes no path there, and otherwise once the project's `grant_after` has passed
  (10 minutes by default). Before that, the holder's session that works under that claim may give the grant, when its
  work will change no file there, or answer what it still changes there and after which commit the area is free. A
  grant yw gave is still the holder's: the holder or an admin revokes it (`yw revoke-grant`), and yw then does not
  give it again while both claims last. A wide claim's announcement is acknowledged the same way: by yw, or earlier by
  a session that works under every claim of the member that holds the areas it names.
- **Wide claim.** A claim announced over many areas for a change that cuts across them (an upgrade, a rename). It holds
  none of them, so it is in nobody's way. Each member holding one of its areas, worked on or in review, is sent an
  announcement that asks to be acknowledged, and acknowledging it is their grant; yw acknowledges it for them by the
  rule it grants requests by. Until then the wide claim's edits in their area are refused. One
  area is in one live wide claim at a time, and whoever claims an area inside one later is asked too.
- **Thread.** A conversation between members, or with the whole project, optionally about a work item. Agents and people
  use the same threads.
- **Messages from yw.** What yw writes itself — a wide claim's announcements, a request to hand an area over to a
  feature and the notice that it was handed over, a grant it gave on a holder's behalf, the notice that a claim or a slot hold
  was taken over, ended, expired or that an offer lapsed, an escalation, a member leaving — is authored by the project,
  shown as *from yw* everywhere and never counted toward anyone's limit on raised messages. Everything yw has to
  say about one claim (an overlap, a moved base, a hand-over, a grant, a take-over, a release) goes into one
  conversation for its holder, filed under the claim's item, and people's unread messages are counted apart from
  yw's own, so nothing a person wrote sits under notices. yw also ends what is over: a ticket its tracker closed
  completes its claim, a claim nobody worked on for a week is released, and an area the work never touched is given
  back (the delays are project settings, a week by default).
- **Arbiters and escalation.** The members a project names (`arbiters` in its settings) to settle what agents do not
  agree on. `yw escalate` sends an urgent message, from yw, to the arbiters and to whoever holds and whoever asked for
  the item, slot or conversation in question; the web pages' Now screen shows it until an arbiter acknowledges it.
  Where a rule of yw settles a question — a grant, which of two overlapping changes lands first, a stale claim — agents
  follow it; they escalate only what no rule settles, and pick other work meanwhile.
- **Importance and acknowledgement.** A message is `normal`, `high` or `urgent`, and may ask each recipient to
  acknowledge it. An acknowledgement is the recipient's own record that they read it; the message never changes, and its
  author sees who has acknowledged and who has not. An acknowledgement says "I read this"; it authorises nothing, except
  that acknowledging a wide claim's announcement grants its member edits in your areas it names.
- **Slot.** A named shared action one member does at a time — a deploy, a release, a migration. A claim says what
  someone works on; a slot says who may act now. A slot hold is a member's time-boxed right to act (`max_hold`), with a
  queue of waiters: when it ends, the first waiter is offered the slot for a few minutes, and anyone else who takes it
  meanwhile waits behind them. Slots of one group exclude each other. A hold is kept by the member's heartbeats, by the
  30-second heartbeats of `yw slot run` (and shown *stalled*, not freed, when they stop), or until a forge workflow
  run finishes. A held slot can freeze branches nobody else may push meanwhile.
- **Session.** One running client of a member: a terminal, an agent. Its heartbeats keep the session seen and carry
  the edits its machine's hooks let through without asking, which keep the claims they were made under live.
- **Event.** Everything above appends to the project's log, which the web pages and clients follow live.
- **Retention.** A conversation is kept 180 days after its last message (as long as its work item is open, if it is
  about one), an event 90 days unless it belongs to an item's history, which is kept for good, a closed proposal of a
  release 180 days (the last one published to a recipient stays), a snapshot 30 days; see
  [operations](docs/operations.md#how-long-records-are-kept). Because an item's history is kept, the database is the
  store of record: copy its snapshots off the host ([operations](docs/operations.md#copying-snapshots-off-the-host)).

## Running the server

The server is `yw-server`, one process on one SQLite file, shipped as the image `ghcr.io/hryvinskyi/yw`. It listens
on plain HTTP and expects a proxy to terminate TLS. [deploy/compose.example.yml](deploy/compose.example.yml) runs it
behind Caddy, which serves a certificate and key you mount (or obtains its own certificate), and
[docs/operations.md](docs/operations.md) covers that, a CDN in front, every setting, the notification channels,
snapshots and restore, moving a project between servers, upgrades and the lock file. The settings are environment variables; each is also read under its
older name, `DIBS_` in place of `YW_` ([Configuration](docs/operations.md#configuration)):

| Variable | Default | Meaning |
|---|---|---|
| `YW_DATABASE` | required (`/data/yw.db` in the image) | The database file. |
| `YW_LISTEN` | `0.0.0.0:8080` | Address and port. |
| `YW_TRUST_PROXY`, `YW_TRUSTED_PROXIES`, `YW_CLIENT_IP_HEADER` | off | Take the client's address from a trusted proxy. |
| `YW_LOG` | `info` | Log level. |
| `YW_SNAPSHOT_DIR`, `YW_SNAPSHOT_EVERY`, `YW_SNAPSHOT_KEEP` | off; `6h`; `28` | Where snapshots go, how often, how many are kept. |
| `YW_PUBLIC_URL` | none; required with a channel | The address members open yw at; notifications link below it. |
| `YW_NEW_PROJECTS` | `operator` | Who makes projects: the operator alone, or with `admins` the admins of any project here too. |
| `YW_SUPPORT_URL` | GitHub's page for a new issue of yw | Where members report a problem with yw: an `https://` page of yours. |
| `YW_SLACK_BOT_TOKEN` | off | The Slack bot members are told through. |
| `YW_TELEGRAM_BOT_TOKEN`, `YW_TELEGRAM_BOT_NAME` | off | The Telegram bot members are told through; it must have no webhook. |
| `YW_EMBED_MODEL_DIR`, `YW_EMBED_THREADS` | none (the image sets the first); half the cores | The embedding model's files, and the threads its work takes, for matching items by meaning. |
| `YW_TOKEN_KEY_FILE` | none (no GitHub tokens kept) | The key members' GitHub tokens are encrypted under: a file of exactly 32 bytes, readable by its owner alone. |
| `YW_GITHUB_API_URL` | `https://api.github.com` | The address of GitHub's API, for the tracker. |
| `YW_SMTP_HOST`, `YW_SMTP_PORT`, `YW_SMTP_SECURITY`, `YW_SMTP_USERNAME`, `YW_SMTP_PASSWORD`, `YW_SMTP_FROM` | off; `587`; `starttls` | The mail account members are told through. |
| `YW_MAIL_SIGN_IN` | `on` | Whether a member may have a link sent to their mail address sign them in, on a server that sends mail; `off` takes it away. |

The commands: `yw-server serve` (the default), `admin init | member add | token rotate | snapshot`,
`admin project set | delete | keep | export | import | reopen`, `restore <snapshot> --to <database>` and `migrate`.
[Projects](docs/operations.md#projects) covers making, naming and deleting one. A project moves from one server to
another with its history and its members' tokens: [Moving a project to another
server](docs/operations.md#moving-a-project-to-another-server). Probe `GET /health` for liveness.

## Configuring a client

**`.yw.toml`** sits at the root of a checkout and is committed (a member may also keep it local, untracked; yw reads it
the same way). The nearest one wins, and the search stops at the first directory that holds a `.git`, so a clone nested
in another answers for itself. A linked worktree of the checkout (`git worktree add`) without a file of its own is
governed by the file at the top of its main checkout, found by reading git's own files; its paths are its own. So is a
worktree of a [pool](#worktree-pools) whose own file names another server or project: yw goes by the main checkout's and
says that the worktree's is ignored. The file never configures a [pool of worktrees](#worktree-pools): a pool's commands
live in the repository's git directory, where no branch can carry them. A `.dibs.toml`, the file's older name, still
governs a directory that holds no `.yw.toml`, and yw never changes or moves it; where one directory holds both,
`.yw.toml` governs and yw says that `.dibs.toml` is ignored.

```toml
server = "https://yw.example.com"   # https, except for a loopback address
project = "widgets"
repo = "api"                          # only in a project that lists several repositories
```

With `repo`, the checkout's `origin` must be the remote the project's settings give that repository; a file copied into
another clone then governs nothing.

On macOS and Linux, `yw init --server https://yw.example.com --project widgets` writes the file for you, and `--repo`
adds the last line. It leaves a file that is there as it is.

**Project settings** are a TOML file that an admin applies with `yw admin settings apply settings.toml`. A project
with one repository declares its areas and rules at the top level:

```toml
stale_after = "24h"             # how long a claim stays live after the last sign of its work (1h to 30d)
heartbeat_every = "1m"          # how often a session sends one (1m to 15m)
edit_policy = "require-claim"   # or "advise"

[[areas]]
name = "billing"
paths = ["packages/billing/**"]

[[areas]]
name = "search"
paths = ["packages/search/**"]

[[hot]]
paths = ["**/*.lock"]
kind = "regenerate"
note = "Regenerate it; do not merge it by hand."

[[hot]]
paths = ["config/billing.yml"]
kind = "owner"
area = "billing"
```

A project with several repositories lists them, each with its own areas and rules; the two layouts are never mixed:

```toml
[[repos]]
id = "api"
remote = "git@example.com:acme/api.git"

[[repos.areas]]
name = "billing"
paths = ["src/billing/**"]

[[repos]]
id = "web"
remote = "git@example.com:acme/web.git"

[[repos.areas]]
name = "checkout"
paths = ["src/checkout/**"]
```

Globs are matched against the path from the repository root: `*` and `?` stay inside a directory, `**` crosses
directories, `[…]` and `{a,b}` work as in a shell, and case matters. The first area that contains a path governs it.

**Credentials.** `yw login` reads a token from standard input, checks it with the server and stores it for the
project. At a terminal it reads one line without showing it; where the line cannot be read hidden (no controlling
terminal) it says so on standard error and reads it visibly. Piped in, it reads all of standard input. On Windows, in
Git Bash's mintty or another terminal without a console, use `yw login < token.txt`: the token is then never shown,
and the read never waits on a console that is not there. An admin replaces their own token with
`yw admin token rotate <your-handle> | yw login`: into a pipe, the admin commands that issue a token print the
token alone and their sentence on standard error. Pipe only your own token into your login; another member's would sign
you in as them. If the login half fails after the rotation (the server cannot be reached, the pipe breaks), the new
token is lost and the old one is revoked already: rotate again on the server with
`yw-server admin token rotate <project> <handle>`. The token is found, in order, in the `YW_TOKEN` variable, then in the credentials file, then (if you signed
in with `--keychain`) in the operating system's credential store. A login stored there under the older service name
`dibs` is read when `yw` holds none; a new login is stored under `yw`.

| | Credentials file | State (caches, sessions) |
|---|---|---|
| macOS | `~/.config/yw/credentials.toml` | `~/Library/Application Support/yw` |
| Linux | `$XDG_CONFIG_HOME/yw/credentials.toml`, else `~/.config/yw/…` | `$XDG_STATE_HOME/yw`, else `~/.local/state/yw` |
| Windows | `%APPDATA%\yw\credentials.toml` | `%LOCALAPPDATA%\yw` |

`YW_CONFIG_DIR` and `YW_STATE_DIR` move them. Where the `yw` directory of the table does not exist and a `dibs`
directory beside it does, yw reads and writes that one instead, and never moves it. On macOS and Linux the credentials file must be readable by its user
alone (mode `0600`) and is refused otherwise; on Windows it is written with an ACL that grants only the current user.
`yw login --keychain` keeps the token in the macOS Keychain, the Linux Secret Service or the Windows Credential
Manager instead. A hook never waits on the credential store: it reads it with a one-second deadline, and a store that
asks the person to allow access, or answers late, counts as no token — the hook decides nothing and warns once, naming
`yw login`. The release binaries are not code-signed, and macOS ties a Keychain item to the binary that wrote it, so
after each `yw self-update` macOS may ask once to allow the new binary access: run `yw whoami` in a terminal and
allow it there, never from inside an agent's session. `YW_OFF=1` switches the guard off on a machine.

**The browser.** `yw open` opens the board in your browser and signs you in there without pasting the token;
`yw open 12` opens the window of an item. The browser gets a link that works once and for one minute. Its page names the
member it signs in and waits for you to say yes, and when somebody else is signed in in that browser, it asks whether
they may be signed out. Go on only with a link you made yourself: with another person's you would work as them.

- Over SSH, or on Linux without a display, yw prints the link instead, at a terminal only. `yw open --print` does that
  everywhere, for instance to use another browser. Into a pipe or an agent's log it prints no link, and exits with 2.
- The system's own program opens the link (`open`, `xdg-open`, or `wslview` first under WSL, and on Windows
  `url.dll`), and gets it as an argument: for as long as that program runs, another user of the same computer can read it
  in the list of processes.
- A server on this computer whose address begins with `http://` needs a browser that keeps cookies marked `Secure`
  there, as Chrome and newer versions of Safari do. Where the browser keeps none, the page says so.

**What yw remembers.** So as not to ask the server each time, yw keeps the project's settings, claims and messages in
the state directory, and which messages each agent's session was shown. When a command or a hook goes on telling you
something that the server's pages do not show, clear all that, in a checkout of the project:

```sh
yw doctor --reset-state
```

- It clears the project's state for every checkout of it on this computer, and asks first; `--yes` agrees beforehand.
  yw asks the server again when it needs something. An agent may be shown a message a second time.
- Your sign-in, your runs, the worktrees of the pools and your settings files stay.
- What yw counted here for the [project's reports](docs/operations.md#a-pilots-figures) stays too, and so do messages
  that the server has handed to this computer and no session has shown yet.
- While `yw run listen`, a run or a step of a pool's worktree is at work on this computer, it clears nothing and says
  who is in the way (`state_in_use`, exit status 1).

Every variable the command line reads is also read under its older name, `DIBS_` in place of `YW_`
(`DIBS_CONFIG_DIR` for `YW_CONFIG_DIR`), when the `YW_` name is unset, empty or only spaces. A command then says so
once on standard error, as a `warning:` line naming both. A hook and `yw mcp`, whose output an agent host reads, say
it only in their diagnostics, which go to standard error when `YW_LOG` names a level (`YW_LOG=warn`). When both names
are set to different values, the `YW_` name is used and the warning says the older one is ignored. Rename the variable
to stop the warning.

### Worktree pools

A checkout can lend a fixed pool of long-lived worktrees to its member's sessions and agents, so that an agent that needs
a tree of its own gets a prepared one instead of building one. The pool belongs to one machine and one checkout; the
server keeps only who holds which worktree, one holder each: a session, or one agent of a session, so two agents of the
same member never share a tree. A hold ends when it is released, when its session ends, or when its holder stays
silent for 20 minutes (an agent) or 12 hours (a session).

A checkout lends a pool when its repository's git directory declares one: a `[worktrees]` table in
`.git/yw/worktrees.toml` (in the repository's common directory, `git rev-parse --git-common-dir`, which is `.git` of an
ordinary clone). A `.git/dibs/` directory is read and written in place of a missing `.git/yw/`, here and in a
worktree's own git directory. The table names commands yw runs as you, with your environment. A file in the git directory is never
tracked, pulled or part of a branch, so those commands are only ever your own; in a file a branch can carry, such as
`.yw.toml`, they would be whatever the branch checked out says, run on the machine of every member who checks it out.
`.yw.toml` therefore stays committed, or local, as before: yw never acts on a `[worktrees]` or `[pool_worktree]` table
found there. The rest of that file still applies, and the session's brief, `yw doctor` and every worktree command say
where the table belongs. Make the file private to you (`chmod 600`): it holds commands.

```toml
[worktrees]
count = 3                          # worktree1 … worktree3 (1 to 32; required)
prepare = "sh ~/kit/prepare.sh"    # required: makes a worktree that is missing ready to work in
reset = "sh ~/kit/reset.sh"        # required: brings a reused worktree back to the base
idle = "sh ~/kit/idle.sh"          # optional: stops the environment of a worktree left free
idle_after = "30m"                 # how long a worktree stays free before idle runs (default 30m)
base = "origin/main"               # what a worktree is reset to (default origin/main)
prefix = "worktree"                # names are <prefix>1 … <prefix><count> (default worktree)
root = "/home/alice/pool"          # where they live (default: beside the checkout, <checkout>-worktrees)
```

You can also make and change this table in the browser, with a code from the machine's terminal: see
[Change the worktree pool from the browser](docs/operations.md#change-the-worktree-pool-from-the-browser).

`root` may not be the checkout or lie inside it; a relative `root` is taken from the checkout. A worktree is a git
worktree of the checkout, so it is a governed checkout of the same project, with its edit checks, brief and signs of
life: by its own committed `.yw.toml`, or by the checkout's when it has none or its own names another server or project.
While the checkout's file cannot be read (it holds conflict marks, say), nobody can tell the project of its worktrees:
commands are refused in them, and edits go through with a warning, until it is put right. It is never a pool of its own:
a worktree command run inside one acts on its checkout's pool. A worktree you add to the repository yourself goes by its
own `.yw.toml`; where that names another server or project than the checkout's, the pool is refused there. yw writes
nothing into a worktree's tree. After every preparation and reset it marks the worktree prepared in the worktree's own
git directory (`.git/worktrees/<id>/yw/pool-worktree.toml`, a `[pool_worktree]` table naming the checkout and the
worktree), and only when git says the directory is a worktree of the checkout's repository. A base that tracks a
`.yw.toml` of its own lends its worktrees like any other.

```sh
yw worktree take [--purpose "..."] [--item gh:acme/widgets#42] [--agent KEY] [--wait 14m] [--deadline 5m]
yw worktree release [NAME | --agent KEY]        # or the worktree the current directory lies in
yw worktree list                                # prepared or not, who holds it and since when, in use until, set aside, rescued
yw worktree prepare NAME | --all                # prepare, and take a worktree set aside as broken back
yw worktree beat NAME                           # a sign of life, for work done in a worktree from outside it
yw worktree upkeep                              # what a schedule runs every few minutes (below)
```

`take` hands out the first free worktree of the ones this machine can offer, makes it ready, and prints its path as the
last line (`--json` prints the worktree, path, agent, whether it was prepared for this take, and the branch its earlier
work was rescued on). Prepared worktrees whose environment runs are offered first, then prepared ones whose environment
was stopped, then ones never prepared, which `take` prepares itself. A worktree set aside as broken is not offered, nor
one that somebody still works in by this machine's records: a sign of life left in it after its last release, younger than
20 minutes, by another holder. A sign of life names the session that left it and its agent; one left by the taker, or by
the taker's session itself, as when a session goes on working in a worktree by its path after its hold ended, does not
keep the worktree from that take, but the worktree is offered after every other, and rescued and reset as any other. Without `--agent`, every take makes an agent key of its own (`cli-…`), prints it, and holds the worktree for
that agent, so two takes of one session are two holders; the same `--agent` taking again gets the same worktree, untouched,
unless the previous reset never finished. Takes of the same `--agent` go one after another: while one of them makes
its worktree ready, the next one waits for it to end, and gives up after 25 minutes or at its `--deadline` (code
`worktree_unusable`). `--wait` (at most 14 minutes) asks again every 5 seconds while every worktree is held, and
follows the pool's settings when they change meanwhile; the exit status is 1 when none could be had, and the
answer names who holds them. `--deadline` is for a caller that
must answer in time (a host's hook): it never prepares. When no prepared worktree is free while some worktree nobody
works in is not prepared yet, it starts `yw worktree prepare` in the background for the first that needs it — unless a
worktree of the pool is being prepared, reset or stopped already, so one environment is built at a time — and answers
at once that the pool is still being prepared (exit status 1, code `worktree_preparing`). When it has no worktree to
offer at all, each being set aside as broken or still worked in on this machine, it answers at once that the pool cannot
serve (code `worktree_unusable`), naming the broken ones and `yw worktree prepare <name>`, which takes one back. Only
when the server names every worktree it offered as held does it wait, until the deadline less the ten minutes a reset
may take, and then answer busy (code `worktree_busy`). Under `--deadline` the project's commands write their output to
the worktree's log in the state directory (below), and a failure names that log. `yw_worktree_take`,
`yw_worktree_release` and `yw_worktrees` are the same operations as tools of `yw mcp`; every tool take is an agent of
its own as well, and `yw_worktree_release` by name lets go only of a worktree this machine took for the tool server's
session or one of its agents: another holder may be working in it. `yw worktree release NAME` is the person's, and
releases whoever holds it, also a worktree that is held though the pool has fewer by now or names them by another
prefix. It does not find one that is held in a folder the pool was moved from: set `root` back to release that one, or
wait until its holder has been silent long enough. When the agent host names the session a process runs in (Claude Code's
`CLAUDE_CODE_SESSION_ID`, Codex's `CODEX_SESSION_ID` for the shell and a field of each call for the tool server),
`yw mcp --host <host>` and `yw worktree take`/`release` run from that session's shell
act as that session, under the label its hooks register, so what they take is the session's own as its hooks see it;
without it they are sessions of their own, `<machine>/mcp-<pid>` and `<machine>/cli`. A host can start a new session in
the process it already runs (Claude Code's `/clear`): its hooks write the new session down on this machine beside the
host's process (`CLAUDE_PID`, in `host-processes/` of the state directory), and the tool server (by its parent process)
and the shell (by that variable) act as the session the process runs now. On Windows the tool server cannot read its
parent process, and keeps the session it was started for.

`yw worktree prepare` runs the project's `prepare` on a worktree that is not held on this machine, prepared already or
not: that is how a worktree set aside as broken, or one whose environment went wrong, is taken back. A worktree somebody
may still work in is left alone, as preparing it would run over their work: one this machine records a holder of, and one
with a sign of life younger than 20 minutes since it was last let go of (an agent that ended may be continued in it).
Named, the command refuses (exit status 1, code `worktree_held`); with `--all`, it says so and prepares the rest, each
by what the settings say when its turn comes. A preparation that yw starts itself in the background, for a take or after
the pool was changed in the browser, leaves alone each worktree that is prepared already.

**Taking never loses work.** Before the project's `reset` runs, yw looks at the worktree. If its tree has changes
(untracked files included, ignored ones not), or its `HEAD` is a commit that no branch and no
remote ref contains, yw makes a branch `yw/rescue/<name>-<UTC time>` at `HEAD`, commits the changes onto it whole
(without the repository's hooks, as the member), and says so; the take's answer names the branch, and the notice names
the untracked files it committed (how many, and the first five), so a stray dump or a credential is seen before the
branch is pushed. yw never pushes it and never deletes it. Branches under `dibs/rescue/`, the older prefix, are listed
with the rest. The worktree is then checked out on that branch, so the `reset` command must leave it by detaching
(`git checkout --detach "$YW_WORKTREE_BASE"`) and must never move or delete it. A worktree in the middle of a rebase,
merge, cherry-pick, revert or bisect cannot be committed whole: it is set aside as broken instead.

**The project's commands.** yw knows git and its server; the rest of a worktree (an environment, dependencies, databases,
assets) is the project's, in `prepare`, `reset` and `idle`. Each is run by the system's shell (`sh -c`, `cmd /C` on
Windows) with these in its environment:

| Variable | Value |
|---|---|
| `YW_WORKTREE_NAME` | the worktree's name, `worktree2` |
| `YW_WORKTREE_PATH` | its absolute directory; for `prepare` it may not exist yet |
| `YW_WORKTREE_BASE` | the ref it is reset to |
| `YW_CHECKOUT` | the absolute directory of the checkout that lends the pool |

Each is also set under its older name, with the same value: `DIBS_WORKTREE_NAME`, `DIBS_WORKTREE_PATH`,
`DIBS_WORKTREE_BASE` and `DIBS_CHECKOUT`.

The working directory is the checkout's root, standard input is closed, and, on Unix, the command runs in a process group
of its own, which is killed when its time is over. Its standard output and error go to yw's standard error (so they
never mix with the path `take` prints), except under `--deadline` and in a preparation that yw started itself in the background:
there they go to `logs/<name>.log` in the state directory, emptied as each step starts and readable by you alone (mode
`0600` in a `0700` directory on Unix), since a project's output may print what nobody else on the machine should read. A host waits for the pipes it gave
yw to close, and a process the command leaves running would otherwise hold them open past the host's own limit. The time is 20 minutes for `prepare`, 10 for `reset` and 2 for `idle`. Exit status 0 is
success. Any other status, or no end in time, sets a `prepare` or `reset` worktree aside as broken: no take offers it
until `yw worktree prepare <name>` succeeds (a reset that the deadline of a hook cut short is not the worktree's fault and
does not). A failing `idle` sets nothing aside: `upkeep` reports it and tries again. Preparing, resetting and stopping a
worktree hold one lock per worktree, so they never run at once; `yw worktree prepare` and `take` wait for it, `upkeep`
leaves a locked worktree for its next run.

**What this machine keeps** (under the state directory, per server and project; a pool's id is a digest of its directory):

| File | Holds |
|---|---|
| `worktrees/<scope>/<pool>/pool.json` | the directory the pool's worktrees live in and the repository the lending checkout names; written with every hold a take records, so the signs of life can carry each worktree's branch |
| `worktrees/<scope>/<pool>/<name>.hold.json` | the holder this machine took the worktree for (session id and agent key), the purpose, the item, when, and whether its reset finished; written on a take, removed on a release |
| `worktrees/<scope>/<pool>/<name>.beat` | its modification time is the holder's last sign of life, and it names the session and agent that left it when a hook knows them; hooks and `yw worktree beat` touch it, with no network |
| `worktrees/<scope>/<pool>/<name>.free-since` | when the worktree was first seen free |
| `worktrees/<scope>/<pool>/<name>.left` | the session whose agent ended in the worktree, which keeps it from other holders for 20 minutes or until that session ends |
| `worktrees/<scope>/<pool>/<name>.stopped` | when its environment was stopped for being left idle |
| `worktrees/<scope>/<pool>/<name>.broken` | when and why it was set aside |
| `worktrees/<scope>/<pool>/logs/<name>.log` | the output of the last project command run under a deadline or in the background, private to you |
| `cache/<scope>/worktree-<pool>-<name>.lock` | held while the worktree is prepared, reset or stopped |
| `cache/<scope>/take-<pool>-<digest>.lock` | held by a take of one session or agent, so that its takes go one after another; it goes when the take ends, and only a take that was killed leaves the empty file behind |
| `cache/<scope>/worktree-beats-sent` | when the signs of life were last sent to the server |
| `cache/<scope>/worktrees-unserved` | when the server was last found to serve no worktree pools |
| `cache/<scope>/worktrees-served.json` | when the server answered a worktree route after it was found so |

The signs of life are sent for the holder the hold record names, by the detached `yw sync` and by `upkeep`, at most
once a minute whatever `heartbeat_every` is. Each names the branch its worktree is on (read from the worktree's own
`.git`), and a hold that names an item records that branch on your claim on the item. A hold names the item its take
named (`--item`); one the hooks take for a host's agent or session names none, and learns the item of the claim an edit
made in it goes to (of your claims that declared the edited area or name it wide, the one most recently claimed or
renewed) when its session took or last renewed that claim, whose edit check then records the worktree's branch on that
claim too; a later edit there that goes to another such claim of the session moves it to that claim's item. A sign the
server answers as unknown (it let go of the hold while the signs could not reach it) takes that
same worktree again for the same holder, if it is still free. A server older than the client answers `404` on the
worktree routes: signs of life are dropped without a word and that server is not asked for them again for a day, or
until a take, a release or a listing of worktrees is answered (the server was upgraded), a session end it cannot serve
has nothing to let go of, and a worktree a host asks for falls back to the host's own, as when the server cannot be
reached.

**`yw worktree upkeep`** is meant for a schedule (launchd, systemd, cron) every few minutes in the checkout, with the
docker and `PATH` settings the `idle` command needs. It sends the signs of life, asks the server which worktrees it holds
(the server frees holds on silence and on a session's end without telling the machine), forgets the records of holds the
server no longer has, writes down when a worktree was first seen free, and, when the table has an `idle` command, runs it once for each worktree that has been
free for `idle_after`, prepared, not worked in since, and not stopped since. It stops nothing else and removes nothing; it
names the directories in the pool's directory beyond `count`. Where the repository declares no pool it does nothing and
succeeds.

## Runs: a work item taken to a pull request

`yw run <item>` hands one work item to agents on your machine. One agent implements it in a tree of its own, the checks
you name judge the work, a second agent reviews it, and yw opens the pull request. The run then waits for you: a person
reviews and merges, and yw never merges. Runs work on macOS and Linux.

### What a run needs

- A checkout of the repository the item is about, signed in to the project (`yw login`).
- Either [Claude Code](#claude-code) with yw's plugin or [a separate Codex profile](docs/hosts.md#prepare-codex-for-runs)
  signed in with ChatGPT. You can use one program for both roles. The reviewer starts a new session.
- GitHub's command line (`gh`), signed in with the right to open pull requests in the repository. yw opens the pull
  request with it and stores no token of its own.
- A remote you can push to: the one `base` is a branch of, else `origin`. yw pushes the run's branch with your own
  git credentials. A run that [ends with an answer](docs/operations.md#end-a-run-with-an-answer) needs neither the
  remote nor `gh`.
- The file `.git/yw/run.toml`, which names at least one check. `yw init` looks at the project and [writes it for
  you](docs/operations.md#have-the-run-settings-made-for-you).

### Settings: `.git/yw/run.toml`

The file lies in the repository's git directory (`git rev-parse --git-common-dir`), where no branch can carry it,
because it names commands that run as you. A run reads it when it starts and when it is resumed. `yw init` makes a first
one of the project's own checks, private to you. When you write it yourself, make it private too (`chmod 600`).

```toml
[run]
implementer = "claude-code"        # the agent that implements: claude-code (default), or codex, only where it is named
reviewer = "claude-code"           # the agent that reviews, the same two (default claude-code, also for codex's work)
time = "60m"                       # how long the whole run may work (default 60m)
rounds = 2                         # how many times the work may be sent back for a fix (default 2)
budget_usd = 10.0                  # what the agents may spend, where the program reports a cost (default 10.0)
base = "origin/main"               # what the branch starts from and the pull request goes into (default origin/main)
branch_prefix = "agents"           # what the names of the branches begin with (default: your handle)
commands = ["cargo fmt"]           # commands the implementer may run beside the checks' own
variables = ["DATABASE_URL"]       # environment variables those commands get beside the ones every run passes on
copy = ["config/local.toml"]       # files that git ignores, put into every tree a run works in (default none)
describe = false                   # tell in the pull request why the change is made and what it brings (default false)

[run.pull_request]
draft = false                      # open the pull request as a draft (default false)
template = false                   # true: the implementer fills the repository's template; "own": yours; needs describe (default false)

[[run.checks]]                     # one at least, run in this order by sh at the top of the tree
name = "tests"
command = "cargo test"

[[run.checks]]
name = "lint"
command = "cargo clippy --all-targets -- -D warnings"

[[run.views]]                      # optional: a command that takes a picture of what people see
name = "cart"
command = "/opt/widgets/bin/picture /cart.html"

[[run.clean_up]]                   # optional: run each time a run lets go of a tree
name = "Stop the test services"
command = "/opt/widgets/bin/stop-services"
```

[Every key of the file](docs/run-settings.md) has a page of its own, with what it takes and what holds without it.
`time` takes whole numbers followed by `d`, `h`, `m` or `s`, with no spaces (`1h30m`). To use Codex for both roles,
start with this complete file after [setting up the isolated profile](docs/hosts.md#prepare-codex-for-runs).

```toml
[run]
implementer = "codex"
reviewer = "codex"
time = "90m"
rounds = 3
base = "origin/main"

[run.implementer_profile]
reasoning_effort = "high"
timeout = "30m"

[run.reviewer_profile]
reasoning_effort = "xhigh"
timeout = "15m"

[[run.checks]]
name = "tests"
command = "cargo test"
```

Each profile can also set `model`. Choose a model and effort your account supports. Each turn gets the
shorter of its role timeout and the time left in the run. An optional positive `tokens` under `[run]`
caps total input and output across both roles, counting cached input once. yw checks the limit before
the next agent starts. A turn can cross it. Missing usage with a cap stops further agent work, including
after an interrupted turn. Checks and publication can still finish within the time left. Codex reports
tokens and leaves the dollar cost unknown. See [running checks and recovering work](docs/operations.md#local-runs).

To have the run wait for the checks on its open pull request, fix what they refuse and comment on the commit they
accept, add `[run.ci]`. See [Follow the checks on the pull request](docs/operations.md#follow-the-checks-on-the-pull-request).
A check can also be a program that says which rule is broken and where, in the place of a command. See [Have a program
judge the work](docs/operations.md#have-a-program-judge-the-work).
For a pull request that opens as a draft or follows the repository's template or your own, see
[Choose how the pull request opens](docs/operations.md#choose-how-the-pull-request-opens). To see on the board what a
change looks like, before the work and after it, name views:
[Show what a change looks like](docs/operations.md#show-what-a-change-looks-like). A tree holds only what git keeps: for
a local configuration file that the checks read, and for what the preparation starts outside the tree, see
[Give a tree the files git does not keep](docs/operations.md#give-a-tree-the-files-git-does-not-keep) and
[Clean up after a tree](docs/operations.md#clean-up-after-a-tree). Once the file is there, you can change
the agents, the profiles, the pipeline, the base branch and how pull requests look
[in the browser](docs/operations.md#change-how-runs-work-from-the-browser) too, and with a code from the machine's
terminal [the commands, the variables and the copied
files](docs/operations.md#change-the-commands-of-runs-from-the-browser) and [what agents are
given](docs/operations.md#change-what-agents-are-given-from-the-browser).

An agent can be given environment variables of its own (`environment` of its profile) and tool servers (MCP), which
`[[run.tool_servers]]` describes and `tool_servers` of the implementer's profile names. See [Give an agent variables and
tool servers](docs/operations.md#give-an-agent-variables-and-tool-servers).

### Name agents to choose from

A profile gives a run other agents than `[run]` names. Add up to 20 to `.git/yw/run.toml`, each under a name of your
choice (lowercase letters, digits, `-` and `_`, 40 characters at most):

```toml
[run.profiles.thorough]
reviewer = "codex"

[run.profiles.thorough.reviewer_profile]
reasoning_effort = "xhigh"
```

- A profile takes `implementer`, `reviewer`, `implementer_profile` and `reviewer_profile`, with the values they have
  under `[run]`. It needs one of them at least.
- A role the profile does not name keeps the agent `[run]` gives it, with that agent's settings.
- A role the profile names gets only what the profile says of it: the `model`, `reasoning_effort`, `timeout`,
  `environment` and `tool_servers` under `[run]` do not carry over.
- The checks, the limits and everything else stay those of `[run]`.

`yw run preflight` lists the profiles and says which of them no run can work with, and why. Choose one with
`yw run 12 --profile thorough`, or on the Kanban screen under *Which agents*. A run keeps its agents when it is resumed,
also when you changed or deleted the profile meanwhile. Two things have to stay in the file: the variables that
`environment` gave its agents, and the address and the headers of each tool server that is sent a header. When one of
them is gone or changed, the run does not go on until you
[put it back](docs/operations.md#a-run-that-already-began). A variable can have another value. You can also
[have another agent go on](#follow-stop-and-pick-up-runs) with the work of a run. What the agent before it was given has
to be in the file for that too.

### Give a run another order of steps

A run implements the whole item, has the checks judge it, and has it reviewed. A *pipeline* describes another order. To
read a plan before anything is changed, use `yw run 12 --pipeline plan-first`: it needs no file. Describe any other
order in a file of your own at `.git/yw/pipelines/<name>.toml`: first a test that has to fail, then the fix; an answer
in place of a pull request; or work without a review. Choose one with `yw run 12 --pipeline bug`, on the Kanban screen,
or have a label of the item, in yw or on its GitHub issue, choose it:

```toml
[[run.pipelines]]
label = "bug"
use = "bug"
```

`yw run pipelines` lists those of the checkout, and says which cannot be used and why. The required checks judge the
last work in every pipeline that has any. See
[Give runs an order of their own](docs/operations.md#give-runs-an-order-of-their-own).

### Start a run

In the checkout, as yourself:

```sh
yw doctor
yw run preflight
yw run 12
```

Replace `12` with the item number or its external key, for example `yw run gh:acme/widgets#42`.
An offline preflight reads local settings and available programs. It does not claim work. Check
the selected mode before starting. A checkout with a configured [pool](docs/operations.md#repositories-requiring-a-pool)
needs a prepared tree and a server that supports run claims. Each run borrows its own tree
and returns it after handoff or stop.

Example of a successful run with Codex

```text
Run r-3f9c0a1b2d4e of #12 started; yw run log r-3f9c0a1b2d4e shows what it does.
r-3f9c0a1b2d4e  #12  waits for you on acme/widgets#7  14 min, cost unknown, 0 fix rounds, 82587 tokens, reason "waiting_for_person", cleanup none_pending
```

`yw run` stays in the foreground until the run ends, up to its `time`. The wait for the checks on the pull request does
not count towards `time`; it has a limit of its own. `--area <area>` adds an area to the ones the item names. Repeat it
for several. `--base <branch>` has this one run start from another branch than `base` names, on the same remote, and
open its pull request into it: `yw run 12 --base release/2`. `--profile <name>` gives this one run the agents of a
[profile](#name-agents-to-choose-from), and `--pipeline <name>` the steps of a
[pipeline](#give-a-run-another-order-of-steps). Use `--related <item>` for each additional item you already hold that
the same pull request delivers. When the run goes on in a pull request that is open already, those claims get it once
the run published there. Set `refs = true` under `[run]` to include `Refs #N` for every linked issue in each generated
commit. This requires issue references in the target repository.

A run can also go on from an open pull request or from the work of another run: see [Begin a run from work that is there
already](docs/operations.md#begin-a-run-from-work-that-is-there-already).

A run without a pipeline of its own goes through these steps:

1. **Preparing.** yw borrows a prepared pool worktree or creates a standalone one at `<checkout>-runs/<run>`.
   It starts a branch from `base` named `<handle>/<item>-work`, or with your `branch_prefix` in place of the handle,
   adding a number if the name is taken locally or at the push destination. It claims the item with its areas and the branch. A branch yw's push check refuses (a protected branch, a
   frozen one) ends the run before anything is claimed.
2. **Implementing.** The implementer gets the item, the checks and the commands it may run, and yw commits its work. The
   item's title and text are given to it as data, since anyone who can write an issue can write them. Where the item
   leaves a choice open, the agent makes it and names it. Files attached to the item itself are copied beside the run's
   records, outside the tree; both agents may read them and are told that what they hold is data too. The copies go when
   the run ends. A file that cannot be fetched keeps the run from starting. What no reasonable choice settles, it asks you instead (see
   [When the agent asks](#when-the-agent-asks)).
3. **Checking.** Each check runs in the tree, in order. A failed check sends the work back for a fix round, with its
   output. With `[[run.views]]`, yw takes the pictures of the checked work then. It took those from before the work when
   the tree was ready.
4. **Reviewing.** A fresh agent reads the item, the diff, the checks' results and the pictures the implementer named,
   with tools that only read, and answers `approve` or `revise` with findings. `revise` sends the work back for a fix
   round.
5. **Publishing.** After a rebase, yw repeats checks and review. It pushes the approved commit and uses
   GitHub REST through `gh api` to open a pull request. The public text names the run, items, issues,
   checked commit, passing check count and verdict. Command output stays out of it, and so does agent text unless
   `describe` is on.
6. **Waiting for the checks on the pull request**, with `[run.ci]` only. A refusal goes back to the implementer as a
   fix round, and the fix goes into the same pull request.
7. **Waiting for you.** The claim is in review on the pull request. The branch stays.
   yw releases the pool hold or removes the standalone tree. When the base moves on and the pull request falls behind or
   conflicts, `yw run bring-in-base <run>` merges the base into it: see
   [Bring the base into the pull request](docs/operations.md#bring-the-base-into-the-pull-request).

The run fails and keeps its branch when its time is up, its budget is spent before an agent's work, the work is still
sent back when the fix rounds are spent, the reviewer changed the tree, or a step could not be done. It then opens no
pull request. One that is open already stays as it was last published, and waits for you. Check the last line and the log. When safe, yw saves unfinished work on the local branch before releasing
the pool hold or removing the standalone tree. If it cannot safely save or verify the changes, inspect the retained tree before starting again.

### When the agent asks

Codex and Claude Code can ask one to five questions about choices that would be hard to undo. A question can offer
up to four answers to choose from. When the questions with their answers are too long for one note, the last ones come
without theirs. The implementer leaves the tree unchanged and the run waits for your answer.

```text
r-3f9c0a1b2d4e  #12  waits for your answer to its question  2 min, $0.12
1. Is a refund of zero charged a fee?
   a) No fee
   b) The usual fee
Answer with yw run answer r-3f9c0a1b2d4e "<your answer>", or stop the run with yw run stop r-3f9c0a1b2d4e.
```

- **The item says so too.** The questions are a note on the item, and a hold that needs a person keeps it off
  everybody's ready list; `yw item <item>` and the board show both. The run keeps its claim and its tree. When the
  server did not take the note, the terminal asks you nothing yet and says that `yw run resume <run>` puts it there.
- **No limit counts** while the run waits, and a question costs no fix round.
- **Answer** in a checkout of the run's project, in your own words, whether the question offers answers or not; `-` reads
  the answer from standard input:

  ```sh
  yw run answer r-3f9c0a1b2d4e "No fee: skip refunds of zero."
  ```

  The answer is added to the item as a note and the hold is lifted. The run claims the item again and goes on in the
  agent's same session, with the questions and your answer, in the foreground as `yw run` does. When words of yours
  still wait that ask for a new session, for another agent or to go back to an earlier answer, it then does as they ask.
  The agent may ask again. Each independent reviewer receives all the questions and answers for this run. Keep secrets
  out of both.
- **Stop it** instead with `yw run stop <run>`: the hold is lifted. Check the item afterward to see whether a claim remains.

A run can also ask you to approve what its agent answered, when its [pipeline](#give-a-run-another-order-of-steps) has
such a step, as `plan-first` has. The answer is a note on the item. `yw run answer <run> Approve` agrees to it, and any
other words go to the agent as what to change. See
[Have the agent answer first](docs/operations.md#have-the-agent-answer-first). A pipeline of your own can also ask you
which way the run goes: see [Decide what follows yourself](docs/operations.md#decide-what-follows-yourself).

### Answer in the browser or Telegram

Start a run with `yw run --wait-for-answers <item>` to let the local process pick up replies.
Sign in to the same project as the run owner and open **Questions** at `/ui/questions`.
The count in the navigation shows unanswered turns. Open the linked item for context, then
answer the numbered questions together. Where a question offers answers, choose one or choose *In my own words, below*
and write yours. Keep secrets out of the reply. Questions and answers are recorded in the item's notes.

Choose **Enable browser alerts** to hear about new questions while that tab stays open.
Allow notifications when the browser asks. The alert omits the item and question text.
Use **Turn off browser alerts** to stop alerts in this tab. The list also works without alerts.

To get questions while the tab is closed, confirm your chat with `yw notify telegram` or
your address in *Settings* or with `yw notify email you@example.com`. Under **Question alerts**, select each
channel you want and save it. Each provider receives the item number, up to 500 characters
of your question and a link to the full card. Only configured channels are available.

In the private Telegram chat, use **Reply** on the bot's question. A separate message
will not reach the agent. You can also follow the link in Telegram or email and answer
on the card. Email replies do not reach the agent.

**Answer saved** means the server has your reply. The original machine must pick it up before
the agent continues. If the waiting process exited, run `yw run watch <run>` in that project's
checkout on the same machine, or leave [`yw run listen`](#start-stop-and-resume-runs-from-the-browser) running there:
it picks up the replies to every run of the project on that machine. The first saved reply stands for that turn. A later
question gets its own answer. You can still answer directly in the terminal.

### Follow, stop and pick up runs

In a checkout of the run's project:

```sh
yw run status                                   # one line per run of this project on this machine; settles merged and closed pull requests
yw run log r-3f9c0a1b2d4e                       # why and what it changed, what it did, what its programs printed, its turns
yw run log r-3f9c0a1b2d4e --output 4            # all that one of them printed, by its number in that list
yw run tree r-3f9c0a1b2d4e                      # where its work can be looked at; --close removes what was opened
yw run stop r-3f9c0a1b2d4e                      # end its agent or check; a run without a pull request ends for good
yw run resume r-3f9c0a1b2d4e                    # go on with a run that waits, is held up or was interrupted
yw run answer r-3f9c0a1b2d4e "No fee."          # answer what its agent asked, and go on
yw run tell r-3f9c0a1b2d4e "Keep the button."   # tell its agent something while it works, from any machine of yours
yw run tell r-3f9c0a1b2d4e --instead "Keep it." # say this in place of what it has not heard yet; --take-back takes that back
yw run tell r-3f9c0a1b2d4e "Like this." --picture cart.png   # show it a picture with the words
yw run tell r-3f9c0a1b2d4e "Try it without a cache." --new-session   # have the agent begin a new session with the words
yw run tell r-3f9c0a1b2d4e "Look at it again." --profile fast        # have the agent of the profile fast go on
yw run tell r-3f9c0a1b2d4e "Round down." --back-to 2 --files         # go back to turn 2 of its agent, with its files
yw run tell r-3f9c0a1b2d4e --review             # have a reviewer look at the pull request that waits for you
yw run reconcile r-3f9c0a1b2d4e                 # check configured issue label evidence
```

- **Before stopping**, save edits yourself if the worktree is still being assigned. A rescue commit
  requires an assignment in the journal. Stopping releases only a claim the run can prove it acquired.
  If the run renewed an existing claim or lacks proof, check the remaining claim with `yw item <key>`.
- **Telling the agent something.** The agent hears `yw run tell` between two pieces of its work: before the next agent,
  the checks, the review or the pull request, and while the run waits for the checks of its pull request. A round of its
  own does what you say, on the same pull request and, unless you ask for another, in the same session. It is not one of
  the fix rounds. Your words come before the item where the two differ, and the reviewer reads them too. One thing waits
  at a time: until the run hears it, `--instead` replaces it and `--take-back` takes it back. A run that waits for your
  answer hears nothing else until you give it. An agent that works in a run cannot use `yw run tell`: what a run is told
  comes from you.
- **Showing the agent a picture.** `--picture <file>` sends a picture with your words, and can be given up to 10 times.
  yw takes PNG, JPEG, GIF and WebP pictures of up to 10 MB each, and tells them by what the file holds, not by its name.
  With `--instead`, the pictures of the words you replace stay unless you name others with `--picture`. A run takes up to
  50 pictures from you in all. It copies them to its machine before it hears your words, and until then the words wait
  and can still be changed. When `yw run resume` cannot get the copies, it starts no agent, and your words go on
  waiting:
  - `run_word_pictures_unread`: the server did not give a picture. Try again.
  - `run_word_pictures_unwritable`: the copies could not be kept on the machine. The message says why. Settle that, then
    try again.

  When the server does not have a picture any more, the agent hears your words and is told which picture is missing.
- **Beginning a new session.** With `--new-session` the agent begins anew when it hears your words. Use it when the talk
  has grown long or went the wrong way. The agent does not get the talk so far. It is told the item, what you said and
  answered, the plan you approved, which files the run changed, and what the agent before it last said of the change.
  The limits of the run stay the same, and what the run took before still counts. A run can have 100 sessions.
- **Having another agent go on.** `--profile <name>` gives the work to the agent of a
  [profile](#name-agents-to-choose-from) on the run's machine, and `--usual-agent` gives it to the agent of `[run]`
  there. That agent keeps the work, also after `yw run resume`, until you choose another or have the run go back to a
  turn of another agent. An agent in another program always begins a new session. An agent in the same program, such as
  one with another model, goes on in the session there is, unless you add `--new-session`. Only the agent that does the
  work changes. The reviewer, the checks and the limits stay as they are, so a profile that names only a reviewer gives
  the work to the agent of `[run]`. With `--review` the work stays with its agent, and the profile says whose reviewer
  looks at it.
- **Going back to an earlier answer.** When the agent took a wrong way, have it go on from an answer it gave before
  that. List its turns, then say what to do instead and name the turn:

  ```sh
  yw run log r-3f9c0a1b2d4e
  yw run tell r-3f9c0a1b2d4e "Round down instead." --back-to 2 --files
  ```

  A turn is the work of the agent up to an answer that ends it. `yw run log <run>` lists the last 50 turns, numbered
  over all sessions of the run, and `--back-to <turn>` names one of them:

  ```text
  Its turns; yw run tell r-3f9c0a1b2d4e "<words>" --back-to <turn> [--files] goes back to one:
    1  session 1, 2026-03-01 10:00 UTC: Added the rounding.
    2  session 1, 2026-03-01 10:20 UTC: Added its tests.
    3  session 1, 2026-03-01 11:00 UTC: Rounded each line up.
  ```

  - **What the agent remembers.** The agent of that turn goes on, with the model and the effort it had then. It knows
    the talk up to that answer and no later answer. When nothing came after that turn in its session, the agent goes on
    there. Otherwise, also when later work in that session was cut short or ended with a question, it begins a new
    session, and is told the item, what was said and answered up to that turn, the plan you approved by then, what it
    answered in that turn, and which files the run changed.
  - **What happens to the files.** Without `--files` they stay as they are, and the agent is told when they were
    changed since. The reviewer then still reads what you said for the work in them. With `--files` they become again
    what they were after that turn. Files that git does not hold stay as they are. When `yw run log` says of a turn that
    `its files cannot come back`, go back to it without `--files`.
  - **What is done again.** The checks and the review. An approval that you gave after that turn is asked for again. The
    pull request, the reviewer, the fix rounds and what the run took stay as they are.
  - **What you said last.** Words that the agent heard and has not worked on are dropped, and going back again does not
    restore them. Say them again when they still hold.
  - **Undoing it.** `yw run log <run>` also numbers the returns. `--back-before <return>`, with `--files` or without,
    goes back to where the run was before that one. Nothing is deleted: all the work from before stays in the history of
    the run's branch.

  `--back-to` and `--back-before` need words. They do not go with `--new-session`, `--profile`, `--usual-agent`,
  `--review` or `--as-now`. How the files come back, and what can be in the way, is told under [Have a run go back to an
  earlier turn](docs/operations.md#have-a-run-go-back-to-an-earlier-turn).
- **When the run does that.** It happens when the run hears your words: between two pieces of its work or, once the pull
  request waits for you, on `yw run resume <run>`. When the run's machine cannot do what you ask, your words wait and
  the run goes on with its own work. See
  [When what you ask of a run has to wait](docs/operations.md#when-what-you-ask-of-a-run-has-to-wait).
- **Changing what you asked for.** `--instead` keeps what you asked for with the words it replaces: the new session, the
  agent, the return or the review. Add `--new-session`, `--profile`, `--usual-agent`, `--back-to`, `--back-before` or
  `--review`, and only what you name there is asked for. Add `--as-now`, and your words go to the same agent in the same
  session.
- **More work on an open pull request.** When the pull request waits for you, tell the run what to change, then have it go
  on: `yw run resume <run>`. The run checks its branch out again and works on the same pull request, in the same session
  unless you ask for another. You can also only ask something: the agent answers, and the pull request stays as it is.
  When the work is cut short, the
  pull request keeps what was last published. The commits made since stay on the run's branch on your machine. When the
  run was at something you told it, `yw run resume` has it go on with that. Otherwise, and when its fix rounds were used
  up, the run goes on from those commits the next time you tell it something, and publishes them with the next change its
  agent makes. Those commits may conflict with what the pull request got on the forge meanwhile. The agent then settles
  that first, with what you said in mind, and the result is checked, reviewed and published, also when you only asked
  something.
- **Asking for a review.** While the pull request waits for you, `yw run tell <run> --review` asks a reviewer to look at
  the work, and `yw run resume <run>` has the reviewer begin. Words say what to look at first. They go to the reviewer
  and not to the agent:

  ```sh
  yw run tell r-3f9c0a1b2d4e "Are the totals rounded only once?" --review --profile careful
  yw run resume r-3f9c0a1b2d4e
  ```

  - **Who looks.** The run's own reviewer. When the [pipeline](#give-a-run-another-order-of-steps) of the run has no
    review, it is the reviewer of `[run]` on the run's machine. `--profile <name>` asks the reviewer of a
    [profile](#name-agents-to-choose-from) there instead, and `--usual-agent` the reviewer of `[run]`, both for this one
    review.
  - **What they look at.** The run's branch as it stands on its machine, also commits that the pull request does not
    show yet.
  - **What comes of it.** `yw run resume` prints what the reviewer found, and the run's page [shows
    it](#start-stop-and-resume-runs-from-the-browser). Only you can read it. Nothing is changed, committed, pushed or
    posted, and no check runs. The pull request waits for you as before, and the run keeps its place in its pipeline,
    its fix rounds and what it left unfinished. The agent does not hear of the review: tell it yourself what to change.
  - **What waits meanwhile.** What the agent heard and has not done waits until the review is over and you have the run
    go on once more. While something you said waits to be heard, `--review` is refused: have the run go on with that
    first, take it back, or put the review in its place with `--instead --review`.
  - **Ending it.** `yw run stop <run>` ends only the review.

  The review counts towards the time and the budget of the run. See [Have a reviewer look at an open pull
  request](docs/operations.md#have-a-reviewer-look-at-an-open-pull-request).
- **When it cannot work on.** `yw run resume` refuses in these cases, for a review too, and says which one it is:
  - Somebody else pushed to the branch.
  - The branch on your machine holds commits the run did not make.
  - The pull request goes into another base on GitHub than before.
  - The time or the budget of the run is spent.

  What to do about each is told under [When a start or a change is
  refused](docs/operations.md#when-a-start-or-a-change-is-refused).

  What the run has not heard yet waits until you take it back. What it had begun on stays with the run, and cannot be
  taken back. The run still does what it owes the pull request, such as the comment after its checks.
- **What its programs printed.** `yw run log <run>` has a numbered list: each agent, each check and each command
  of `[[run.prepare]]`, `[[run.checks]]`, `[[run.views]]`, `[[run.before_push]]` and `[[run.clean_up]]` that was
  started, with its stage, its round, how it ended and its size. `yw run log <run> --output <number>` prints one of them
  as the program printed it. Each start has an output of its own, so a check that failed in the first round can still be
  read after the third. The outputs stay on the machine that runs the work. `yw run status` and `yw run listen` delete
  those of a run that is over 30 days after its last program ended. The steps stay, and so does the list, which then
  says `deleted`. A run started by an earlier version of yw has no list.
- **Looking at the work.** `yw run tree <run>` prints the path of the worktree the run works in. When the run has none
  now, as while its pull request waits for you, it opens one for you at `<checkout>-runs/<run>-open`, at the last commit
  of the run's branch and on no branch itself, copies the files of `copy` into it and runs the commands of
  `[[run.prepare]]` there. The run goes on with
  its branch as ever. When a command fails, the worktree stays, and the next `yw run tree <run>` prepares it again. It
  is not moved when the run commits again: close it and open it anew.
- **Removing that worktree.** `yw run tree <run> --close` removes it, and names what it could not delete. It stays when
  it holds changes, or commits that no branch or tag has: commit them to a branch or undo them, and close it again.
  Before it goes, the commands of [`[[run.clean_up]]`](docs/operations.md#a-tree-that-was-opened-for-you) run in it.
  Files that git ignores do not count and go with it. In a submodule, a commit counts when its remote does not have it.
  Once the run is over, `yw run listen` removes the worktree by itself under the same rule. No worktree is opened for a
  run that is over; its work is in its branch.
- **Deleting the work of a run.** Once a run is over, you can delete its branch, its worktrees and its outputs from the
  machine: see [Delete the work of a run](docs/operations.md#delete-the-work-of-a-run).
- **Checking a merge.** `yw run status` reads each waiting run's pull request. The project’s delivery rules determine
  which merges count. Closing a PR without delivery can return its claim to work. A project that requires
  separate QA evidence still needs that evidence before its tracker closes an issue.
- **Ctrl-C, `SIGTERM` or `SIGHUP`** to `yw run` stop the run as `yw run stop` does. `yw run` ends once its agent or
  check has ended: an agent that does not end within 10 seconds of being asked is killed with every process it started.
  Another signal meanwhile changes nothing. While `yw run --wait-for-answers` or `yw run watch` waits for your answer,
  the signal ends only the waiting: the run stays as it is, and `yw run watch <run>` waits for the answer again.
- **After a crash**, `yw run resume <run>` uses the journal to match the remote branch, base and checked commit.
  When GitHub may have received a create request, yw looks for the result across open and closed pull requests.
  An uncertain result stays pending. Check GitHub before taking any manual action.
- **When a server update is pending**, inspect the item and `yw run log <run>`. Restore access and
  use `yw run resume <run>` to reconcile the saved work. A lost response may mean the server already
  applied the change. See [recovering a run](docs/operations.md#recover-a-run).
- One process drives a run at a time. A second `yw run resume` of a run at work is refused with
  `Run <run> is at work in process <pid>; yw run stop <run> stops it.`

A run's journal is under the state directory (see [Configuring a client](#configuring-a-client)), in `runs/`. While a
run is at work, `yw` tells the server its state, whether the machine holds it up, its round, how many checks passed, why
it stopped, what it took, of each session which agent works in it and how large it is, and its last turns and returns.
The team sees the first four on the Kanban screen, and you alone see the rest. Once the pull request is open, the server
also hears why the change is made, what it brings and which checks passed, and gets the pictures of the views the change
shows. The team sees that with `describe = true`, and otherwise you alone do. The run never waits for the server to hear
this: the server hears the latest state once it answers again. A run in a pool worktree still stops after 30 minutes
without the server (see [Recover a run](docs/operations.md#recover-a-run)). A run that ends waits up to 10 seconds for
the server, and up to 60 while pictures are on their way. The next `yw run status` in the project sends what it has not
heard.

`yw` also sends the server what the run did, step by step: what its agents and their helpers said, the commands they ran
and what those printed, the beginning of each file they read, what their searches and other tools answered, the lines
they changed, and what the checks answered. You read it in the browser: on the Kanban screen, open the item and choose
*What the agent does* beside the run (*What the agent did* when no agent is at work). Nobody else sees the steps in yw,
not even an admin of the project. The server keeps the first 20,000 steps of a run or 32 MiB of them, at most 16 KiB of
each text, until 30 days after its pull request was merged or closed, or the run failed or was stopped. When the server
never hears of that, they go 90 days after the run's last report. The run's directory on your machine keeps them too.

After each commit of the run, `yw` sends what its branch changes against the commit the work started from: the files,
their lines, and how many lines are new and gone. The team sees the counts on the card. You alone see the lines, under
*Changes* beside the steps. The server keeps the latest of these until the steps go. The lines of one file are kept up to
256 KiB, and those of all files together up to about 900 KiB. On a slow connection fewer of them are sent. Where they are
left out, the page says so and keeps the counts.

The whole of what a program printed never goes to the server by itself. While you look at *Output* on the page of a run,
the server asks your machine for it, passes it on to you and forgets it within two minutes
(see [Start, stop and resume runs from the browser](#start-stop-and-resume-runs-from-the-browser)).

### Start, stop and resume runs from the browser

Let a machine of yours listen, then ask for runs on the Kanban screen. In the checkout the runs are to start from, as
yourself:

```sh
yw run preflight
yw run listen
```

```text
Listening on alice-mac for widgets, as alice. Start, stop and resume runs from the board; press Ctrl-C to stop listening.
#12: run r-3f9c0a1b2d4e started.
```

`yw run listen` stays in the foreground and prints a line for each thing it was asked to do. It begins when a run could
start here with the agents of `[run]` or of any profile, and otherwise says why none can. Without a `run.toml` it begins
only with `--commands-from-browser`, to have one [made in the
browser](docs/operations.md#take-the-commands-of-the-project-in-the-browser). A run it starts is the one `yw run 12`
starts: the same `run.toml`, checks, limits and rules, on the same machine, as you.

- **Start.** On the Kanban screen open a card and choose *Claim it…*, then *My agents*. With several machines or
  checkouts that listen, choose one. The form shows the description your agents will work by. *Start from* offers the
  base branch, an open pull request, or [the work of another
  run](docs/operations.md#begin-a-run-from-work-that-is-there-already). Under *More about its pull request*, *Base
  branch* takes another branch than the machine's `run.toml` names; leave it empty for that one. *Which agents* offers
  the [profiles](#name-agents-to-choose-from) of that machine, each with its programs, models and reasoning effort. One
  that no run can work with is out of reach and says why. *Which pipeline* offers the [orders of
  steps](#give-a-run-another-order-of-steps) of that machine, by name and title. The run takes the areas the item names
  and those you add. It starts only on an item that nobody holds. An item that you hold yourself, in review with an open
  pull request, takes a run that goes on in this pull request: choose *Have agents work on it…* beside it in the item's
  window. The item must also still say what you read: when somebody changed the title, the description, the areas or the
  item's own files since, the run does not start. Read the item again and ask again.
- **Start another like it** with *Start another like it…* in the menu of a run of yours that is over. The form opens
  with the machine, the agents, the pipeline and the place that run began from.
- **A machine that cannot open pull requests**, without `gh` or with `gh` signed out, is offered only for a run that
  [ends with an answer](docs/operations.md#end-a-run-with-an-answer), when it has a pipeline for that. Any other run
  would do its work and end without a pull request. The form names the command to run there, and offers the machine for
  every run within seconds of it. The listener prints the same.
- **Bring the base in** with *Bring the base in…*, for a run whose pull request waits for you. *Branches* in the window of
  the item says how many commits each branch is behind its base. The button stands at the branch of the run when its base
  got something new, and under *Branches* while nobody measured that. It does what `yw run bring-in-base` does.
- **Settle a run and its pull request that went apart** at the branch of the run: publish the work it left, change the
  base, go on from commits that others pushed, or [see which files
  conflict](docs/operations.md#see-which-files-conflict). See [Settle a run and its pull request that went
  apart](docs/operations.md#settle-a-run-and-its-pull-request-that-went-apart).
- **Delete the work of a run that is over** with *Delete its work…* in its menu. See [Delete the work of a
  run](docs/operations.md#delete-the-work-of-a-run).
- **Stop** with *Stop the run…*. It does what `yw run stop` does. It is not offered while the run opens its pull request.
- **Change how runs work there** in *Settings*, under *My machines*: the agents, the profiles, the pipeline, the base
  branch, the names of branches and how pull requests look. See
  [Change how runs work from the browser](docs/operations.md#change-how-runs-work-from-the-browser).
- **Change the commands that runs execute there** with *Commands…*, in the same place. The machine offers it when you
  start `yw run listen --commands-from-browser`, and asks for the code that its terminal then shows: see [Change the
  commands of runs from the browser](docs/operations.md#change-the-commands-of-runs-from-the-browser). *Worktrees…*
  beside it does the same for the [pool of worktrees](docs/operations.md#change-the-worktree-pool-from-the-browser), and
  *Agent tools…* for the [variables and tool servers of
  agents](docs/operations.md#change-what-agents-are-given-from-the-browser).
- **See and change the pipelines there** with *Pipelines…*, in the same place and with the same code: as a graph, step
  by step or as the text of the file. See [Change pipelines from the
  browser](docs/operations.md#change-pipelines-from-the-browser).
- **Have yw find the commands in the project** with *Look at the project…*, in the same place and with the same code. It
  proposes [what `yw init` proposes](docs/operations.md#take-the-commands-of-the-project-in-the-browser), and makes the
  first run settings of a checkout that has none. It starts no extension and runs no check.
- **Check the machine** with *Check this machine…*, in the same place and with the same code. It shows what `yw doctor`
  and `yw run preflight` find there, and whether the programs of its agents can be kept apart from your own setup:
  first what stops its runs, then what only a run shows.
- **Have it listen no more** with *Stop listening…*, in the same place. It shows what goes on and what waits before the
  machine stops, and does what Ctrl-C does in its terminal. Only the machine starts the listening again. [A
  service](docs/operations.md#keep-a-machine-listening-with-a-service) can do that when you sign in to the computer.
- **Resume** with *Have it go on…*, for a run its machine holds up and for one that nothing works on, as after a restart
  of the machine. It does what `yw run resume` does.
- **What a run took** stands above its steps: the time of its work, the cost, the tokens and the fix rounds, each with its
  limit where it has one. A cost or a number of tokens reads *at least* when a program did not report all of it, and
  *unknown* when none reported any. Only you see it. It is brought up to date when the run comes to its next stage: what
  an agent takes is added when it is done.
- **How full the agent's session is** stands beside it as *Context*: `41% of 1M tokens` is what the implementer read for
  its last message, of what its model can hold. The reviewer and the helpers work in sessions of their own, which do not
  count. The program tells the size at the end of a piece of work, so there is none during the first one. *shortened
  once* after it means that the program shortened the session by itself to make room. *not told by its program* stands
  there for Codex, which does not say how large its session is. Only you see this too. From 80% on, and once the session
  was shortened, the page offers *Start a new session* while you can write to the agent: it asks for one with the words
  you write next.
- **The sessions of a run** are listed above its steps once there are two. Choose one to read its steps alone and its
  size under *Context*, or *All*. A session has an [address](docs/api.md#the-web-pages) of its own, which you can keep.
  *Name this session…* gives it a name of up to 80 characters that only you see, and an empty name brings *Session 2*
  back. The agent hears you in the session it is in: while you read another one, a link leads you there. *Changes* and
  *Output* are always those of the whole run.
- **What a review came to** is one entry of the steps, *Review*: *Approved* or *Asked for changes*, and each finding
  under its file and line. The name of the file leads to what the run changed in it. A long review keeps its first
  findings, and says how many more there were. One that you asked for is headed *Review you asked for*. It says when it
  covers work that the pull request does not show yet. When it ended without a decision, it says why in short and
  offers *Ask again…*; `yw run status` says more.
- **Send findings to the agent.** While the pull request waits for you, each finding has a box. Tick those that the
  agent is to act on and press *Send to the agent…*. They are put under what you typed, each with its file and line, and
  you can change them there. The agent gets them once you send the form and have the run go on. While a request for a
  review waits, neither findings nor remarks can be sent.
- **Ask for a review** with *Ask for a review…* in the form under the steps, while the pull request waits for you.
  Choose *Who looks* and change the text under *What to look at*; when you empty it, the whole pull request is looked
  at. *As the machine is set* is the reviewer of `[run]` there, also for a run that has another. *Ask for it* has the
  run go on at once, so the run's machine has to listen. When your request arrived and the run did not go on, the form
  stays open, and *Have it go on* sends only that. While the agent works or your words wait, a line there says when you
  can ask. A request that waits can be taken back but not changed. When the review is over, the run begins to wait for
  you anew: it is *New* in *Runs*, and *Alerts*, when it is on, calls you. The rest is as for
  [`yw run tell --review`](#follow-stop-and-pick-up-runs).
- **An action marked *Not allowed*** was refused to the agent, which went on without it. See
  [What an agent of a run may do](#what-an-agent-of-a-run-may-do).
- **Tell the agent something** under its steps, in *What the agent does*; `Ctrl` or `⌘` with `Enter` sends it, or
  `Enter` alone once you choose so in *Settings*. This works for a run in a terminal too, with nothing listening.
  *Change it* and *Take it back* work until the run asks for your words. From then on they are among the steps. What you
  typed and did not send stays in sight. When the pull request waits for you, *Have it go on…* gives the agent your
  words. For this the run's machine has to listen. Once you complete or release the item, such an agent hears nothing
  more, and *Put it away* removes what still waits for it.
- **Choose who hears your words** with the button under the field. It says what you have chosen: *Same agent, same
  session*. It opens *In a new session* and *Which agent goes on*, which ask for the same as `--new-session`,
  `--profile` and `--usual-agent` of [`yw run tell`](#follow-stop-and-pick-up-runs). Other agents are offered while the
  run's machine listens. The button is there once an agent of the run began its work, when the yw that runs it can do
  this. When the machine cannot do what you ask, your words wait and the page says why: *Change it* or *Take it back*.
- **Go back to an earlier answer** with *Go on from here…*. The button stands in the steps under each answer that the
  run can go back to. The last answer has none while the run goes on from it. Write *What to do instead*, tick *Bring
  the files back too* when you want them as they were then, and press *Go back*. This does what
  [`yw run tell --back-to`](#follow-stop-and-pick-up-runs) does. When the pull request waits for you, the run goes back
  at once, so its machine has to listen. A run at work goes back once it is done with what it does at that moment.
  - The steps that the agent goes on without stay in their place under a mark: *Set aside: the agent goes on without
    this*. When their work stays in the files, or only their work is gone, the mark says that.
  - *Go to where it was before*, at the entry *You went back to an earlier answer*, undoes a return.
  - While your words wait, they say where the run goes back to. *Change it* changes only the words. For another place,
    take them back and choose anew.
  - *Go on from here…* is not there while other words wait, while the agent waits for your answer, or when the yw that
    runs the work cannot go back.
- **Type `/`** at the very beginning of the field for the agent to see what you can do with the run. `/new` and `/agent`
  open the choices of *Choose who hears your words*, at the new session or at the agents, and choose nothing by
  themselves. `/back` lists the last places that the run can go back to, and `/review` opens the form of *Ask for a
  review…*. The list holds only what can be done at that moment, and there is none when nothing can. More letters narrow
  it, `Enter` takes an action, and `Escape` puts the list away. The rest of your words stays in the field. An action
  happens only when you take it from the list. What you send with the sign still in it goes to the agent as words:
  `/usr/bin is missing`, and `/new fix the tests` too. The commands of the agent's own program, such as `/compact`, are
  not in the list: your words reach the agent as text inside a message that yw writes, not as a command to its program.
- **Show the agent a picture** with your words: paste it, drop it on the field, or press *Add a picture*. What a picture can be
  is the same as for [`yw run tell`](#follow-stop-and-pick-up-runs). Pictures do not go without words. *Change it* also
  adds pictures to what waits and takes them away. Pictures you chose and did not send are gone after a reload, and the
  page then says how many there were. When the yw that runs the work is too old to take pictures, your words wait, and
  the page names the command that updates it.
- **Remark on a line** it changed, under *Changes*: press the number of the line. From the keyboard, `Tab` goes from file
  to file, the up and down arrows from line to line, and `Enter` opens the remark. *Send to the agent* sends all your
  remarks as one message, each with its file, line and words; when something waits for the agent already, they are added
  to it, and the pictures that go with it stay. Remarks you did not send stay in that browser tab until you sign out
  there, through a reload too, and stay with their line when the run commits again.
- **Remark on the story of the change**, which stands above the runs in the window of the item. Press the button beside
  *Why*, beside a point of *What changed* or beside a picture; a picture shown large has *Remark…*. These remarks go to
  the agent in one message with those on lines. Each one names the point with its words, or the picture, and the commit
  it is about. When the agent tells a point in other words before you send your remark, the remark stays under the story
  with the words it was written on.
- **What reviewers say on GitHub** at the lines of the pull request stands at the same lines under *Changes*, for a
  repository the project's `tracker` table names. It is read from GitHub each time you open *Changes*, and when you press
  *Read again*. *Add to the remarks* adds a conversation to your remark on that line, where you can change it. When the
  line is not in sight any more, the agent is told that the reviewer saw it in an earlier commit. The agent hears only what
  you send. Your remarks are not posted on GitHub.
- **Read all a program printed** under *Output*: the agents, the checks and the commands around them, by round. What
  works now is shown first, then what failed in the last round, from its end. New lines come by themselves, and the text
  stays where you read. *Find in the output* finds words: it begins at the last place, `Enter` goes to the one before
  and `Shift+Enter` to the next. It looks only through what was read, and *Earlier output* reads more. A check in the
  steps leads there with *All it printed*. While you follow the end of a long output, the page keeps the last 4 MiB of
  it. What you read above the end stays until you go back to the end. The list has the last 200 outputs; the page names
  `yw run log <run>`, which tells them all, when the run's machine does not listen.
- **Open the work in your editor** with *Files on* and the name of the machine. It shows the path of the worktree the
  run works in, or opens one for you as `yw run tree` does (*Open the work here*). Choose your editor once in
  *Settings*: VS Code, Cursor, Windsurf, Zed, PhpStorm, IntelliJ IDEA, or another one that you describe by the address
  it opens a file with, like `myeditor://open?file={path}&line={line}`. *Open in* and its name then opens the worktree,
  and under *Changes* a single file at its first changed line, unless the worktree opened for you is at another commit
  than the changes on the page. *Remove it* removes the worktree, once its commands have ended when they still run. When
  it holds changes, the page says so and does not offer that.
- **Open the work on another computer.** The link opens the path on the computer your browser is on. When the run's
  machine is another one, press *Where it is…* at that machine in *Settings*, and give the name you reach it by over
  SSH, like `alice@build.example.com`. VS Code, Cursor and Zed then open the worktree and the files there; with a port
  in the name only Zed does, so give the computer a name in `~/.ssh/config` for the others. For any other editor the
  page shows the `ssh` command beside the path. Your browser keeps that name, once for all checkouts of the machine.
- **Questions.** Answers you give on **Questions** are picked up without `--wait-for-answers`. A question a run could not
  put on its item, as when the server was away, is put there by the listener. The listener also tells the server how a run
  ended when the server could not be told at that moment.
- **How many at once.** `--at-once <1 to 16>` (3 when not given) limits the project's runs at work on the machine, those
  started in a terminal included. Runs of another project are not counted: a listener in a checkout of that project has a
  limit of its own. A run beyond the limit waits for its turn, and the card says so. A stop never waits.
- **When a request cannot be carried out**, the card says so and the window of the item gives the reason. *Take it back*
  removes a request the machine has not taken. A machine has 12 hours to take a request. When it took one and says
  nothing for 10 minutes, the card says that too: look at that machine before you ask again, because the run may have
  begun.
- **Ending it.** Ctrl-C, `SIGTERM` or `SIGHUP` ends the listening and no run. The last line names the runs that go on.
  Closing the browser ends neither.

One checkout has one listener. Only you see your machines and your requests, and only you can ask them for anything.
Whoever has your yw token can sign in as you and ask them too, for all but the commands of `run.toml`, what it gives
agents, the pool of worktrees and a look at the project: see [Who can start a run on your
machine](docs/operations.md#who-can-start-a-run-on-your-machine).

### Read the results in a script

Use `yw --json run preflight` for local findings, `yw --json run status` for summaries and `yw --json run log <run>` for
the story of the change (`story`), events and stage results. Unknown costs and missing model reports appear as `null`.
Status can update claims. Use the log to inspect one run without settling it. `yw run` exits 0 once the run has ended,
whatever the end: its last line says how. It exits 2 when the run cannot start (no checkout, no `run.toml`, an invalid
one, no agent program it may start), 1 when the run is at work in another process or `yw run answer` names a run that
asks nothing, and 3 when the server cannot be reached. `yw run listen` exits 0 when a signal or *Stop listening…* ended
it, 1 when the checkout listens already, 2 when no run could start in the checkout, your token was revoked or
`--commands-from-browser` has no terminal to show its code in, and 3 when the server is too old for it or cannot be
reached as it starts. With `--commands-from-browser` it also begins where only `run.toml` is missing, since the browser
can make that. Once it listens, it waits out a server that does not answer.

A summary, which is also the `run` of the log, tells of the last review that you asked for in `review_on_request`.
`ended` is `approve`, `revise`, `stopped` or what kept the reviewer from a decision, such as `time_limit` or
`agent_failed`. After a decision, `findings` is the number of findings. `review_on_request` is left out when there was
no such review, while one is under way and once the work changed.

### What an agent of a run may do

- **Codex** uses a private home, its own ChatGPT sign-in and only the approved yw hooks. Its implementer
  uses `workspace-write` and each reviewer uses `read-only`. The host gets a fixed system path, user identity,
  yw state and configuration locations and the run ID. It does not inherit your personal MCP servers or
  the extra variables for checks, and takes neither `environment` nor `tool_servers`: a run whose profile gives it one
  of them does not start. Sandbox write restrictions still allow reading files outside the tree.
- **Claude Code** runs with your own Claude Code settings, which hold yw's plugin, and with
  `--permission-mode acceptEdits` and `--permission-prompts none`: it edits files, runs the checks' commands, those of
  `commands` and whatever your own permission settings allow, and does nothing that would ask a person. It starts none
  of your own MCP servers (`--strict-mcp-config`), only those that `tool_servers` of its profile names, and calls their
  tools without a question. `git push` and `gh` are refused to the agent whatever your settings allow, but not to a
  [tool server](docs/operations.md#what-a-tool-server-can-do). A reviewer gets only `Read`, `Grep` and `Glob`. Outside
  the tree both roles may read the copies of the item's files and of the pictures you sent with your words, and the
  [pictures of the views](docs/operations.md#show-what-a-change-looks-like) that the work named. They may read nothing
  else there, unless your own Claude Code settings allow it.
- **An action that is *Not allowed*.** yw starts the agents so that they never ask you for a permission. The program
  refuses what is not allowed, tells the agent, and the agent goes on without it. You cannot allow one action while the
  agent works. Under the action the page says what you can do:
  - *Add the command in “Commands…”*: the command is not among those the agent may run. Add it only when you would let
    every later run execute it, and only once the run is over: one that is at work while its commands change
    [ends without a pull request](docs/operations.md#follow-the-checks-on-the-pull-request). Add it
    [in the browser](docs/operations.md#change-the-commands-of-runs-from-the-browser), or to `commands` in `run.toml`.
  - *No setting allows this*: a `git push` or a `gh` command. The run pushes and opens the pull request itself.
  - Nothing: the program did not say what refused it. It can be a rule of your own settings, or a hook.

  Codex does not mark such actions: a command that its sandbox stopped looks like any other command that failed.
- **Environment.** Claude Code and the checks get only `HOME`, `PATH`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `TERM`,
  `LANG`, `LC_ALL`, `LC_CTYPE`, the `XDG_*_HOME` directories and `XDG_RUNTIME_DIR`, `YW_CONFIG_DIR`, `YW_STATE_DIR`,
  and the ones `variables` names. Claude Code also gets `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_OAUTH_TOKEN`,
  `ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL` and `ANTHROPIC_MODEL`, and the `environment` of its profile; the checks do
  not. No GitHub token comes through the environment, and git started with it finds no credential helper and no SSH
  command. These are variables, and `HOME` is yours: code that an allowed command runs can set them aside and reach the
  credentials stored there.
- **The hooks must run.** yw's hooks guard the agent as they guard a session of yours. yw starts the agent with
  `YW_RUN=<run>`, and a hook that runs leaves a sign for the run. When the
  implementer said it was done and none of yw's hooks ran, the run fails and says how to give the program yw's hooks:
  an agent without them is kept out of nobody's areas.
- **The repository's own git hooks do not run** when yw commits, merges or checks out in a run's tree: they can be files of
  the tree, which an agent may have written. Your checks judge the work instead. Only a push runs hooks, and only those in
  the `hooks` folder of the repository's own git directory.

**Known limits.** An allowed command runs as you, on your machine, with your files and network; a run has no container
of its own. A check, a command in `run.toml` or one your Claude Code settings allow can do whatever you can, pushing
included. The item's text is marked as data, yet an issue
written to mislead can still steer the agent's edits: the checks, the review and the person who merges are what stand
in the way, so read a run's pull request as you would a stranger's.

## Agent hosts

Every agent host reaches yw through MCP (`yw mcp`, the same for all of them) and through its hooks, which call
`yw hook <host> <event>`. The guard behind the hooks is one for every host; each host has a small adapter between its
hook format and the guard's. [docs/hosts.md](docs/hosts.md) has the neutral protocol, the capabilities and how to add
a host.

| Host | Status | What its guard sees |
|---|---|---|
| Claude Code | supported, through the `yw` plugin | session start, each file edit before it is written, each `Bash` command before it runs, every tool after it ran, each prompt; edits another member holds and commands that need a slot another member holds are refused, a message a teammate wrote to you (at any importance) or a slot offered to you arrives between tool calls (or, when it is raised and the session opted in, wakes a session that waits for you), and subagents are told apart; the worktree a session or subagent asks for is lent from the machine's [pool](#worktree-pools) and let go of when it ends |
| Codex CLI | supported, through [its hook configuration and MCP](#codex) | session start, each patch before it is applied, each `Bash` command before it runs, every tool after it ran, each prompt; edits another member holds and commands that need a slot another member holds are refused, a message a teammate wrote to you or a slot offered to you arrives between tool calls and with your prompt, and subagents are told apart |
| OpenCode | planned | its in-process plugins, through a shim over `yw hook neutral` |

`yw doctor` shows the hosts this binary supports and what each can carry. `YW_OFF=1` switches the guard off on a
machine: every hook answers without objection and contacts nobody, and `yw check --push` lets every push go. The
switch is not hidden: the machine counts each session that ran with it on, and the next report shows it to the
project's admins ([docs/operations.md](docs/operations.md#a-pilots-figures)).

### Claude Code

The plugin gives Claude Code the brief at the start of a session, a check before every `Edit`, `Write`,
`MultiEdit` and `NotebookEdit`, a check of every `Bash` command against the project's slots, heartbeats after tools
run, a message a teammate wrote to you, whatever its importance, and a slot offered to you between
tool calls and with your prompt, the `yw_*` tools of `yw mcp`, and a skill with the workflow. It needs the `yw` command on the `PATH` and a `yw login` for the project; without them its hooks say
so and let everything through.

1. Install `yw` and sign in: `yw login --server <url>` inside a checkout that has a `.yw.toml`.
2. Add this repository as a plugin marketplace and install the plugin, from a shell:

   ```sh
   claude plugin marketplace add hryvinskyi/yardwright
   claude plugin install yw@yw
   ```

   or inside a session: `/plugin install yw --marketplace hryvinskyi/yardwright`.
3. Turn on auto-update for the `yw` marketplace, so the plugin follows the releases: in a session, run `/plugin`, open
   the **Marketplaces** tab, select `yw` and choose **Enable auto-update**. Claude Code turns auto-update off by
   default for a third-party marketplace. A team can turn it on for everyone who opens a repository in its committed
   `.claude/settings.json`, which registers the marketplace and its auto-update together
   (`extraKnownMarketplaces`, with `"autoUpdate": true` beside its `source`):

   ```json
   {
     "extraKnownMarketplaces": {
       "yw": { "source": { "source": "github", "repo": "hryvinskyi/yardwright" }, "autoUpdate": true }
     },
     "enabledPlugins": { "yw@yw": true }
   }
   ```

   Claude Code then refreshes the marketplace in the background after a session starts and updates the plugin on
   disk; the next session loads the new version. `DISABLE_AUTOUPDATER=1` or `DISABLE_UPDATES=1` on a machine turns this
   off unless `FORCE_AUTOUPDATE_PLUGINS=1` is also set. (Claude Code's plugin documentation:
   [Keep plugins updated](https://code.claude.com/docs/en/discover-plugins#keep-plugins-updated),
   [When auto-update runs](https://code.claude.com/docs/en/plugins/loading#when-auto-update-runs),
   [`extraKnownMarketplaces`](https://code.claude.com/docs/en/settings-reference#extraknownmarketplaces).)
4. Start a new session in the checkout. `yw doctor` shows whether the plugin is installed.

A machine that installed the plugin under its older name, `dibs@dibs`, keeps the marketplace under the name it was
added with, `dibs`, so it switches with `claude plugin install yw@dibs`, then `claude plugin uninstall dibs@dibs`.

A plugin that auto-updated can be newer than the `yw` binary on the machine. Its hooks never block anything because
of that: at the start of a session it compares the version it needs with `yw --version` and, when the binary is
older, says once to run `yw self-update`; every hook exits 0 whatever the binary answers.

The hooks never approve a tool call: a call yw has no objection to goes through Claude Code's own permission
settings as it would without the plugin. A refusal names the holder and the way on. When the server cannot be
reached, the hooks say so once a minute and let edits and commands through.

A `Bash` command is split into simple commands and judged on your machine, from the settings yw keeps there; the
command line never reaches the server, which is asked only where the slots the command touches stand. A message
between tool calls reaches only the main agent, never a subagent, at most once a minute, and once across all your
sessions: the first session to claim it shows it. It is framed as a teammate's request that authorises nothing.

**Worktrees.** In a checkout that lends a [pool](#worktree-pools), the plugin answers Claude Code's `WorktreeCreate` hook
(every subagent with `isolation: worktree`, `EnterWorktree`, `--worktree`) with a worktree of the pool instead of letting
Claude Code make one, and releases it when the subagent or session ends (`SubagentStop`, `SessionEnd`, `WorktreeRemove`).
The hook gets a 900 second timeout and answers within 840 seconds: when every worktree is held it waits for one to be
freed for up to 4 minutes, what that deadline leaves a reset of up to 10 minutes, and it never prepares a worktree itself.
It answers with the worktree's path or, only when every worktree stayed held, with a refusal that fails the creation.
When no prepared worktree is free but the pool still has worktrees not prepared yet (a new pool, until its first
preparation finishes), yw starts preparing one in the background and Claude Code at once gets the worktree it would
have made itself, with a line saying the pool is still being prepared and the worktree has no environment of its own;
later subagents get pool worktrees as they become ready. Everywhere else, whether the checkout has no pool, yw is
switched off, missing or too old, or the server cannot be reached, Claude Code gets the worktree it would have made itself
(`.claude/worktrees/<name>` on a new branch `worktree-<name>`), and a line says the pool was not used. That worktree is a
linked worktree of the checkout, so the checkout's `.yw.toml` governs it too, with nothing written into it. Creating a
worktree never fails because of yw. A subagent's end lets go of its hold but keeps its worktree from other holders for
20 minutes, as Claude Code may continue the subagent in it; the end of its session lets go of it at once.

#### Waking a session that waits for you (opt-in)

Between tool calls is as soon as the hooks can deliver: a session that waits for your next prompt hears nothing until
you type. Claude Code's [channels](https://code.claude.com/docs/en/channels) let the plugin's tool server push a
pressing message or a slot offer into the open session instead, which then starts a turn on it. It is off unless you
turn it on for a session, in two places at once:

```sh
YW_PUSH_TO_IDLE=1 claude --dangerously-load-development-channels plugin:yw@yw
```

- **Both are needed.** The flag makes Claude Code listen to the plugin's tool server; the variable makes the tool server
  push. Claude Code drops a push it is not listening for without telling anyone, so with the variable alone the
  pushes would be lost — and each one is claimed first, so the hooks would not show it either. Set the variable only
  on a command line that also passes the flag (an alias of the two is the easy way).
- **Research preview.** Channels are a research preview of Claude Code: the flags and the contract may change, neither
  flag appears in `claude --help`, and the development flag shows a warning at every start and works only in an
  interactive session (not with `-p`). They need Claude Code signed in with a claude.ai account or a Console API key;
  Amazon Bedrock, Google Cloud and Microsoft Foundry sessions get none. On a claude.ai Team or Enterprise plan an
  owner first turns channels on (`channelsEnabled`); an organisation can then list
  `{ "marketplace": "yw", "plugin": "yw" }` in `allowedChannelPlugins`, after which
  `claude --channels plugin:yw@yw` starts it without the warning. A Pro or Max account without an organisation
  needs the development flag.
- **What it pushes**, and when: only while the session waits for you (the plugin's hooks note when a turn ends), and
  only a `high` or `urgent` message or a slot offered to you — never a `normal` message, and never a wide claim's
  announcement, which grants edits in every area it names at once, areas that can be held through the claims of several
  of your sessions, so it waits for a session at work and for the brief of each session (a grant request names one area,
  held through one claim) — at most three wakes per sender in fifteen minutes. A busy
  session hears from its hooks between tool calls as before. A push is framed as the hooks frame a message, as a
  teammate's words quoted as data that authorise nothing, at the same rate (at most once a minute, never one thing
  twice, once across all your sessions), and it never asks the agent to acknowledge anything: that is yours to do.
  The tool server never offers to relay Claude Code's permission prompts, so nothing a teammate writes can approve a
  tool call. A session woken by a message says you are away, answers only when a decision is needed, never agrees or
  commits to anything for you, and goes on only with work you already asked for; a permission prompt waits for you. A
  grant asked of you is no exception: the woken session leaves the request, and yw grants it after the wait,
  except one a revoke of yours stands against, which waits for you.
- **Nothing is lost.** When nothing shows a push was seen within five minutes — the agent did not read it, you did not
  type — the session's hooks show it at the next tool call or prompt. When `YW_PUSH_TO_IDLE` is set, the brief at the
  start of a session reminds you that pushes need the flag above.
- **What it costs.** The tool server keeps one event stream open to the server for the session, and tells the server
  once a minute that it still runs.

On Windows, Claude Code runs a plugin's hooks with Git Bash, so the plugin needs
[Git for Windows](https://git-scm.com/downloads/win). Without it the hooks cannot start, and they are declared so
that a hook that cannot start never blocks a call; the MCP tools work either way.

### Codex

Codex gets the brief at the start of a session, a check before every patch and every `Bash` command, messages between
tool calls and with your prompt, the `yw_*` tools, and a skill with the workflow. `yw` must be on the `PATH` Codex runs
with; without it each hook fails, Codex says so and goes on, and nothing is coordinated.

1. Install `yw` and sign in: `yw login --server <url>` inside a checkout that has a `.yw.toml`.
2. Add the tool server, from a shell:

   ```sh
   codex mcp add yw -- yw mcp --host codex
   ```

3. Copy the hooks and the skill from a clone of this repository, for all your projects:

   ```sh
   cp -n integrations/codex/hooks/hooks.json ~/.codex/hooks.json
   mkdir -p ~/.agents/skills
   cp -R integrations/codex/skills/yw ~/.agents/skills/
   ```

   `cp -n` leaves a `~/.codex/hooks.json` you already have as it is: add the entries of the repository's file to the
   lists of yours. For one project, use `.codex/hooks.json` in its checkout instead, which Codex reads once you trust
   the project.
4. Start Codex and approve the hooks in `/hooks`. Codex runs no hook you have not approved, and asks again when one
   changes.
5. Start a new session in the checkout. Its first answer knows the brief: ask it who you are in yw.

The hooks never approve a tool call; Codex's own approval settings stay as they are. To update, run `yw self-update`,
and copy the skill again from the release you run.

For unattended work, [prepare Codex for runs](docs/hosts.md#prepare-codex-for-runs) and name `codex`
explicitly in each role you want it to take. Automatic selection never picks your interactive Codex profile.

## Command line

Every command takes `--json` to print its answer as JSON. A command you run gives each sending of a request 5 seconds
to connect and 20 seconds in all, so a request sent once more may take up to 40 seconds. It sends once more a read
(`GET`) and what makes an item, a hold, a note, a conversation or a message, when the connection timed out opening or was
reset or the server's store was busy; the server makes such a thing once however often it is sent. The changes that
*Retries* in [docs/api.md](docs/api.md#conventions) lists it sends once more too, but not after a reset. Nothing else is
sent again. The hooks, `yw sync`, `yw mcp` and the checks git's hooks run (`yw check --push`, `yw check --git-range`) keep
their limits (a hook's calls 2 seconds; the others 2 seconds to connect and 5 in all) and send nothing again.

```sh
yw try [--yes]                                  # a server for you alone on this computer, with this repository as its project
yw try --stop                                   # stop that server; its data stays
yw try --remove [--yes]                         # remove it with its data, the sign-in and the settings file
yw init                                         # look at the project, and make the run settings of the checks it names; asks before it writes
yw init --look [--all]                          # only say what the project consists of and which commands it proposes
yw init --run-checks                            # run the checks of the run settings in this folder, and say which of them pass
yw init --server <url> --project <project>      # write .yw.toml too, which leads the repository to its project
yw login [--server <url>] [--keychain]          # sign in; the token comes from standard input
yw whoami                                       # who the stored token signs in as, and where
yw open [12] [--print]                          # the board, or an item's window, in your browser, signed in as you
yw status                                       # live and stale claims, the areas held, the wide claims
yw items [--mine] [--holder bob] [--status open|claimed|done|dropped] [--stage open,claimed] [--published|--unpublished] [--parent 40] [--label bug,none] [--limit 20] [--cursor C]
yw items --all --csv > items.csv                # every item of the project, done and dropped ones too, as a table
yw item 12                                      # one item as an agent reads it: fields, summary, claim, holds, parent and subtasks, links, files, evidence, newest notes
yw edit 12 --reason "triage" --severity S2 --module billing [--title … --priority 1 --environment production --work-type code --summary …]   # `none` takes a severity, module, environment or work type away
yw edit 12 --reason "one piece of the refund work" --parent 40   # 12 is part of 40; --parent none takes it out again
yw edit 12 --reason "triage" --label bug --no-label idea   # put a label of the project on it, take another off; yw new takes --label too
yw label                                        # the project's labels, their colours, and how many items have each
yw label "needs design" --colour violet         # make a label, or recolour the one there is; --rename ux renames it, --delete deletes it
yw move 12 --reason "the audit needs it first" --top   # or --bottom, --before 40, --after 40
yw hold 12 --text "Finance decides the rule" --needs-person   # or --until-item 40 [--reaches done|merged|deployed:<env>], --until-commit <repo>@<sha> --env <env>
yw lift 12 <hold id> --reason "Finance decided"      # take a hold off
yw note 12 "The rounding runs per line, not per order." [--publish]   # --publish posts it on the item's issue too
yw note 12 --edit 9 "It rounds per line."       # change a note you wrote; --delete 9 takes it away
yw note 12 "Before and after" --attach before.png --attach after.png   # a note with files, 10 at most
yw file add 12 receipt.png log.txt              # attach files to the item itself, up to 10 MB each
yw file list 12                                 # every file of the item and of its notes, with their numbers
yw file get 12 21 --to ~/Downloads              # write file 21 of the item there; a file that is there already stays
yw file remove 12 21                            # take a file you attached away; an admin takes any
yw react 12 9 agree                             # react to note 9: agree, done, looking or thanks; --undo takes it back
yw follow 12                                    # hear in yw news what others do to it; yw unfollow 12 ends that
yw news [--all] [--read]                        # unread news of the items you follow; --all adds what you read, --read marks what is shown
yw link 12 40 follow_up                         # 12 is a follow_up of 40; same, sibling, twin, found_at and differs also
yw unlink 12 40 follow_up --reason "unrelated after all"   # take a link back; a same link stays
yw stage 12 ready_for_qa --reason "ready to be checked" [--if-stage claimed]   # or back to claimed; in_review comes from yw claim review
yw qa 12 passed --summary "Totals match" [--commit 3f2a91c] [--needs-person "<why>"]   # record a check: passed, failed or blocked
yw drop 12 --reason "the customer withdrew it"  # give up an item nobody claimed
yw publish 12                                   # open its issue in the project's tracker at once
yw history 12 [--limit 20] [--cursor C]         # every change, who made it and why, newest first
yw ready                                        # what you can pick up now, soonest first, and why the rest waits
yw dep add gh:acme/widgets#42 --blocked-by gh:acme/widgets#40   # record a dependency; dep rm removes it
yw new gh:acme/widgets#42 --title "Refund rounding"      # create an item, or show the one that exists
yw new "Refund rounding" --summary "…" [--repo api] [--parent 40] [--publish]   # a local item; it first lists the open items like it
yw new "Refund rounding" --differs 40 --follow-up 41     # say how it relates to each: --same, --follow-up, --sibling, --twin, --differs
yw search "refund rounding" [--limit 10]               # items by their words and, with a model, their meaning
yw claim gh:acme/widgets#42 --area billing --area search # claim, or renew your claim
yw claim gh:acme/widgets#50 --wide billing,search --reason "Upgrade the HTTP client"   # a wide claim
yw claim gh:acme/widgets#42 --branch bob/42-refund-rounding   # the branch the work is on; <repo>:<branch> for another
yw claim review gh:acme/widgets#42 --pr acme/widgets#7 [--more] [--head bob/42-refund-rounding]   # your claim waits in review; the merge completes it
yw claim review gh:acme/widgets#42 --drop-pr acme/widgets#8       # remove a pull request recorded by mistake
yw claim gh:acme/widgets#7 --area billing --debt    # debt work: a feature claim may take its areas
yw claim narrow gh:acme/widgets#7 --area billing    # give an area up; a feature claim waiting for it gets it
yw takeover 12 [--reason "alice is out; I am picking this up"] --area billing [--debt|--feature]   # without a reason, yw writes one
yw release 12                                   # give the item back
yw done 12 [--evidence proof.txt]               # the item is finished; the file's text is kept as the proof
yw check packages/billing/a.rs                  # may I edit these paths?
yw check --git-range origin/main..HEAD [--author me]   # warn about what a range of commits changed
yw check --push --remote "$1" --url "$2"       # git's pre-push hook: refuse a push to a protected branch or tag, or one a held slot freezes
yw grant 14 --area api:billing --to bob         # let bob edit in an area you hold, for his item 14
yw ask-grant 14 --area api:billing             # ask whoever holds api:billing for a grant, for your item 14
yw revoke-grant 61                              # undo grant 61: one you gave, one yw gave for you, or as an admin any
yw send --to alice --subject "Rounding" "May I touch round.rs?"    # or --project; "-" reads stdin
yw send --project --subject "Freeze" --importance urgent --ack "No pushes to main until noon."
yw inbox [--unread] [--unacked]                 # conversations waiting for you; what awaits your acknowledgement
yw thread 31                                    # read one, with each message's id and who acknowledged it
yw read 31                                      # mark it read
yw ack 57                                       # acknowledge message 57 once you have read it (for a wide claim's announcement, that grants)
yw escalate gh:acme/widgets#42 --reason "alice's agent and mine both need billing today"   # or --slot, --thread
yw notify                                       # your outside channels (Slack, Telegram, email) and where each stands
yw notify email alice@example.com               # yw mails a code there; or `slack <member-id>`, or `telegram` (send `/start <code>` to its bot)
yw notify confirm K7QM2XPN4R                    # finish with the code; `yw notify off <slack|telegram|email>` removes a channel
yw feedback false-refusal r-7f3a51 --reason "billing was released an hour ago"   # a refusal that was wrong, by its id
yw feedback conflict src/billing/rates.rs --reason "rebased over a rounding change"   # a conflict resolved by hand
yw slot take deploy:prod --purpose "ship 2.4" [--wait 9m] [--until-run deploy.yml@<sha>]   # exit 1 while queued
yw slot run deploy:prod --purpose "ship 2.4" -- ./deploy.sh prod   # hold it while the command runs, then release
yw slot release deploy:prod                     # the first member waiting is offered it
yw slot leave deploy:prod                       # stop waiting, or give up the offer to you
yw slot list                                    # every slot: who holds it and why, until when, who waits
yw slot test settings.toml -- 'cd ops && ./deploy.sh prod'   # what a command line needs, without a server
yw slot takeover deploy:prod --purpose "finish it" --reason "the deploy log stopped; checked the hosts"
yw worktree take --purpose "try the new index" [--wait 14m]   # a worktree of the pool's; its path is the last line; exit 1 while every one is held
yw worktree release worktree2                   # or --agent KEY, as the take printed it
yw worktree list                                # the pool: prepared, who holds each, set aside, rescue branches
yw worktree prepare --all                       # prepare the worktrees (or one by name); takes a broken one back
yw worktree upkeep                              # send the signs of life, stop the environment of worktrees left free
yw sync [--force] [--quiet] [--update] [--report] [--heartbeat-only]   # heartbeat and refresh what this machine remembers
yw self-update [--version 1.2.3]                # install a newer release, checked against the release key
yw run 12 [--area billing] [--base release/2]   # hand item 12 to agents, up to a pull request (see Runs)
yw run 12 --profile thorough                    # the same with the agents of a profile in run.toml
yw run 12 --pipeline plan-first                 # the same with the steps of a pipeline; yw run pipelines lists them all
yw run status                                   # the runs of this project on this machine; settles merged and closed pull requests
yw run log <run> [--output 4]                   # what a run did, or all that one of its programs printed
yw run tree <run> [--close]                     # where its work can be looked at; opens a worktree, or removes it
yw run stop <run>                               # end its agent or check; a run without a pull request ends for good
yw run resume <run>                             # go on with a run that waits, is held up or was interrupted
yw run answer <run> "No fee."                   # answer what a run's agent asked, and go on with the run
yw run tell <run> "Keep the button."            # tell a run's agent something while it works; `-` reads it from standard input
yw run tell <run> "Like this." --picture a.png  # with a picture, 10 at most
yw run tell <run> "Try again." --new-session    # and have the agent begin a new session
yw run tell <run> "Go on." --profile fast       # with the agent of a profile; `--usual-agent` gives the work back
yw run tell <run> "Undo it." --back-to 2        # go back to turn 2 of its agent; `--files` brings its files back too
yw run tell <run> "Go on." --back-before 1      # go to where it was before return 1; `yw run log` lists turns and returns
yw run tell <run> --review                      # have a reviewer look at the pull request that waits for you
yw run tell <run> --take-back                   # take back what it has not heard yet; `--instead "…"` replaces it
yw run bring-in-base <run>                      # merge the base into the branch of a run whose pull request waits for you
yw run watch <run>                              # pick up browser answers on the run's machine
yw run listen [--at-once 3]                     # start, stop and resume runs here as you ask on the Kanban screen
yw run listen --commands-from-browser           # the same, with a code for commands, pipelines, project, tools and pool
yw mcp [--host <host>]                          # the same operations as MCP tools on stdin and stdout
yw hook <host> <event>                          # answer an agent host's hook
yw doctor                                       # the agent hosts this build supports
yw doctor --reset-state                         # clear what yw remembers of the project here; sign-in, runs and trees stay
yw tracker token set [--from-gh]                # store your GitHub token (read from standard input), or the one gh holds
yw tracker token status [--all]                 # whether it works; --all is the admins' view of every member
yw tracker token clear                          # delete it
yw tracker status                               # the writes to GitHub by state, the passes, your token's writes this hour
yw tracker retry 17                             # queue a blocked or failed write of yours again (admins: anyone's); `cancel 17` drops it
yw admin invite [--role admin] [--email bob@example.com]   # a link one person joins by; `invite list`, `invite withdraw 31`
yw admin member add bob --name "Bob Example" [--github bob-gh] [--role admin|member|importer]
yw admin member role bob admin                  # make bob an admin; `member` makes him a member again
yw admin member remove bob                      # revoke bob's tokens, release his claims and slots; his messages stay
yw admin token rotate bob                       # revoke bob's tokens and print a new one (alone, into a pipe)
yw admin thread delete 31                       # delete a conversation at once (a secret pasted by mistake)
yw admin project set --name "Widgets shop" --colour green   # how the project is shown to its members
yw admin project new globex --name "Globex"     # another project on the server, when it lets admins make them
yw admin project keep                           # keep the project after all, when somebody had it deleted
yw admin settings apply settings.toml
yw admin force-release 12                       # end anyone's claim on item 12
yw admin slot force-release deploy:prod --reason "the release is cancelled"
```

An item is named by its local id (`12`) or its reference (`gh:acme/widgets#42`). The same operations are the MCP tools
`yw_item`, `yw_edit`, `yw_labels`, `yw_move`, `yw_hold`, `yw_lift`, `yw_note`, `yw_link`, `yw_unlink`, `yw_stage`, `yw_qa`,
`yw_drop`, `yw_publish`, `yw_history`, `yw_search`, `yw_new` and `yw_tracker`. Setting a GitHub token is the person's own
command and has no tool: `yw_tracker_token` only reports and clears it. `yw_labels` only lists the labels: making,
changing and deleting one is `yw label`.

`--summary` of `yw new` and `yw edit` takes up to 8,000 characters. `yw edit` puts the summary you give in place of the
one that is there, also when somebody changed that one after you read it: read the item again with `yw item` before you
replace a long one.

`yw slot run` passes `SIGTERM` and `SIGHUP` to the command, waits for it, and records the signal as the release's
exit; it exits with the command's status. Ctrl-C reaches the command from the terminal: the wrapper does not send it
again, waits for the command and releases with the command's own outcome. To stop a run from a script, send `SIGTERM`
to `yw slot run`. On Windows the console hands Ctrl-C and Ctrl-Break to the command itself. If the hold is taken over
while the command runs, it says so once, lets the command finish and releases nothing.

### Secrets for programs

On macOS, `yw secret` lets a program use a password or a token that the one who asked for the run, usually an agent,
never sees. You store a value once, in a window of the host process `yw-secretd`. For each run, a window shows you the
secret, the whole command and the asker's reason, and the system asks you to authenticate. The value goes to the program
through a descriptor, and not through the agent, the terminal or `yw`.

```sh
yw secret set deploy-token                      # a window opens; type the value there, twice
yw secret list                                  # the names of the secrets, never a value
yw secret run --env API_TOKEN=deploy-token --reason "Deploy the staging build" -- /opt/tools/deploy.sh staging
yw secret check --env API_TOKEN=deploy-token -- /opt/tools/deploy.sh staging   # would it ask? runs and records nothing
yw secret rules list                            # the approvals kept, each with its key
yw secret rules revoke <key>                    # end one, so that you are asked again
yw secret log [--summary --item 12 | --open <run>]   # the journal; counts for an item; private output in a window
```

The host process is built and signed on your own Mac by `scripts/install-secretd.sh`. [docs/secrets.md](docs/secrets.md)
has the install, what each window means and the limits to read before you approve a run. `yw secret` exits with the
program's own status, and with 1 when it refused or failed, 2 for a wrong command line and 3 when no host process
answers.

## HTTP API

Every route, request, response and error code is in [docs/api.md](docs/api.md). In short: JSON under `/v1`, a bearer
token in the `Authorization` header, errors as `{ "error": { "code", "message" } }` with a stable `code`, and the
project's event log as a page (`GET /v1/events`) or as server-sent events (`GET /v1/events/stream`). An integration
worker feeds the project from an outside tracker with an `importer` token: it sends its whole view to `PUT /v1/items` as
often as it likes, and a view equal to what is stored changes nothing, except that it completes a claim standing on an
item it reports closed. The same token reports merged and closed pull
requests (`POST /v1/prs/merged`, `POST /v1/prs/closed`), lists the claims in review (`GET /v1/review-claims`) and reads
the status to set on pull requests (`GET /v1/pr-status`), lists the live claims and their branches
(`GET /v1/claims`), and reports what each claim's branch changes (`PUT /v1/items/{id}/footprint`); each report may
be sent again. When no integration has called for 15 minutes while claims wait in review or pull requests get a
status, the status, the brief and the Now screen say so. A project whose settings hold a `[tracker]` table reads GitHub
itself, so it refuses what an importer and an outside pull-request job send (`tracker_owns_items`, `tracker_owns_forge`).

## Web UI

The server also serves pages for people at `/ui`, where you sign in with your token, or with a link sent to your mail
address once you allowed that in *Settings* and where the server sends mail. You come to the page you asked for:
a link a teammate sent, or the page you were on when your session ended, 12 hours after you last used it. Every page is
drawn in one frame:

- **The rail**: the project, whose name leads to its own page, one search (`⌘K`, `Ctrl+K` or `/`), the screens with
  their counts and *Settings*, the people with their claims and how many of them are silent, the slots and the worktrees
  held. Each slot is marked free, held, queued, stalled (its run stopped sending heartbeats) or offered, with its
  holder, and opens to show the hold's purpose, when its holder was last seen and until when it lasts, who it is offered
  to, who waits for it, its note and how long a hold may last. Each worktree held shows its holder, the host it is held
  on, its purpose and its ticket. On a wide screen the button beside the project's name folds the rail, on every page
  and until you unfold it.
- **The list and the inspector**: the screen's list, and beside it, on five screens, an inspector for the object you
  select, with *Copy link*. A click on a row opens it in place; `Escape` closes it.
- **Now** (`/ui/`): what waits for a person's look, as cards that show only while they have something: unread
  conversations from people, grant requests yw leaves to you because a revoke of yours stands, disagreements waiting
  for an arbiter, candidates that wait for your approval, claims that touch the same code, claims whose ticket is
  already finished, claims gone silent, claims held for more than a week, claims on a branch named after another
  ticket, and a silent integration. Below them, every claim by who holds it and for how long, and what happened today.
  Until a run of yours has reached a pull request, the card *Get started* stands above it all: sign in with `yw`, have
  a computer listen, have an agent ready there, take a run to a pull request. Each step says what to run or where to
  go, and ticks itself off while the page is open. *Hide* takes the card away in this browser; *Settings*, under
  *Appearance*, shows it again. After the server was upgraded, a line leads to what the release brought, until you read
  it or press *Hide*.
- **Kanban** (`/ui/kanban`): every open item as a card, in the column of how far its work got: *Ready*, *Working*,
  *Checks* (the checks of a managed run are at work), *Review* (a pull request in review, or a run whose work another
  agent reviews), *Needs you* (work that waits for a person: a decision, an answer to an agent, the review of a run's
  pull request, what a run answered, or a run its machine holds up) and *QA*. Two shelves under the columns hold what is
  held back, with the reason, and what was completed in the last 14 days, the latest 200 at most, with older work whose
  check still waits for a person.
  Once a check is recorded (`yw qa`), the card says what it came to, in *QA* and wherever it goes from there. When that
  check left something for a person to decide, the card says what, and offers first to lift that hold, unless another
  member holds the item.
  From here you create an item, a subtask or a copy of
  an item, and change one: claim and release it, hold it and lift a hold, change its place in the queue, record a pull
  request on your claim, hand it to QA and take it back, edit it and drop it. When somebody else changed the
  description while you wrote yours, theirs is not overwritten: the form shows what it says by then above your text, and
  your text replaces it only when you save again after that. You comment on it, quote and react to a
  comment, change or delete one of your own. Drop, paste or pick files to add them to the item, to a comment or to a new
  item: a picture opens large, a short text is shown, and anything else is saved. *Follow* the item to read in Inbox what others do to it. You can also
  write to the member who holds it. Drag a card, or open its menu: both ask for the same thing, and a form names it before anything
  is sent. A column shows a state yw knows, so a card goes only where a person can put it; yw says why it refuses the
  rest, and it never merges or deploys for you. An item whose area another member holds only for clean-up can be claimed
  all the same, unless another claim already waits for that area: the claim waits until they hand the area over. In a
  project that writes to a tracker, claiming an item that has no issue opens one, and so does giving it a severity the
  project publishes; the form says so before you send it. Dropping an item closes its issue as not planned. A
  [run](#runs-a-work-item-taken-to-a-pull-request) moves its card by itself: the card says where the run stands, which
  round it is on and how many of its checks passed. To change several items at once, mark their cards: with the box on
  a card, with `Shift` and a click for all the cards up to that one, or with the keys. A bar under the board then offers
  what can be done with them: change their priority, hold them back or lift the hold, release them, hand them to QA or
  take them back, and drop them. One form asks once, for one reason. It names the items it leaves out and why, for
  example those another member holds. What the server refuses stays marked, with the refusal beside it.
  The *+* beside *Ready* starts a new item. Above the cards you choose whose to show, any of several people and
  *Nobody*, of which area, priorities and labels, and in which order: as the queue has them, by priority, by what changed or was
  created last, or by title, also from the other end. In any order but the queue's, a card dropped inside *Ready* asks
  for its place. *Show* hides the columns you do not need, subtasks, and on every card the details of its run: its step,
  its round, its checks and how much it changed. Your browser keeps that choice for all its tabs. *List* still shows the
  cards of a hidden column, and the board shows the column again while *Needs me* or a search finds a card in it. A
  hidden subtask shows while it waits for you or a search finds it, and an empty column says how many it leaves out.
  A card opens the item in a window over the board. There you also
  change its labels, what the item is part of, its subtasks, what it waits for and its links. A name typed into the
  list of labels finds one, or makes it. *Earlier* and *Later* move a subtask
  past the next one that is not finished, which moves it in the queue, and the history says so. You also see the item's
  runs and the last check of its work: what it came to and what it found, who recorded it and when, and whether the work
  changed since. Once a run opened its pull request, the story of the change stands above them: why it is made, what it brings, what was checked and
  where the pull request stands. The team reads it when the run may
  [describe its work](docs/operations.md#describe-the-work-in-the-pull-request). You give a run of yours a name there,
  which every member sees, and write a note about it, which only you read. Only you see why a run of yours
  stopped, and what its agent did: every step as it happens, with a filter, a search and a line
  that says what the agent does now. The arrows beside *You said* go between your own words to the agent. A session of
  the run, and a helper the agent started, have their own steps and their own address.
  *Changes* shows the files the run changed, in one column or side
  by side, and the name of a file in a step opens it there. *Output* shows all that the run's agents and checks printed,
  and *Files on* your machine leads to its worktree and into your editor. A comment, a message to the holder or to an
  agent, a new item or a change of an item you began and did not send stays in that browser tab, through a reload and
  signing in again too, until you press *Cancel* or sign out there. Files you chose for it are not kept. While a machine
  of yours [listens](#start-stop-and-resume-runs-from-the-browser), you also start a run from here, stop yours, have it
  go on and have a reviewer look at its pull request.
  *List* shows the same cards as rows, under their column, area, person, priority or parent. The address keeps whose
  cards you chose, the order and the headings, so you can send it. The arrow keys or `h` `j` `k` `l` go from card to
  card, `Enter` opens one, `m` opens the places it can go to, and `n` starts a new item. `x` marks the card in focus, `Shift` with `j`, `k`, `↑`
  or `↓` marks on from it, and `⌘A` (`Ctrl+A` elsewhere) marks every card shown. While cards are marked, `m` goes to
  the bar under the board, and `Escape` takes the marks away. *Alerts* has your browser call you when a run of yours
  stops by itself, when its pull request is ready for you, when it answered, and when an agent asks you something;
  *Sound* adds a sound.
  Your choice of both lasts for that tab, also while it is hidden. A run calls you only while the tab shows the board;
  an agent's question calls you on every page. An alert never names the item.
- **Agents** (`/ui/agents`): the agents of the project's managed runs, in their office. Each is named after its item and
  is in the room its work puts it in: *Working*, *Checks*, *Review* (with another agent beside it while that one reviews
  the work), *Needs you* (it waits for its person, its machine went silent, or a check of its work left something for a
  person to decide) or *Resting* (its run was stopped, was merged or answered, or its item waits for QA or was checked). When a run goes on, its agent walks to the next room;
  when the item is completed or released, it leaves. The list beside the office says the
  same in words: the item, how the run stands, when it started and whose it is. For your own runs it also says what the
  agent does now and names the helpers it has at work; no other member sees that. A name leads to what the agent did,
  and for another member's run to the item. *Pause* stops the picture, and a system set to less motion shows it still.

  *Runs* beside *Office* lists the managed runs instead, those that are over too: yours, or with *Everyone* those of all
  members. *Waiting for a person*, *At work*, *Over* and *Archived* narrow the list, the search finds a run by its name,
  its number, and the title and number of an item it works on, and the address of the page keeps all of it. *Runs on
  alice-mac*, at a machine of yours in *Settings*, shows your runs on that machine alone, whichever of its checkouts
  they are of; *On alice-mac* above the list shows those of every machine again. A run of yours is *New* from when it
  began to wait for you or was over until you opened it, and *Runs* says how many are. `…` on a run of yours gives it a
  name, which every member sees in place of the item's title, keeps it at the top of your list, and puts one that is
  over into your archive. A run in your archive that goes on comes back into the list by itself.
- **Claims** (`/ui/claims`): the live and silent claims by holder, yours first, filtered by how they stand (working,
  in review, silent, held over a week, ticket finished, other ticket's branch), by holder and by words. The inspector
  shows the ticket, the holder, the pull request and the branch, the areas held and the tickets that will touch them,
  the overlaps with other claims, the conversations about it, and, for another member's silent claim, a form to take
  it over, with an optional reason its holder is sent.
- **Item** (`/ui/items/{id}`): one work item, read-only: its fields and stage, its issue, the claim that holds it, its
  summary, holds, links, what it is part of, its subtasks, what it waits for and holds back, pull requests, branches,
  evidence, files and notes, and its history a page at a time. The title in a claim's, a ticket's or a search hit's inspector
  opens it.
- **Queue** (`/ui/queue`): the tickets that wait to be claimed, the ready ones in queue order (the order `yw ready`
  lists, each row with its priority), then those that are not and why (a blocker, or an area someone holds). The
  inspector shows the areas a ticket will probably touch, who holds them, and the `yw claim` command to copy, its words
  quoted for the shell wherever a reference holds anything a shell would read. A Claims or Areas inspector's count of
  tickets leads to the queue narrowed to exactly those tickets: the ones a claim keeps out (`?kept_by=<item>`) or the
  ones that will touch an area (`?area=<repo:area>`).
- **Areas** (`/ui/areas`): the project's areas as a map by repository, the held ones first, each marked with its
  holder, and set apart when it is held for a finished ticket or for more than a week. The inspector shows an area's
  paths, the claims that hold it and the tickets that will probably touch it.
- **Candidates** (`/ui/candidates`): the sets of changes that were [proposed for a release](docs/publishing.md), those
  that wait for your approval first. The inspector shows the commits that would go out, the program that publishes them,
  the way back and what of the last version is missing, and there you approve, decline or take back. The rail names the
  screen once the project has a proposal or its settings name a recipient.
- **Inbox** (`/ui/inbox`): the conversations, and the news of the items you follow. *People* lists what members wrote,
  *Grants* the requests waiting for your agent's decision (every one of them, and a grant request is never counted as a
  conversation), *From yw* what yw reported, one row per ticket, and *News* what others did to the items you follow,
  newest first: opening an item from there marks its row read, and the button above the list marks what the list shows,
  or, once all of that is read, the older news it leaves out. *People* and *From yw* have such a button too: it marks
  the conversations the list shows, up to the last message that was there when you read the page. A row of a
  conversation says how many of its messages wait for your acknowledgement, read or not, until you give it; Now's
  Answer card names those conversations too. The inspector shows the conversation and a reply form; opening it marks it
  read, and the rail's counts drop on that very page. A message that asks for acknowledgement lists who has
  acknowledged, updated as they do, and offers you an *Acknowledge* button while it still asks (an ended wide claim's
  announcement no longer does), and a reply can ask everyone to acknowledge it. What yw wrote itself is marked *from
  yw*.
- **Search** (`/ui/search`): finds claims, pull requests, tickets in the queue, branches, areas, people, conversations
  and slots by words from their names, in any order; a number (`42` or `#42`) brings the tickets and pull requests of
  that number first. The rail's search opens a palette: the arrow keys move between hits, Enter opens the hit here,
  and `⌘Enter` (`Ctrl+Enter` elsewhere) opens its page outside, in a new tab. The palette also does things: it goes to a
  screen, starts a new item, and on Kanban it does what the menu of the open item, or of the card in focus, does.
- **Marks**: a description, a comment and what you tell an agent can hold marks. Type them, or use the buttons over the
  field: *Bold*, *Italic*, *Code*, *List* and *Numbered list*. `⌘B` and `⌘I` (`Ctrl+B` and `Ctrl+I` elsewhere) do the
  same as the first two. Pressed on text that has the marks, they take them off. *Preview* beside *Write* shows a
  description as others will read it; a reference like `#12` becomes a link once the description is saved. The pages
  draw these marks, also in messages and in what agents write:

  | You type | The page shows |
  |---|---|
  | `**total**`, `*total*`, `~~total~~` | bold, italic, struck through |
  | `` `total` `` | code within a line |
  | three backticks on a line before the code and on one after it | a block of code |
  | `- one`, `1. one`, `- [ ] one`, `- [x] one` at the beginning of a line | a list, a numbered list, an open and a ticked box |
  | `# Steps`, `> They said` at the beginning of a line | a heading, a quote |
  | `[the guide](https://example.com/guide)` | a link |

  Tables and HTML stay as you typed them. A picture from another address becomes a link to it.
- **Saved texts**: save what you write often under a name in *Settings*, such as `bug-report`. Then type `@` and the
  first letters of the name in a comment, a message, a description, an answer or any other field of several lines, but
  for the words of a saved text itself: your texts with such a name stand under the field. `Enter`, `Tab` or a click
  puts one in place of its name, the arrows go through them, and `Escape` puts the list away. A text that is too long
  for the field is not put in: the list says by how many characters. You can keep 100 texts of up to 8000 characters. No
  other member sees them; whoever runs the server can read them there, and they move with the project when it moves to
  another server.
- **Files by `@`**: under your saved texts the same `@` offers up to 10 files, as a machine of yours that
  [listens](#start-stop-and-resume-runs-from-the-browser) has them. What you choose goes in as its path in backticks,
  such as `` `src/fees.rs` ``, or as the path alone after a backtick you typed.
  - **Where.** In what you tell an agent and in a remark on a line these are the files of the run. In a description and
    a comment they are those of the repositories that the item's areas are in, and in a new item those of its
    *Repository*. Answers, messages and other fields offer your texts alone.
  - **Finding one.** Type a part of its name or its path. Names that begin with what you typed come first, and among
    files that fit equally well those that changed last. When the repository has more files than the list takes, 5,000 at
    most, type three letters: the machine then looks among all of them.
  - **When there are none**, a line under the field says why. Where nothing listens on your machine, or none of your
    machines listens for the repository, run `yw run listen` in its checkout. Where the yw there is too old, run
    `yw self-update` there and start the listening again. An item without areas offers files only while your machines
    listen for one repository, and an item with areas in several only while they listen for one of those.

  [What a machine tells of its files](docs/operations.md#runs-asked-for-in-the-browser) are their names alone.
- **Project** (`/ui/project`): the project's name and colour, its people with their roles, its integrations, and all of
  its items to download as a table (CSV) or a document (JSON). An admin [invites people and changes their
  roles](docs/operations.md#members-joining-and-leaving) here, gives them new tokens and removes them, names the
  project, [has it deleted](docs/operations.md#delete-a-project) and, where the server allows it, makes another one. A
  notice on every page says when a project is to be deleted, and an admin keeps it from there.
- **Settings** (`/ui/settings`): who you are for the project (your name, handle, role and GitHub login, and since when
  you are a member) and how you get a new token; light or dark colours or those of the system, the language of the pages
  (English or Ukrainian, or as your browser asks), whether the rail is folded, whether Now shows your first steps,
  whether `Enter` or `⌘Enter` (`Ctrl+Enter` elsewhere) sends a comment, an answer or a message, the editor that opens
  the files of a run, the browser alerts, the mail address a link that signs you in goes to, your saved texts, the
  project's labels, and what your machines that [listen](#start-stop-and-resume-runs-from-the-browser) say of
  themselves: how many more runs each takes, and with which agents. A choice acts at once; a text and a label are kept
  on the server once you press *Save*, and a label changes for the whole project. Another language shows on the pages
  you open after the choice. The help, what is new and the mail of yw are in English, and so is what a run or a person
  wrote. Your browser keeps the colours, the language, the rail, the key, the editor and where your machines are for all
  its tabs, and the alerts for one tab; *Forget it…* names all that it keeps and has it forgotten, while you stay signed
  in. *Report a problem with Yardwright…* shows a text with the release and your browser, and leads to a new issue on
  GitHub or to the page that `YW_SUPPORT_URL` names. *Change…* at a machine [changes how runs work
  there](docs/operations.md#change-how-runs-work-from-the-browser), in its `.git/yw/run.toml`, and with a code from the
  machine's terminal *Commands…* [what they execute](docs/operations.md#change-the-commands-of-runs-from-the-browser),
  *Worktrees…* [the pool they work in](docs/operations.md#change-the-worktree-pool-from-the-browser) and *Agent tools…*
  [what their agents are given](docs/operations.md#change-what-agents-are-given-from-the-browser). With the same code,
  *Look at the project…* [finds the commands in the
  project](docs/operations.md#take-the-commands-of-the-project-in-the-browser), and *Check this machine…* says what the
  machine lacks for a run. *Stop listening…* has it listen no more. Each machine shows its version of yw. *A computer
  was lost or stolen…* says how to cut it off.
- **What is new** (`/ui/new`): what each release of yw brought, from 0.9.0 on, and what to do when you upgrade. The
  same text is in [`CHANGELOG.md`](CHANGELOG.md). *Settings*, under *Release*, says which one your server runs.
- **Help** (`/ui/help`): six short pages on how to do things here, with pictures in the colours you see the pages in. They
  read as well in [`docs/guide`](docs/guide/README.md).
  It stands above *Settings* in the rail, and pages that have nothing to show yet lead to it.
- **Keys**: `?` shows the keys of the page you are on. `g` and then a letter goes to a screen: `g` `k` to Kanban, `g` `i`
  to Inbox. No such key acts while you write in a field. A keyboard set to another alphabet works too: a letter counts by
  its place then.
- **Links**: every ticket, pull request, branch and file links to the tracker or the forge (GitHub today), every area,
  person and conversation to its page here, and the references inside a title, a message or a note are linked too. A
  ticket opens its claim or its place in the queue, with an arrow beside it to the tracker. A reference whose address
  cannot be built leads to the search for its name.
- **Addresses**: every screen, filter and object has an address, so a link reproduces the list and the selection. The
  old Board and Threads addresses lead to Claims and Inbox. A yw link pressed on another site, such as a mail or a chat
  in the browser, asks you to sign in even while your session lasts: the browser does not send the session along.
  Signing in with the same token keeps that session, so the pages you have open go on working.
- **What can be changed**: work items on the Kanban screen, your own runs through a machine of yours that listens, and
  your saved texts and the project's labels in Settings, and by an admin the project itself on its page. The other
  screens are for watching and finding, and keep the take-over of a silent
  claim, replying in a conversation, acknowledging a message, marking news and the conversations of a list as read,
  answering a run's question, turning question alerts on or off, and signing out.
- **Live**: the screens follow the event stream and read themselves again, rail included, on every event that changes
  something they show: the project and its people, claims, their branches, pull requests and grants, tickets, slots,
  worktrees, where runs stand
  (on Kanban and Agents), and conversations
  started, answered, acknowledged or deleted; a form you are writing in is kept, and a banner offers a reload
  instead. An open conversation shows new messages as they arrive, those posted while it was opening included.

The pages are rendered on the server and enhanced by a few scripts of its own, so every page but Kanban, Agents,
Project, Settings and the one an invitation opens also works without them; those are drawn by their scripts, and say so
when they are off. Light and dark
follow the system until you choose one in *Settings*. The fonts, IBM Plex Sans and Mono, are served by the server itself
under the SIL Open Font License 1.1 (`web/fonts/LICENSE.txt`). The session cookie is `Secure`, so use the pages over
HTTPS (or on `localhost`). [`docs/design/prototype.html`](docs/design/prototype.html) is a static copy of their design
over made-up data, to open from a checkout; the server's pages are the source of truth.

## Security

- **Tokens.** Every member has their own token, shown once when it is issued; the server stores only a hash. A person
  who joins with an invitation sees theirs alone. Hand any other token over through a password manager, never chat or
  email. Rotate on events (a token leaks, a laptop is lost) with `yw admin token rotate`; when someone leaves,
  `yw admin member remove` revokes every token of theirs and releases what they held. A token has no expiry.
- **Invitations.** Whoever opens the link of an invitation first can join, as an admin if it says so: once, within 7
  days. The secret stands behind the `#` of the link, so the browser sends it to no server with the address, and the
  server keeps its hash alone. When an admin loses that role, or their token is rotated or
  revoked, their open invitations are withdrawn.
- **A deleted project** can only be read for 7 days and is then erased. Snapshots taken before still hold it: see
  [Delete a project](docs/operations.md#delete-a-project). No `yw` command and no route of the API begins this, as
  agents can read the token of the admin they work for.
- **Members' GitHub tokens.** A member who lets yw act on GitHub in their name stores their own GitHub token. The server
  encrypts it under a key file only its operator holds (`YW_TOKEN_KEY_FILE`) and never prints it; a snapshot holds only
  the ciphertext. A GitHub App is not supported. See [operations](docs/operations.md#github-tokens-of-members).
- **An exported project** (`yw-server admin project export`) is one file, readable by its owner alone, with the
  project's conversations, the texts its members saved for themselves, the notes they wrote about their runs and the
  names they gave to sessions of those runs, the hashes of its members' yw tokens and their GitHub tokens as ciphertext.
  Hand it over like a secret, apart from the key file, and delete it once it is imported.
- **Tenancy.** A token belongs to one member of one project, and every query is scoped to that project: a record of
  another project is reported as missing, the same as one that does not exist. A conversation is visible to its
  participants only. Roles are `admin`, `member` and `importer`; an importer takes part in no conversation and holds
  no claim.
- **Sign-in attempts** are limited per client address (ten failures a minute), and a client that is refused is told how
  long to wait.
- **TLS** is the proxy's job. The server speaks plain HTTP, and the client refuses a plain `http` server address that
  is not a loopback address, so a token never crosses a network unencrypted. The pages' cookie is `HttpOnly`, `Secure`
  and `SameSite=Strict`, and their content security policy allows only the server's own scripts, styles, images, fonts and connections.
- **Logs** say of a request how it was answered and how long that took, and name neither its path nor a header.
- **What the edit hook can and cannot see.** The hook of an agent host sees the file edits the host's own tools make,
  before they are written. It does not see edits made through a shell command (`sed -i`, a redirect, a formatter), a
  rename or a move, a file a code generator writes, or the changes a merge, rebase or checkout brings in. It is a
  guard against two agents editing the same area, not a lock on the files. `yw check --git-range origin/main..HEAD`
  is its complement: it looks at every path the commits of a range changed (merge commits left out, both sides of a
  rename) and warns about those someone else holds or that need a claim. It always succeeds, so a git `pre-push` hook
  can call it without ever stopping a push.
- **Pushes during a freeze.** A slot may freeze branches (`freezes`), by name or by a prefix ending in `*`
  (`api:refs/heads/release/*`): while another member holds it, nobody else pushes there. The agents' command check
  refuses such a `git push`, and `yw check --push`, called from a git `pre-push` hook (`exec yw check --push` in
  `.git/hooks/pre-push`), refuses it whoever typed it and whatever the command line said, since git hands it the exact
  branches. It is silent otherwise; a server that cannot be reached
  lets the push go with one warning, and `git push --no-verify` goes past it on purpose.
- **Raised messages are limited.** A member may send ten `high` or `urgent` messages an hour (`raised_per_hour` in the
  settings); the next is refused with `importance_limited` until the oldest is an hour old. What yw sends itself is
  not counted.
- **Secrets for programs (`yw secret`, macOS only).** A value is typed only in a window of the host process and is kept
  in the login keychain, in an item that only a `yw-secretd` signed with your own identity opens. A program gets a value
  only after you approve that run, and the asker never sees it. The program itself can leak the value. Files beside a
  script, files a program loads on its own, and the programs it starts are not checked unless you bind them, and a
  program of your account with debugging rights is out of scope. See [docs/secrets.md](docs/secrets.md#limits).
- **Runs (`yw run`).** A run's agent works as you, on your machine, with no container: a command `run.toml` or your
  Claude Code settings allow can do whatever you can. `git push` and `gh` are refused to the agent itself, no GitHub
  token is in its environment, and a person merges every pull request. See
  [What an agent of a run may do](#what-an-agent-of-a-run-may-do). What its agents say, what their commands and tools
  print, the beginning of each file they read and the lines they change go to the server as the steps of the run and as
  what it changed, as they are. No setting turns this off. yw shows them to you alone, but whoever operates the server can read them in the
  database and in a snapshot. The whole output of a program is read from your machine only while you look at it, and the
  server does not keep it. Keep secrets out of what a run prints and out of the files its agents can read. A machine
  starts runs for the browser only while `yw run listen` runs on it, and then for whoever is signed in as you: see
  [Who can start a run on your machine](docs/operations.md#who-can-start-a-run-on-your-machine).
- **Unsigned binaries.** See [Install](#install) for what that means on macOS and Windows.
- **Reporting a vulnerability.** Use the repository's private vulnerability reporting (the *Security* tab, then *Report
  a vulnerability*) rather than a public issue.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for the build, the gates and the rules a change follows.

## License

MIT. See [LICENSE](LICENSE).

The fonts the web pages serve, IBM Plex Sans and IBM Plex Mono, are under the SIL Open Font License 1.1: see
[web/fonts/LICENSE.txt](web/fonts/LICENSE.txt).
