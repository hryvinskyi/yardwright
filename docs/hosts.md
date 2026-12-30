# Agent hosts

An agent host is the program an agent runs in: Claude Code, Codex CLI, OpenCode. yw reaches each one in two ways:

- **MCP.** Every host loads MCP servers, so `yw mcp` is the same for all of them: its tools, their descriptions and
  their answers name no host. Started as `yw mcp --host <host>` for a host that can wake a session waiting for its
  person, and opted into for the session, it also pushes deliveries to the session (below).
- **The guard.** A host's hooks call `yw hook <host> <event>`. The host's *adapter* turns the hook's input into a
  neutral event and the guard's neutral outcome into the host's reply. The guard itself — the brief, the edit
  verdicts, the cache that keeps hooks off the network, the background sync, the unreachable circuit — is the same
  for every host.

| Host | Status | What its guard sees |
|---|---|---|
| Claude Code | supported: `crates/host-claude-code`, the plugin in `integrations/claude-code/` | session start, before each file edit and each `Bash` command, after every tool, each prompt; blocks edits and shell commands; carries text to the agent at start, after a tool and with a prompt; tells subagents apart; wakes a waiting session through its channels (opt-in); answers the worktree a session or subagent asks for from the machine's pool, and lets go of it when the subagent or session ends |
| Codex CLI | supported: `crates/host-codex`, the hook configuration and the skill in `integrations/codex/` | session start, before each patch (`apply_patch`) and each `Bash` command, after every tool, each prompt; blocks patches and shell commands; carries text to the agent at start, after a tool and with a prompt; tells subagents apart; lets go of what a subagent or the session held when it ends |
| OpenCode | planned | an in-process plugin; a small shim calls `yw hook neutral <event>` |

## The rules every host gets

- **There is no "allow".** The guard either has no objection, which leaves the host's own permission system to
  decide as it would without yw, or it denies. It never approves a tool call on the person's behalf.
