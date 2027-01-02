# What is new in yw

What each release brings to the people who use it. The server shows this text at `/ui/new`, and the release on GitHub
takes its description from here.

## Unreleased

### New

- **Commands of a run in a container or on another machine.** `[[run.executors]]` in `run.toml` names a place that a
  program lends, and what that place has to have: a version of PHP, a container, memory. Commands that prepare and check
  the work say `on = "<name>"` and run there, and so do a pipeline's own commands. When the place lacks something, the
  run waits for you, and nothing runs on your machine instead. The run gives the place back, and `yw run status` shows
  one that still stands. Two programs are ready in `examples/places`, for docker and for ssh.
- **Run settings made in the browser.** *Look at the project…* in the settings shows which commands of the project would
  judge the work of a run on that machine, and writes those you take, as `yw init` does in the terminal. It works also
  where a machine has no run settings yet, and asks for the code of its terminal.
- **Changes checked together from the browser.** *Check changes together…* on the page *Candidates* has a machine of
  yours join the branches you pick and run your checks on the result. The page shows how far it is and which changes
  break each other. From there you go on with a check, leave a change out, tell the work items and propose what passed.
- **An approved candidate published from the browser.** *Publish it* stands beside the command, for whoever may publish
  and has a machine that checked the candidate and listens. It works once `release.toml` of that machine says
  `from_browser = true` under `[candidates.publication]`. Without that, publishing stays in the terminal.
- **Pipelines that choose their way.** A step that answers can name what its answer may come to, and later steps can
  say after which of these they are taken: a bug is mended, a question is answered without a change. The file of such a
  pipeline says `contract = 2`. yw looks at every way before a run begins, and no word of the
  agent leads past your approval.
- **Pipelines that ask you what follows.** A step `decision` puts a question of yours on the item after the agent
  answered, and the run goes the way you choose. In such a file a step of checks can also be for some files alone
  (`when_changed`), and a judge can have a limit of its own (`attempts`).
- **Two steps that judge at once.** With `beside = true` the review, or a step with commands of its own, begins together
  with the commands of the step before it. The agent is told of everything they refuse in one fix round.
- **Pipelines in the browser.** *Pipelines…* at a machine in the settings shows its pipelines as a graph, and which
  steps a run would take for what you suppose of it. You change one step by step or as text, or begin a new one. The
  machine reads each draft as it reads the file, so both ways give the same plan, and the page shows what saving
  changes. It asks for the code of the terminal.
- **The versions of a pipeline.** yw keeps each text of a description that a run began with or that you saved in the
  browser. `yw run pipelines versions
  <name>` lists them, and `yw run pipelines diff <name>` shows what changed since.
- **Try a pipeline without a run.** `yw run pipelines show <name>` prints the steps of a pipeline and every way through
  it. `yw run pipelines try <name> --outcome <step>=<outcome>` tells which steps a run would take and why it leaves the
  others out.
- **Publish exactly the proposal you looked at.** `yw candidate publish <id> --proposal <number>` publishes nothing when
  the candidate has another proposal by now.

### Fixed

- `yw init` names the unfinished runs in the way of the first run settings of a checkout too, and writes nothing until
  you agree with `--despite-runs`.
- When `yw init` cannot tell which branch work begins from, the new `run.toml` holds the place where you write it.

### Upgrading

- An older `yw` refuses a `release.toml` with `from_browser`. Update every machine that has the file before you add it.
- An older `yw` refuses a pipeline with `contract = 2`, and lists no run that follows one. Update every machine that uses
  the checkout before you add the file.
- For candidates in the browser, update `yw` on your machine too, and start `yw run listen` again.

## 0.10.0 (2026-12-31)

### New

- **Start without help.** `yw try` starts a server on your own computer with the repository as its project, and takes it
  away again. `yw open` shows the board in the browser, signed in as you. The card *Get started* on Now leads a new
  member to their first run.
- **Sign in by mail.** A link sent to your mail address signs you in to the pages, without your token. You confirm the
  address and turn this on in the settings, on a server that sends mail. Whoever runs the server can switch it off with
  `YW_MAIL_SIGN_IN=off`.
- **Help in the pages.** *Help* in the rail says how to do things in the browser, one short page for each. Pages that
  have nothing to show yet lead to it.
- **A page for the project.** An admin names it, looks after its people, invites them by a link or by mail, downloads
  its items as one file, makes another project and has one deleted, with seven days to change their mind.
- **The agent's sessions.** The window of a run lists the sessions its agent worked in. Your words can ask for a new
  session or for another agent, and carry pictures. `/` in them offers what can be done with the run, and `@` names a
  file of the repository.