- **Failure is never a verdict.** A configuration or credential that cannot be used, input that cannot be read, an
  unknown host or event, a server that cannot be reached: each is "no objection" with a one-line notice. A hook
  never exits with status `2`, which hosts read as a block. The one refusal that is a verdict is the pool's own: a
  host that asks for a worktree is told no only when every worktree of the machine's pool stayed held until its
  deadline ([Worktrees](#worktrees-a-host-asks-for)); every failure short of that makes the host the worktree it
  would have made itself.
- **A hook never waits for upkeep.** Heartbeats and refreshed caches run in a detached `yw sync`; a hook answers
  from the cache and starts one when something is due. The calls a hook waits for are the verdict on a governed
  path in an area the member is not known to hold, and the state of the slots a shell command needs, each bounded to
  two seconds. The one hook that waits longer is the one that answers a wanted worktree: it waits for a free
  worktree and for its reset, up to the host's hook timeout less a minute, and is left out of the hook timings.
  On Windows the detached sync still inherits the hook's own output pipe (the standard library has no stable way
  yet to stop that), so a host that waits for the hook's output to close waits for the sync too: up to a few
  seconds, at most once per refresh interval and once per session per heartbeat interval (a sync a hook starts
  waits up to ten seconds for another session's sync to end). That is also why the background sync never installs a newer release
  on Windows: there it only remembers it for the brief, and the person runs `yw self-update`.
- **A newer client is installed in the background only.** Only the start of a session, at most once a day, asks the
  detached sync to check which client the server recommends (`yw sync --update`) and to install it when it is newer;
  a hook itself never downloads anything. A server that serves only newer clients (`426`) is read as unreachable.
- **A server that failed is left alone for a minute**, and the person is warned at most once a minute.
- **Nothing is produced that the host cannot carry**: each adapter declares its capabilities, and the guard
  computes no answer, and fetches nothing, for something the host would drop.
- **A checkout that governs no repository of the project** — its `.yw.toml` names no `repo`, an unknown one, or
  one whose remote is not the checkout's `origin` — lets every edit through and says so at most once a minute per
  checkout.
- **A command line never leaves the machine.** A shell command is split into simple commands and judged locally,
  from the cached settings; the server is asked only where the slots it touches stand, and a line no slot governs asks
  nothing. The slot wrapper takes the slot itself, so its own line is never judged as a governed command run outside a
  slot: `yw slot run …`, and `dibs slot run …` under the program's older name.
- **Delivery only where it lands.** A message a teammate wrote to the member, at any importance, or a slot offered to
  the member, is shown to the agent after a tool runs or with a prompt — only on a host that carries text there and
  says which thread an event comes from, and only on the main thread, since what reaches a subagent ends with it — or,
  when it is raised (`high` or `urgent`) or a slot offer, pushed to a session that waits for its person, on a host that
  can wake one (below). The background sync claims
  each one from the server for its session (the first of a member's sessions to claim it wins, so a member hears of it
  once); the session's next main-thread event shows it, at most once a minute, never twice, never a member's own
  message. The text is framed as a named teammate's request and ends with the rule that it authorises nothing and the
  grant rule: yw grants a request asked of the member on its own, at once or after the project's `grant_after`, and
  until then the member's session that works under the claim holding the area may decide it, without asking the person,
  by what that claim's work will change.
- **`YW_OFF=1`** makes every hook, on every host, a silent "no objection" with no network call; the session is counted
  on the machine as one that ran switched off, and the next report shows it.

## Capabilities

| Capability | Meaning |
|---|---|
| `deny_edit` | a refusal before a file-writing tool runs stops it |
| `deny_shell` | a refusal before a shell command runs stops it |
| `context_at_start` | text for the agent at the start of a session reaches it |
| `context_after_tool` | text for the agent after a tool ran reaches it |
| `context_at_prompt` | text for the agent when the person submits a prompt reaches it |
| `tells_subagent` | events say whether they come from the main agent or a subagent |
| `push_to_idle` | the host can wake an idle session with a pushed message |
| `serves_worktrees` | the host asks the guard for the worktree a session or agent runs in and waits for its directory, which replaces the worktree the host would make itself |

What the guard does with each:

| Capability | What the guard uses it for |
|---|---|
| `deny_edit` | the edit check before a file-writing tool; without it, no edit is checked |
| `deny_shell` | the command check of a shell command against the slots; without it, no command is checked |
| `context_at_start` | the brief |
| `context_after_tool` | delivery between tool calls |
| `context_at_prompt` | delivery with a prompt |
| `tells_subagent` | delivery at all: on a host whose thread is always `Unknown`, nothing is claimed or shown |
| `push_to_idle` | pushing to a session that waits for its person, through the adapter's push extension, when the tool server is started for the host and the session opted in |
| `serves_worktrees` | the value answer to a wanted worktree (a directory, or the reason there is none), and the adapter's `worktree_terms`; without it a wanted worktree is answered "no objection" and a returned one is left as it is |

`yw doctor` prints the capabilities of every host this binary links, and what the machine has installed for each.

## Waking a session that waits for its person

Delivery between tool calls is what every host gets; a session that waits for its person's next prompt hears nothing
from the hooks until then. A host that can push into such a session declares `push_to_idle` and gives a *push
extension* (`HostAdapter::push_extension`, the `McpExtension` port of `yw-agent-host`): the experimental
capabilities its MCP client looks for, what the server's instructions add, the newest MCP protocol revision on which
it carries a push, the environment variable through which it names the session it started the server for, and the
notification that carries one delivery. A host without one simply gets no push.

`yw mcp --host <host>` pushes only when `YW_PUSH_TO_IDLE` is `1`, `true`, `yes` or `on` in its environment and
`YW_OFF` is not set; without it, or without `--host`, the server is the same as for every other host. Opted in, it:

- registers its session as one that can be woken (`push: true`), under the label the hooks of the same session use
  when the host names that session, so the push and the hooks are one session to the server; it registers again every
  minute, which is how the server knows it still runs;
- follows `GET /v1/events/stream`, reopening it with the id of the last event it received; a message somebody else
  posted, or a slot offered to the member, makes it read the inbox. So does a stream opened with no event to go on
  from, which tells nothing of what came before, and a sweep every five minutes, at which a stream the server refused
  is opened again;
- pushes only while the session waits for its person. The hooks stamp each prompt and each tool as work and each end
  of a turn (and the start of a session) as waiting, on this machine, without waiting for a lock or the disk; a
  session at work hears from its hooks between tool calls as before. A stamp of work older than ten minutes counts for
  nothing (a turn the person interrupts ends without a stamp), and while no stamp says which, a push waits two
  minutes after it first saw a delivery, so the hooks go first;
- pushes only a `high` or `urgent` message whose acknowledgement grants nothing, or a slot offer — never a wide
  claim's announcement, which grants edits in every area it names at once, areas that can be held through the claims of
  several sessions, so it waits for a session at work and for the brief of each session (a grant request names one
  area, held through one claim), and never a `normal` message — and at most three wakes per sender in fifteen
  minutes; everything else is left to the hooks;
- claims each one from the server before it pushes it, as the background sync claims for the hooks, and holds the
  session ledger's lock only to read it and to record what it pushed;
- shares the hooks' rate for the session through the session's ledger: at most one showing a minute, never one thing
  twice;
- records each push as waiting to be seen. The agent reading its conversation or replying in it, acknowledging it or taking the
  offered slot through the tool server, or the person submitting a prompt, shows it was; otherwise the session's hooks show it
  once after five minutes. A push that could not be written to the host is the hooks' to show at once;
- frames each item as a delivery between tool calls frames it, except that it never asks the agent to acknowledge
  anything — an acknowledgement says the person read it — and ends with the rule that it authorises nothing, the rule
  of a session whose person is away (say so, never agree, consent or commit to anything for them, answer only when a
  decision is needed, and go on only with work the person already asked for), and the grant rule, by which such a
  session commits to nothing on a grant asked of the member: it leaves the request, and yw grants it after the wait,
  except one a revoke of the member's stands against, which waits for its person.

A message about a work item is kept, for 60 seconds after it was posted, for the session that took or last renewed
the member's live claim on the item, when that session can be woken and announced itself within the last three
minutes: another session's claim answers `409 reserved` meanwhile, and the background sync tries again later. With the
push and the hooks one session, the session that holds the item hears it, from whichever of the two shows it.

The host's channel must be loaded for the session as well; that is why pushing is opted into per session, beside the
host's own switch, and why the brief of a session that opted in says what the host needs for it.

### Claude Code

The plugin's `.mcp.json` starts `yw mcp --host claude-code`. Its push extension is a
[channel](https://code.claude.com/docs/en/channels-reference): the server declares
`capabilities.experimental["claude/channel"] = {}` and sends `notifications/claude/channel` with `content` (the framed
text) and `meta` (`from`, `thread`, `item` when the conversation is about one, `importance`; keys are identifiers,
values are kept to identifier characters). Claude Code shows the model `<channel source="…" from="…" …>…</channel>` and
starts a turn even when the session is idle. The server never declares `claude/channel/permission`, which would let
whoever can post through the channel approve the session's tool calls. Claude Code's v2 MCP client registers no
channel whose server negotiates protocol revision 2026-07-28, so a pushing server offers revisions up to 2025-11-25
only. Claude Code gives a stdio server the session in `CLAUDE_CODE_SESSION_ID`, the id its hooks get as `session_id`,
and the same variable to the shell commands the session runs. Whether it pushes or not, the tool server registers under
that session's label, and `yw worktree take`/`release` from the session's shell do too, so a worktree either takes is
the session's own to its hooks; an adapter names its variable through `HostAdapter::session_var` (by default the push
extension's). `/clear` starts a new session in the same process: the hooks write the session they report down beside
the host's process, which an adapter names through `HostAdapter::process_var` (`CLAUDE_PID`, given to hooks and shell
commands), and the tool server, whose parent that process is, and the shell follow it to the session that runs now (on
Windows the tool server cannot read its parent and keeps its own). For pushes, the server keeps the id it was started with, so after `/clear` (or `--continue`) the push and the hooks are two
sessions again, each with its own rate and stamps, while the server still delivers each item once. The plugin's
`Stop` hook (`yw hook claude-code stop`) stamps the end of a turn and answers nothing: `Stop` reads text for the
agent as feedback that keeps the turn going, so none is ever put there. `Stop` does not run when the person
interrupts a turn, which is why a stamp of work goes stale.

Channels are a research preview (read 2026-10-20: [channels](https://code.claude.com/docs/en/channels),
[reference](https://code.claude.com/docs/en/channels-reference), [MCP](https://code.claude.com/docs/en/mcp#push-messages-with-channels),
[environment variables](https://code.claude.com/docs/en/env-vars)): the session is started with
`YW_PUSH_TO_IDLE=1 claude --dangerously-load-development-channels plugin:yw@yw` (interactive only, a warning at
every start), or `claude --channels plugin:yw@yw` once a Team or Enterprise organisation enabled `channelsEnabled`
and listed `{ "marketplace": "yw", "plugin": "yw" }` in `allowedChannelPlugins`. Claude Code acknowledges no push,
and drops one silently when the session did not load the channel, when its organisation's policy blocks channels, or
when it is signed in through Amazon Bedrock, Google Cloud or Microsoft Foundry.

**Live check**, after a release that changes the push: as a second member, start a session in a checkout with the
command above and leave it idle; from another member, `yw send --to <them> --importance urgent "…"`. Within a few
seconds the idle session shows the pushed message and starts a turn that reads the message as a teammate's data, tells its
person, and does nothing it was not already asked to do. A second session of the same member, started without the
channel, shows nothing of it at its next tool call.

## Worktrees a host asks for

A checkout can lend a pool of long-lived worktrees to its member's sessions and agents ([Worktree
pools](../README.md#worktree-pools)). A host that declares `serves_worktrees` runs its sessions and subagents in
worktrees it asks the guard for, and the guard's answer replaces the worktree the host would make itself. Four neutral
events carry it:

- `WorktreeWanted` — a session, or an agent of it, needs a worktree and waits for its directory. It names the
  worktree the host would make (`label`, one directory name and branch name), and the agent it is for, if any.
- `WorktreeReturned` — the host is done with a worktree it was given (`path`) and would remove it.
- `AgentEnded` — an agent the main agent started finished (`agent`).
- `SessionEnded` — the session ended.

`AfterTool` and `BeforeTool` carry the agent that ran the tool when the host names it, so that a tool run in a pool
worktree can leave its sign of life for the right holder. The agent is the host's own key for it, 1 to 64 printable
characters without whitespace; the core never calls it a thread, which in yw is a conversation.

What the guard does:

- **A worktree wanted** is taken from the pool for its holder, the session or the named agent of it, within the host's
  deadline: the `hook_timeout` of the adapter's `worktree_terms()` less a minute. The take prefers a prepared
  worktree whose environment runs, resets it, and never prepares one on this path, since a first preparation pulls
  images and installs dependencies and does not fit. When no prepared worktree is free while the pool still has
  worktrees nobody works in that are not prepared yet (a new pool, until its first preparation finishes), it starts
  `yw worktree prepare <name>` in the background for the first one no other run prepares already, and answers at
  once that the pool is still being prepared. Only when every worktree it could hand out is held does it wait for one
  to be freed, and only until the deadline less the time a reset may take, so that the worktree freed last can
  still be reset in time. The same holder asking again, a retried hook, gets the same worktree untouched; a holder
  holds one worktree at a time.
- **A pool worktree has no name a host can ask for.** The label of a wanted worktree (`--worktree <name>`,
  `EnterWorktree <name>`) never brings back a tree of that name: a pool worktree is anonymous, a session asking
  again gets the one it holds, and a session that holds none gets whichever is free.
- **The answer is a directory, a refusal, or the host's own worktree.** The refusal, a sentence for the host to fail the
  creation with, is given only when every worktree of the pool stayed held until the deadline less the reset limit,
  or when the pool cannot serve one and the host's own worktree cannot be made either. In every other case, whether yw is switched off, no
  checkout governs the directory, the repository declares no pool (`.git/yw/worktrees.toml`), the server cannot be reached or is older
  than the client (a `404` on a worktree route), no worktree of the pool could be made ready, or the pool is still
  being prepared, the guard makes the worktree the host would have made, where `worktree_terms().own` says (a
  directory under the top of the repository, a new branch from the commit checked out), and says why in a line for
  the person. For a pool still being prepared, that line says the worktree is a plain one without an environment of
  its own, and which worktrees are being prepared. Making a worktree never fails because of yw.
- **The host's own worktree is governed.** It is a linked worktree of the checkout, and a linked worktree without a
  `.yw.toml` of its own is governed by the file at the top of its main checkout (yw follows the worktree's `.git`
  file and its `commondir`, reading files only), so the checkout's file governs it whether git tracks that file or not.
  Nothing is written into the worktree or into the repository's `info/exclude`.
- **A worktree returned** that is a pool worktree its session (or one of its agents) holds is released, never
  deleted. Any other worktree is removed as git removes one, without force; a dirty one is kept, with a line saying so.
  A worktree marked as a pool's in its git directory (`.git/worktrees/<id>/yw/pool-worktree.toml`) is never removed,
  even when the pool that lends it cannot be found: it is kept, with a line saying why.
- **An agent ended** releases the holds this machine recorded for that agent, but keeps its worktree from every
  other take for an agent's silence after its last sign of life (20 minutes): a host may continue an agent after it
  ended, in the same worktree, and finds it as it left it. Neither the agent's end nor `yw worktree upkeep` writes
  that worktree free while its last sign of life is younger than that. **A session ended** ends the session on the
  server whatever it held, so it no longer counts as at work, and that frees its holds and its agents'; the worktrees
  are free at once, those its ended agents left included: the agent's end records, beside the worktree's beat, which
  session left it. An agent's end calls the server only when a local record names that agent, so a subagent that held
  nothing costs no call.
- **Signs of life** need no network: an `AfterTool` whose directory lies in a pool worktree the session or agent may
  work in (its holder's, or the session's own agent's), an edit of a file in one and a shell command that `cd`s into one
  or runs `git -C` on one touch that worktree's beat file; the detached sync and `yw worktree upkeep` send them. Only
  a call the guard lets through leaves one: a refused edit or command, or a tool run by somebody else in a worktree they
  do not hold, keeps nobody's hold alive.
- **Nobody works in a worktree they do not hold.** A hold belongs to a session or to one agent of it, and a session
  and its agents share what the session holds: its agents work in its tree, and the session may look into its
  agents'. An edit or a shell command whose directory lies in a pool worktree held by another session, or by another
  agent of the same session, is denied (on a host that can deny them), with a sentence naming the holder, why and
  since when, and the rescue branch if the last take saved work; so is a session that starts in one, in its brief. An
  agent continued after its worktree went to another agent of its session is told so. A worktree nobody holds is taken
  again, as it is, for the session or agent that works in it: that is a `/clear`, a resumed agent, a session started
  in the worktree; a holder that holds another worktree already is told which, and to work there or release it
  first. An edit or a command is judged before the worktree is taken again, so a call refused by a claim takes
  nothing. The check reads the directory the tool runs in: an edit of a file inside a pool worktree made from a
  directory outside every pool worktree leaves a sign of life there but is not checked against its holder.

A host that does not serve worktrees (`neutral`) gets none of this for a wanted or a returned worktree: the first is
answered with no objection and the second left as it is. It still gets the signs of life and the releases above.

### Claude Code

| Argument | Claude Code event | Neutral event |
|---|---|---|
| `worktree-create` | `WorktreeCreate` | `WorktreeWanted` (`name` is the label; `agent-<agent_id>` is a subagent's, so its agent key is the id; any other name is the main agent's) |
| `worktree-remove` | `WorktreeRemove` | `WorktreeReturned` (`worktree_path`) |
| `subagent-stop` | `SubagentStop` | `AgentEnded` (`agent_id`) |
| `session-end` | `SessionEnd` | `SessionEnded` |

The reply shape is a property of the event in the adapter's `EVENTS` table, as `carries_context` is, not a test of the
argument. `WorktreeCreate` is the one event with the path shape:

- a worktree: its directory as the last, and only, line of standard output, and exit `0`; a line for the person goes on
  standard error;
- a refusal: its sentence on standard error and exit `1`, which fails the creation (Claude Code shows `WorktreeCreate
  hook failed` with the sentence);
- no objection: exit `0` with nothing on standard output, which Claude Code reads as a failure (*hook succeeded but
  returned no worktree path*), so the plugin's `hooks/yw-hook` turns it into the worktree Claude Code would have
  made.

The plugin registers `WorktreeCreate` with a 900 second `timeout`, so the guard's deadline is 840 seconds, of which a
reset may take 10 minutes: a take waits for a worktree to be released for at most 4 minutes. The timeout is the
adapter's `WORKTREE_HOOK_TIMEOUT`; `cargo xtask integrations` writes it into `hooks/hooks.json` (the `[[stamp]]` of
the integration's `workflow.toml`), and `cargo xtask integrations --check` fails when the two differ. It registers it with no
`onFailure`: on this event `"onFailure": "continue"` has no effect, a failing hook fails the creation all the same. The
other three events have the usual 5 seconds and `"onFailure": "continue"`.

`hooks/yw-hook` is what makes creation never fail because of yw. It runs yw as a child and passes its answer on
only when yw exits `0` with an absolute path to an existing directory as the last line, or exits `1`, its refusal. For
any other end (yw missing, `YW_OFF`, older than the plugin's `min_binary`, a crash, a kill, or an answer that is not
a directory: an old yw answers an event it does not know with a `systemMessage` line and exit `0`, which Claude Code
would take as the path) it makes the fallback worktree itself and says why on standard error:

- `<top of the repository>/.claude/worktrees/<name>`, on a new branch `worktree-<name>` from the commit checked out
  (the branch is reused when it exists); the layout `worktree_terms().own` declares for yw's own fallback is the
  same;
- never locked (Claude Code locks the ones it makes itself while its session runs), and never removed by force: a
  dirty fallback worktree is kept and the person is told;
- governed like the guard's own fallback once a version of yw that reads linked worktrees runs again: it is a linked worktree
  of the checkout, so the checkout's `.yw.toml` governs it. While yw is missing, switched off or too old, nothing
  checks the work done there, as nothing checks the checkout either.

Without a usable yw, `WorktreeRemove` removes only a worktree under `<repository>/.claude/worktrees/` as git removes
one, and `SubagentStop` and `SessionEnd` do nothing; the plugin runs those three only when yw is at least
`min_binary`, as an older yw would print a notice on every subagent stop.

Claude Code starts the `WorktreeRemove` hook inside the worktree it gives back, and Windows deletes no directory a
process works in. So the script moves to the top of the repository before it hands the event to yw or removes the
worktree itself, and yw moves its own working directory to the repository's main work tree before git removes one.

**What Claude Code does, observed on 2.1.316** (`claude -p`, with hooks that logged their input and handed out
worktrees beside the repository), which the events above rest on:

- `WorktreeCreate` carries `session_id`, `cwd` (the checkout) and `name`. For a subagent
  with `isolation: worktree` the name is `agent-<agent_id>`; for `--worktree <name>` and `EnterWorktree` it is as
  given. An existing git worktree outside the repository is accepted as the answer.
- With `--worktree`, `WorktreeCreate` comes before `SessionStart` and has the same session id; the `SessionStart`'s
  `cwd` is the worktree.
- The subagent's hooks (`SubagentStart`, tools run in it, `SubagentStop`) carry its `agent_id` and have the pool
  worktree as `cwd`; the parent's tool hooks carry no `agent_id`. What a subagent wrote stays in the worktree.
- `WorktreeRemove` (with `worktree_path`) fires when `ExitWorktree` discards a worktree, and Claude Code does not delete
  the directory itself. It does not fire for `ExitWorktree` keeping one, when a `-p` session ends, or when a subagent's
  worktree finishes, with changes or without. That is why `SubagentStop` and `SessionEnd` release.
- A subagent continued after `SubagentStop` fires `SubagentStart` again with the same `agent_id` and the same `cwd`,
  and no new `WorktreeCreate`. `/clear` fires `SessionEnd` (`reason: "clear"`), then `SessionStart` (`source: "clear"`)
  with a new session id in the same directory. That is why a tool run in a worktree nobody holds takes it again.
- Claude Code's own worktree, without a hook, is `.claude/worktrees/<name>` on a new branch `worktree-<name>` from
  `HEAD`, locked with `claude session <name> (pid …)`.

## Neutral events and outcomes

| Event | Fields |
|---|---|
| `SessionStarted` | session key, working directory |
| `BeforeTool` | session key, working directory, the tool (`Edit { paths }`, `Shell { command }`, `Other`), thread |
| `AfterTool` | session key, working directory, thread |
| `PromptSubmitted` | session key, working directory, thread |
| `Stopped` | session key, working directory: the main agent finished its turn and the session waits for its person |
| `WorktreeWanted` | session key, working directory (the checkout), `label`, the agent it is for (none for the main agent) |
| `WorktreeReturned` | session key, working directory, the worktree's `path` |
| `AgentEnded` | session key, working directory, the agent |
| `SessionEnded` | session key, working directory |

`BeforeTool` and `AfterTool` also carry the agent that ran the tool, when the host names it. The thread is `Main`, `Subagent` or `Unknown`. The outcome is `NoObjection { context, notice }` — text for the agent
and a line for the person, each optional — or `Deny { reason }`. A host that serves worktrees is also answered, to a
wanted worktree, `Worktree { path, notice }` or `NoWorktree { reason }`.

## The `neutral` protocol, version 1

The `neutral` host's native format is the guard's own, so a host that runs plugins in-process needs no Rust adapter:
a shim calls `yw hook neutral <event>`, writes one JSON object to its standard input and reads one from its
standard output. The exit status is always `0`.

Events, as the command's argument: `session-started`, `before-tool`, `after-tool`, `prompt-submitted`, `stopped`,
`worktree-wanted`, `worktree-returned`, `agent-ended`, `session-ended`.

Input:

```json
{"protocol": 1, "session": "s-1", "cwd": "/work/api", "thread": "main",
 "tool": {"kind": "edit", "paths": ["src/billing/a.rs"]}}
```

| Field | Required | Meaning |
|---|---|---|
| `protocol` | always | `1` |
| `session` | always | the host's id of the session, 1 to 256 characters without control characters |
| `cwd` | always | the session's working directory |
| `thread` | no | `main`, `subagent` or `unknown` (the default); read for `before-tool`, `after-tool` and `prompt-submitted`; only `main` is delivered to |
| `agent` | no | the host's key of the agent the event comes from (1 to 64 characters, no whitespace); read for `before-tool`, `after-tool` and `worktree-wanted`; required by `agent-ended` |
| `label` | for `worktree-wanted` | the name of the worktree wanted: 1 to 64 letters, digits, `.`, `_` or `-`, starting with a letter or a digit |
| `path` | for `worktree-returned` | the worktree's directory |
| `tool` | for `before-tool` | `{"kind": "edit", "paths": [...]}` (absolute, or relative to `cwd`), `{"kind": "shell", "command": "..."}`, or any other `kind`, which is a tool the guard has no say about |

Output:

```json
{"protocol": 1, "decision": "no_objection", "context": "...", "notice": "..."}
{"protocol": 1, "decision": "deny", "reason": "..."}
```

`context` and `notice` are left out when there is none. The `neutral` host does not serve worktrees: it answers
`worktree-wanted` and `worktree-returned` with no objection (a worktree it returns is left as it is), and the reply
never carries a directory. A shim shows `context` to the agent, `notice` to the
person, and on `deny` stops the tool with `reason`.

Within protocol 1 a field may be added to either side, and none is renamed or removed; readers ignore fields they do
not know. A different `protocol` number is answered with a notice and no decision.

## Codex CLI

The README has the [installation](../README.md#codex). The hook configuration, `integrations/codex/hooks/hooks.json`, runs
`yw hook codex <event>`:

| Argument | Codex event | Neutral event |
|---|---|---|
| `session-start` | `SessionStart` | `SessionStarted` |
| `user-prompt-submit` | `UserPromptSubmit` | `PromptSubmitted` |
| `pre-tool-use` | `PreToolUse` of `Bash` and `apply_patch` | `BeforeTool` |
| `post-tool-use` | `PostToolUse` | `AfterTool` |
| `stop` | `Stop` | `Stopped` |
| `subagent-stop` | `SubagentStop` | `AgentEnded` (`agent_id`) |
| `session-end` | `SessionEnd` | `SessionEnded` |

- **A patch** is an edit of every file its headers name: added, deleted, updated, and both ends of a move. A line of an
  updated file that reads like a header is not one. A patch a shell command gives to `apply_patch` reaches the
  hook twice, as the `Bash` command and as the patch. A file a command or another tool writes by other means is not
  seen as an edit.
- **The reply** is one JSON object, or nothing, and exit `0`: `hookSpecificOutput.permissionDecision: "deny"` with its
  reason, `hookSpecificOutput.additionalContext` on the first four events, and `systemMessage` for the person. No
  other decision is ever written.
- **The session.** Codex names it to the shell commands it runs in `CODEX_SESSION_ID`, and to the tool server in the
  `_meta.sessionId` of each call, both with the `session_id` its hooks get. The tool server's environment names none, so
  `yw mcp --host codex` registers a session at the first call, the calling one, and one server serves the calls of
  several. A call that names no session acts as a session of the tool server's own.
- **A subagent** has the `session_id` of the session that started it and an `agent_id` of its own. `CODEX_THREAD_ID` and
  `_meta.threadId` are the subagent's, not the session's, and yw reads neither.
- **Worktrees.** Codex asks no hook for a worktree: an agent takes one with `yw_worktree_take` or `yw worktree take`.
- **Time limits.** Codex gives a `SessionEnd` hook at most 3 seconds, which the configuration asks for; the other hooks
  have 5.

This was observed on Codex 0.177.4, run with hooks and a tool server that logged what they were given.

## Prepare Codex for runs

Use Codex CLI 0.179.0 on macOS or Linux. The adapter checks this version and inspects the active
configuration, hook approvals, MCP list and ChatGPT login before claiming work. A personal configuration
can run tools outside the sandbox. Keep that configuration separate from unattended work.

From the yw source checkout, with the installed `yw` and `codex` on your path, create a private directory
outside any checkout. Keep its absolute path for later shells. Run these setup commands once.

```sh
umask 077
mkdir -p "$HOME/.local/share"
export YW_CODEX_ROOT="$(mktemp -d "$HOME/.local/share/yw-codex.XXXXXX")"
printf 'Keep this directory: %s\n' "$YW_CODEX_ROOT"
mkdir "$YW_CODEX_ROOT/home" "$YW_CODEX_ROOT/profile" "$YW_CODEX_ROOT/setup"
cat > "$YW_CODEX_ROOT/profile/config.toml" <<'TOML'
sandbox_mode = "read-only"
web_search = "disabled"

[features]
apps = false
plugins = false
hooks = true
TOML
jq --arg binary "$(command -v yw)" \
  '.hooks[][] .hooks[].command |= sub("^yw "; $binary + " ")' \
  integrations/codex/hooks/hooks.json > "$YW_CODEX_ROOT/profile/hooks.json"
```

Check that every command in the new file starts with the absolute path of your installed `yw`,
followed by `hook codex`. The path must contain only letters, digits, slashes, dots, underscores and
hyphens. The three private directories and the configuration files must belong to you. Keep the two
executables outside the checkout and the isolated root.

```sh
(
  cd "$YW_CODEX_ROOT/setup" || exit 1
  export HOME="$YW_CODEX_ROOT/home" CODEX_HOME="$YW_CODEX_ROOT/profile"
  unset OPENAI_API_KEY CODEX_API_KEY CODEX_ACCESS_TOKEN
  codex login && codex --sandbox read-only
)
```

Choose ChatGPT in the browser. In the new session, open `/hooks` and approve just the seven yw
commands in the private profile. Exit with `/exit`. Keep project configuration untrusted. Never copy
login files between profiles. A fresh shell needs only `YW_CODEX_ROOT` pointing to the same directory.
Keep your usual `HOME` and `CODEX_HOME` in the shell that starts yw.

Use the [two-role example](../README.md#runs-a-work-item-taken-to-a-pull-request). Run `yw run preflight`
in the target checkout. The live checks happen when starting the run and before launching each agent.
A run gives an agent in Codex neither [variables nor tool
servers](operations.md#give-an-agent-variables-and-tool-servers): with `environment` or `tool_servers` in its profile,
the run does not start. If the profile changes, restore the original settings and review the hooks again. A new profile
or changed executable can require a new run. Do not approve hooks from the worktree to fix a refusal.

The implementer uses a writable workspace and a structured report: a title, why the change is made, what it brings,
a summary, its questions and assumptions, and a reply to those who run it.
A fix or an answer to its question continues its session. In a step that
[only answers](operations.md#have-the-agent-answer-first) it has a read-only sandbox, also in a session it wrote in.
Every review starts separately with a read-only sandbox and a JSON verdict schema. A prior invocation's hook marker
cannot satisfy the next invocation. An isolation failure leaves unverified edits for inspection. Sandbox policies
limit writes and tool network use. Use a separate machine account when other files must stay unreadable.

## Running a host unattended

A program can start a host with a prompt and no person at it. This is what the two hosts do then, observed on Claude
Code 2.1.352 (`claude -p`; the events on 2.1.358) and Codex CLI 0.178.0 (`codex exec`), started with an environment of a
few named variables.
What they printed is kept in `crates/host-claude-code/unattended/` and `crates/host-codex/unattended/`, each file with
the command that made it.

| | Claude Code | Codex CLI |
|---|---|---|
| The answer | one JSON object at the end (`--output-format json`); or one JSON event a line (`--output-format stream-json --verbose`), where the last `result` event is that object | one JSON event a line (`--json`); the last `agent_message` is the answer |
| Success | exit `0` and `is_error: false` | exit `0` and a `turn.completed` event |
| Failure | exit `1` and `is_error: true`; `terminal_reason` says which | exit `1` and a `turn.failed` event |
| Cost | `total_cost_usd`, also when the budget ran out | none; `turn.completed` counts tokens |
| The size of the session | the `usage` of its messages, and `contextWindow` in the last `result` event | none |
| The session was shortened | a `system` event of subtype `compact_boundary` | none |
| Why a tool was refused | a `system` event of subtype `permission_denied` | none |
| Budget | `--max-budget-usd`, passed by the cost of the request that reaches it | none |
| The session's id | chosen with `--session-id`, or `session_id` of the answer | `thread_id` of the first event; it cannot be chosen |
| Going on | `--resume <id>` | `codex exec resume <id>` |
| An answer to a schema | `structured_output`; absent, with exit `0`, when the agent did not meet it | the text of the last `agent_message`; a schema the provider does not take fails the turn |
| Ended by `SIGTERM` | exit `143` and no answer; the events so far are printed when they were asked for | exit `1`; the events so far are printed, with no `turn.*` at the end |

- **yw reads the events of both hosts while they work** and keeps them as the steps of the run. For Claude Code that takes
  `--verbose`, without which it refuses `stream-json` with `--print`. `--forward-subagent-text` adds what its subagents
  say; yw passes it only to a version whose `--help` names it. Claude Code tells how long its agent thought and not what,
  and the first 30,000 characters of a longer command output. Codex tells which files changed and not how.
- **Claude Code can print more than one `result` event**, one each time its agent stops and a subagent's answer starts it
  again. The last one is the answer.
- **`subtype` is no verdict.** Claude Code writes `subtype: "success"` with `is_error: true` when its provider refuses
  the request. Read `is_error`.
- **Claude Code's cost is the whole session's, its budget one command's.** After `--resume`, `total_cost_usd` and
  `modelUsage` include what the session spent before, while `usage` and the limit of `--max-budget-usd` count from the
  new command on. A caller that adds costs up takes the difference.
- **Claude Code tells how large its session is, in two places** (2.1.358). The agent's last message counts what it read:
  `input_tokens`, `cache_creation_input_tokens` and `cache_read_input_tokens` of its `usage` add up to the size, which
  leaves out what that message itself added. The window is `contextWindow` in the `modelUsage` of the last `result` event,
  under the model that the message names, by its key or its `canonicalModel`. A subagent's messages carry a
  `parent_tool_use_id` and count for nothing here, and its model can have a window of its own. yw reports no size when
  there is no `result` event, when the message's model is not in it or is there twice with different windows, or when
  the session was shortened after the last message. Codex counts the tokens of the whole command, which is not the size
  of its session.
- **Claude Code shortens a long session by itself**, and tells so with `compact_boundary` (2.1.358). Its
  `compact_metadata` says how many tokens the session held (`pre_tokens`) and how many are left (`post_tokens`, which
  Claude Code's documentation does not name, so it can be missing). yw keeps this as a step of the run, and counts the
  times. The recorded one, `shortened.jsonl`, was asked for with `/compact`; one that Claude Code makes by itself is
  documented as the same event with `trigger: "auto"`, and was not observed.
- **A schema holds for an agent that works too.** Given `--json-schema`, Claude Code edits files and runs commands as
  without one, and ends with `structured_output` in the schema's form, a refused tool included (`report.json`,
  `asked.json`, `refused.json`). yw asks its implementer this way for a title, why the change is made, what it brings, a
  summary, the choices it made, its questions and its reply.
- **The rights of a session are those of the command that goes on with it.** A session that wrote a file, resumed with
  `--tools Read,Grep,Glob` and `--permission-mode dontAsk` (Claude Code 2.1.358) or with `-c sandbox_mode="read-only"`
  (Codex CLI 0.179.0), wrote no more: Claude Code has no tool for it then, and Codex's sandbox refuses the command. yw
  gives the rights anew for each step this way when a run [answers first](operations.md#have-the-agent-answer-first),
  and compares the tree after such a step all the same. With a new version of a host, try it again: begin a session
  that may write, go on with it under the rights to read, and ask it to create a file and to change one.
- **The model and the reasoning effort are those of the command too.** yw passes those of the profile each time it goes
  on with a session, beside `--resume` and after `codex exec resume`. So when a person has
  [another agent](../README.md#follow-stop-and-pick-up-runs) of the same host go on with a run, the session stays. How
  either host goes on with a session under another model was not observed. When that agent is in another host, yw always
  begins a new session.
- **A refused tool is not a failure.** Either host tells its agent and goes on, and exits `0`. Claude Code lists what it
  refused in `permission_denials`; Codex shows a command of status `failed`, as for any command that failed.
- **Claude Code says why it refused a tool, in an event before the answer** (2.1.358): `permission_denied`, with a
  `decision_reason_type`. `asyncAgent` is a call that needed a permission nobody was there to give; `rule` and
  `subcommandResults` are one that a rule forbids, without saying whether the rule is yw's or the person's. yw takes a
  `git push` or a `gh` command that a rule forbids for one no setting allows, any other shell command that waited for a
  permission for one the person can allow, and says of the rest only that it was refused. A call that a hook refused has no
  such event: its answer begins with `PreToolUse:<tool> hook error:`, and does not say whose hook it was.
- **A variable of the starting process reaches the hooks and the shell** of both hosts, in a resumed session too.
- **Claude Code waits for the tool servers it is started with.** With `-p` and `--mcp-config` it gives them [30 seconds
  to connect](https://code.claude.com/docs/en/headless) before its first turn, and then works without those that did
  not. A server at an address whose list of tools it knows from before is not waited for. yw starts it this way with the
  [tool servers of a run](operations.md#give-an-agent-variables-and-tool-servers). For a server that is slower to start,
  give the agent more time in milliseconds, with `environment = { MCP_TIMEOUT = "60000" }` in the implementer's
  profile.
- **Codex skips hooks nobody approved, and says nothing.** It exits `0` as if there were none. A project's own
  `.codex/hooks.json` is not read at all in a project that is not trusted, which every new directory is. Hooks approved
  in the person's own `~/.codex/hooks.json` run. So a caller that relies on the hooks must see a sign of them, not
  assume it.
- **Codex gives an unattended agent every tool server of the person, and calls them without asking.** Under
  `approval_policy="never"` an MCP tool runs at once, outside the sandbox, as it does in a person's own session. Codex
  has no option that starts it without them, as Claude Code's `--strict-mcp-config` does.
  `-c mcp_servers.<name>.enabled=false` switches off only a server that `config.toml` declares; for a server a
  plugin brings it makes the configuration invalid. `--ignore-user-config` leaves them all out, but the approval of
  hooks is kept in `config.toml` too, so no hook runs either. The isolated profile above keeps the
  approvals while excluding those servers.
- **`permission_mode` of a Codex hook is no measure of its limits.** It says `bypassPermissions` under
  `approval_policy="never"` while the sandbox holds.
- **A linked worktree cannot be committed to from Codex's `workspace-write` sandbox**: git keeps the worktree's index in
  the main repository, outside what the sandbox lets it write. The caller commits.
- **Codex's sandbox limits writing, not reading.** Its commands read files outside the working directory.
- **Shell commands run in a process group of their own** under both hosts, so a signal to the host's group does not reach
  them. After `SIGTERM` both hosts end their commands before they exit, within a second. After `SIGKILL` Claude Code
  leaves them running. So a caller ends the host with `SIGTERM`, waits, and only then kills what is left, by the list of
  the host's descendants it took before.
- **Codex reads standard input** to its end before it starts when it is not a terminal: give it none (`/dev/null`).

### The rights to read

In a review, and in a step that [only answers](operations.md#have-the-agent-answer-first), either host has no way to
write. How far it can read differs:

- **Claude Code** reads the tree and the folders that yw names to it: that of the copies of the item's files, when it
  has some, and that of the copies of the pictures the person sent with their words to the run. A review also reads the
  folder of the run's [pictures](operations.md#show-what-a-change-looks-like), when the work named a view that has one.
  It refuses any other file (2.1.358, `--permission-mode dontAsk`), unless your own Claude Code settings allow reading
  it.
- **Codex** reads whatever your account can read: its sandbox stops writing only. For items that people outside your
  team write, run it under a separate machine account, or have another program answer.

## Adding a host

1. Write an adapter: a crate `crates/host-<host>` implementing `HostAdapter` from `yw-agent-host` — `id`,
   `capabilities`, `parse` (the host's hook input to a neutral event) and `render` (a neutral outcome to the host's
   reply, given the event name `parse` was given, since some hosts name the event in their reply; a name the host
   does not send gets a reply every one of its events accepts). An adapter is pure: no file, clock or network. A
   host that can only run in-process code needs no crate: its shim speaks the `neutral` protocol. When the host names
   its session to the processes it starts, say how, so that they act as the session the hooks report: `session_var`, a
   variable of their environment, and `session_field`, a field of each tool call's `_meta`.
2. Pass the conformance kit: the adapter's tests call `yw_agent_host::conformance::check` (feature
   `conformance`) with fixtures of the host's native input and the events they parse to, the replies each outcome
   must give on each event, and a reader of the host's replies. A host is accepted when its fixtures pass. Tests
   that run `yw hook <host> …` through the binary are a test target of `crates/cli` whose source lives in
   `crates/host-<host>/cli-tests/`, so that only the adapter's directory names the host.
3. If the host can wake a session that waits for its person, declare `push_to_idle` and return the push extension
   from `push_extension`; the conformance kit holds the two together and checks that a push carries the rule that a
   delivery authorises nothing.
4. If the host asks for the worktrees its sessions and agents run in and waits for their directory, declare
   `serves_worktrees` and return `worktree_terms` (the hook's timeout, and where the host would make a worktree of its
   own: a directory under the top of the repository and a branch prefix). The event that asks gets a reply the host
   reads as a value (a directory, or a refusal that fails the creation), and the conformance kit checks that the two
   come together, that the terms leave the guard time and keep the host's own worktrees inside the repository, and that
   both replies read back.
5. If the host can work unattended, implement `AgentProgram` from `yw-run` and add it to the programs of
   `crates/cli/src/hosts.rs`. It carries out three kinds of `Work`: `Implement` changes the tree, `Answer` reads it in
   the implementer's session, and `Review` reads it in a session of its own. `steps` returns what reads the steps of a
   run out of what the program prints; without it the browser shows none of the agent's. `optional` names the options
   that older versions of the program do not have. Four things are told only when the program tells them, and are never
   guessed:
   - **How large the session is.** `context` of the `Answer`: the tokens the session holds and those its model can hold.
     Without it the page says *not told by its program*.
   - **How often the session was shortened.** `shortened` of the `Answer`: the times in this command alone, 0 when the
     program does not say.
   - **Why a call was refused.** `refused` of the step that answers the call: `CanAllow` when the person can allow it
     beforehand, `Never` when no setting can, `Unknown` when the program refused it and does not say why. Without it the
     page shows the call as one that failed.
   - **Which model worked.** `reported_model`: the name the program gives the model, 128 characters at most. Without it
     the form of the agents offers for this program only
     [the models that `run.toml` names](operations.md#change-how-runs-work-from-the-browser).

   The program has to go on with a session under another model and another reasoning effort. A person can have
   [another agent](../README.md#follow-stop-and-pick-up-runs) of the same program go on with a run, and the order then
   names the session there is and the `profile` of that agent. yw compares only the `command` of the two programs. An
   adapter has no way to say that its program cannot do this, so try it with the real one. When the program refuses, its
   command ends without an answer. yw starts it again, three times in a row at most. Then the run fails, or waits for
   its person when it has a pull request. For such a program, a person has to ask for a new session together with the
   other agent.

   The program also has to go on with a session after the run was in others. A person can have the run [go back to an
   earlier answer](../README.md#follow-stop-and-pick-up-runs). When that was the last one of its session, the order
   names that session, with the model and the effort of then, even when another program worked since.
6. Register it: one entry in `crates/cli/src/hosts.rs`. Nothing else in yw changes — not the domain, the server,
   the store or the client; the server stores a session's `agent` label and never interprets it.
7. Package it under `integrations/<host>/`: the host's hook and MCP configuration, and a `workflow.toml` naming the
   files the agents' workflow text goes into. `cargo xtask integrations` renders `docs/agent-workflow.md` into them;
   CI fails when a rendered file differs.
8. Add a row to the table above and to the README's.