- **Back to an earlier answer.** A run goes back to an earlier turn of its agent, with the files or without them.
- **A review when you ask for it.** An agent looks at the pull request of a run that waits, and you hand on what it
  found.
- **Begin from work that is there.** A run begins from an open pull request or from another run.
- **Answers without a remote.** A run that only answers starts also where the checkout has no remote and `gh` is not
  installed, from the terminal and from the board.
- **Run settings made for you.** `yw init` looks at a project, shows which of its own commands would judge the work of a
  run, and writes those you take into the run settings. Run it again when the project changed: it proposes the change
  alone. `yw init --run-checks` runs the checks in your folder and says which of them pass. For what yw does not know,
  `--extension` has a program of yours look at the project too: an extension can do the new operation `discover`.
- **A plan first.** Every machine has a pipeline in which a person approves the plan before the work begins.
- **More of a machine from the browser.** With a code of its terminal you change its commands, its pool of worktrees,
  and the variables and tool servers its agents are given. The models of an agent are offered from those it knows.
- **A machine looked after from the browser.** *Check this machine…* says what stops its runs and what to do about it.
  *Stop listening…* shows what goes on and what waits before the machine listens no more. The settings show which yw
  each machine has, and what to do when a computer was lost.
- **A program that judges the work.** A required check can be a program that is plugged in. It names the rule that is
  broken, the file and the line, and the agent puts that right. It can also be a WebAssembly module, which reads the
  files of the work and reaches nothing else.
- **A check of the licences.** `yw.headers` is built in. It finds source files that name no allowed licence.
- **Tools for whoever writes a check.** `yw extension` looks at one, calls it on a checkout and tries it on cases of its
  author. A crate for Rust does the reading and the printing.
- **What git does not keep.** A run copies private files into its worktree and cleans up after itself, as `copy` and
  `[[run.clean_up]]` in `run.toml` say.
- **Marks in what you write.** Bold, italic, code and lists have buttons and keys, and a description is looked at before
  it is saved. It holds up to 8000 characters.
- **Remarks on the story of a change.** You remark on a point of the story and on a picture, as you do on a line.
- **Questions about the code.** `yw explore` finds where a name is defined and who uses it, and `yw impact` shows whom your
  changes reach, with the tests. Both work in any checkout without a server, for Rust, Python, TypeScript, JavaScript
  and PHP. Each answer says what it rests on, tells a use that is only possible apart from one that is proven, and
  names what it could not find out. `yw code type` names the type of a value.
- **The code graph of a team.** `yw code publish` shares the graph of a commit through your server. After that anyone who
  may read the repository asks about it without a checkout, over several repositories at once. The project's settings
  say who reads and who publishes.
- **What a branch affects, on the board.** The window of an item that somebody holds shows what its branch changes, who
  uses that, and the other items at the same places.
- **Agents ask about the code.** They have the tools `yw_explore` and `yw_impact`, in their checkout and over what the
  team published.
- **More proof for the graph.** It takes in the index of your own build (`yw code import-scip`), a report of what the
  tests ran, and the answers of a language server or of another program that you allow on your machine.
- **Notes that quote code.** `yw code check-anchors` says which definitions named in your notes have changed since.
- **Changes that go out together.** `yw candidate check` joins the changes of a release or a test build, runs your
  checks on the result, and finds the changes that break each other. `yw candidate tell` writes that on their work
  items. yw merges nothing.
- **A release that a person approves.** `yw candidate propose` shows what passed to those who may approve it: the
  commits, the program that publishes them, the way back, and what of the version before is missing. They decide on the
  new page *Candidates*, which a card on Now leads to, or in the terminal. `yw candidate publish` has that program
  publish exactly what was approved, waits until the version works, and can be given again after any break. The
  project's settings say in `[[recipients]]` who approves and who publishes. The program is your own: yw brings none.
- **Agents held against each other.** `yw compare` has configurations of agents do tasks again that your team solved
  before, within a budget, and judges the work by checks that the agents do not see. The report names what each broke,
  its time and its cost. It pushes nothing.
- **`yw doctor --reset-state`** clears what yw remembers of a project on this computer, and *Forget it…* in the settings
  of the pages what the browser keeps.
- **Your editor, wherever the files are.** VS Code, Cursor and Zed open the files of a run on another computer over SSH,
  once the settings name it at your machine. An editor that yw does not list is described by its address.
- **Report a problem.** The settings lead to a new issue of yw on GitHub, with a text that names nothing of your project.
  Whoever runs the server can take the reports on a page of their own: `YW_SUPPORT_URL`.
- **The pages in Ukrainian.** The pages come in the language your browser asks for, English or Ukrainian, or in the one
  you choose under *Appearance* in the settings. The help and this list stay in English.

### Changed

- A page that lost its server says from when it is, sends nothing meanwhile, and goes on where you were.
- A machine in the settings leads to your runs there.
- What a person makes is made once, also when the answer was lost and it is sent again.
- *Questions* names the item of each question by its number in the tracker and its title.
- `yw` asks a server on the same computer directly, not through a proxy.
- Texts in Cyrillic are drawn in the font of the pages.

### Fixed

- A link to your machines in the settings shows them also when they are read late.
- The page of an item is no longer cut at the edge of a phone.
- `yw doctor` says that it does not know whether you are signed in when the credential store of the computer does not
  answer in time. It said that you are not.
- `yw run preflight` says why no worktree of the pool is ready for a run, and that the base in the run settings is no
  branch.
- `yw sync` says so when the credential store of the computer fails or does not answer in time. It said that no token
  is stored.
- With `bring_in_base` a run goes on after GitHub merged the base also where a merge program of your own is set up in
  `.git/info/attributes` or by `merge.default`. It took that merge for a commit of somebody else.
- `yw tracker retry` no longer writes a second time a comment or an issue that GitHub made without yw getting its
  answer. That holds also when an admin retries what a member who left had written. A closing comment is not written
  twice when GitHub puts the close off.
- A run that starts a refused check again waits for its new result also when GitHub's answer to that request is lost.
  It sent the agent to work on the old one.
- An answer typed with `yw run answer` is not lost when the command fails or is cut off after the answer became a note.
  `yw run resume` goes on with it, and `yw run status` says that the run has it. The question was off the board, and
  the run went on waiting.
- A run whose answer is there goes on waiting while the server refuses its claim, because another member holds an area
  of it for example. It failed then.
- A run that ends after its commit reached GitHub, and before its pull request is there, says which branch it left.

### Upgrading

- Take a snapshot first: the database is migrated, and the older server does not start on it.
- Upgrade the server, then run `yw self-update` on each machine and start `yw run listen` again there. An older `yw`
  goes on working without the new actions.
- A machine lets its commands be changed from the browser only when it listens with `--commands-from-browser`.
- For a member removed before the upgrade, look on GitHub yourself before you retry one of their comments or issues: yw
  did not keep their login.
- An older `yw` refuses a `run.toml` with `copy`, `[[run.clean_up]]`, `environment`, `tool_servers` or
  `[[run.extensions]]`.
- The code graphs of the team lie in a new file beside the database, `<YW_DATABASE>.code`, which needs no backup. Look at the
  free space of that disk, or name another file in `YW_CODE_DATABASE`; `off` keeps none. A proxy of your own has to let
  a body of 2 MiB through and wait 30 seconds for it.
- Every member reads every graph that is published, unless the settings of the repository name its `readers`. Name them
  before the first `yw code publish`. An older `yw` refuses a settings file with `code`.
- An older `yw` is not shown `[[recipients]]`. Once your project names some, change its settings with the new one only.
- A pull request whose branch names an item by its number is now recorded on your claim by itself.
- `yw-server admin member remove` no longer removes the only admin of a project, and a new token for an admin withdraws
  the invitations they made.

## 0.9.1 (2026-12-29)

### Fixed

- A conversation in the Inbox is shown whole again. Since 0.8.0 its messages were cut at the edge of their panel.

### Upgrading

- Upgrading the server is enough.

## 0.9.0 (2026-12-28)

### New

- **How runs work, from the browser.** Settings change who does the work of a machine's runs, what their pull requests
  look like and where they begin.
- **A list of runs.** It has names, notes, pins and an archive.
- **Labels.** A project keeps labels of its own for its items.
- **What a check came to.** `yw qa` records it, and the item and its card say it.
- **The board, ordered and narrowed.** Cards are sorted, narrowed to several people, and marked and changed several at
  once. Columns can be hidden.
- **Saved texts.** `@` and a name put a text you saved into what you write.

### Changed

- Signing in leads back to the page you were on, and Settings say who you are for the project.
- A pull request whose further work failed calls the member who runs it.

### Upgrading

- Take a snapshot first: the database is migrated, and 0.8.0 does not start on it.
- Upgrade the server before any client. Then, on each machine, let its runs end, run `yw self-update` and start
  `yw run listen` again.
- An older `yw` refuses a `run.toml` with `branch_prefix` or `template = "own"`, which the form in Settings writes.
- A row of `[[run.pipelines]]` follows the labels an item has in yw as well as those of its issue.
- Send the words you typed and did not send before the upgrade: they are not found after it.
