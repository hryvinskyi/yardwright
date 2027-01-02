# Contributing

Thank you for helping. This page is what a change has to satisfy before it is merged.

## Build

```sh
cargo build --workspace
```

The workspace is a Rust crate per layer (`domain`, `app`, `store-sqlite`, `server`, `client`, `agent-host`, the `host-*`
adapters, `cli`) and a small browser bundle under `web/`, embedded in the server at compile time. Blocks beside the layers
know nothing of yw: `settings-text` changes the text of a settings file and keeps the rest of it as it was, `supervise`
holds a program to its time and ends it with everything it started. `extension` holds the manifest of a program that is
plugged in and what it is asked and answers, and `extension-host` finds such a program on the machine and calls it.
`extension-kit` is what the author of such a program writes it with, and `check-headers` is one, which finds files
without an allowed licence. `extension-module` runs a WebAssembly module that may read the folders it is given and
nothing else. `extension-stand` tries such a program on the cases of its author, and by the rules that every one keeps.
`candidate` orders changes that go out together and finds the fewest that cause a failure; what joins them and runs the
checks is given to it. It also leads the publication of an approved one, asking for it once at most in a run, through a
program and a record that are given to it as well. `comparison` counts what several configurations made of the same
tasks. `discovery` says what a project consists of and which commands judge it, by the names and texts of its files that
are given to it. `notes` reads a Markdown document as its paragraphs, links and generated regions, each with its place,
and puts two changes of one text together. `note-index` finds the sections of documents by their words, by the names in
them and by vectors that are given to it, and keeps each shelf of them apart. `text-history` keeps an earlier text as
what makes it of a later one. `joint-text` keeps a text in step between the people who change it at the same time.
`knowledge` stands on `app` beside the server: its use cases find the notes of a project and keep their index as the
notes are. The toolchain is the current stable one (`rust-toolchain.toml`).

`yw secret` has three crates of its own. `secret` holds its model, ports and use cases; `secret-host` is its host process,
`yw-secretd`; `secret-macos` holds the keychain and the windows, and is empty on other systems. On a Mac the workspace
needs Apple's command line tools (`xcode-select --install`), since a library of `secret-macos` is built with Swift. Where
that build does not find the system's headers, set `SDKROOT="$(xcrun --show-sdk-path)"`, as CI does.

## While you work

Build and test the crates you change, and run the gates below once, when the change is finished:

```sh
cargo check -p yw-app                       # after an edit
cargo test -p yw-app --lib claims::         # the tests of a change, by crate, target and name
cargo check --workspace --all-targets       # after a change to a crate's public interface: finds its callers
```

A test build of the whole workspace links more than sixty executables and writes gigabytes; one crate's links a few. Leave
`--workspace` out of a narrow run: beside it cargo ignores `-p`. The two builds share nearly everything, so a narrow run
leaves no second copy behind.

Cargo never deletes the output of earlier builds, and each version of the workspace adds a set of its own. Run
`cargo clean` after a version bump, or when builds slow down, rather than building into a second directory.

## The gates

Every one of these passes before a pull request is merged; CI runs them on every push.

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
scripts/check-domain-deps.sh
scripts/check-host-names.sh
scripts/check-clean.sh
cargo xtask integrations --check
cargo xtask layers
cargo xtask surface --check
cargo xtask release-notes          # what CHANGELOG.md says of the workspace's version
cargo run -p yw -- ratchet --base origin/main
npm --prefix web ci
npm --prefix web run typecheck
npm --prefix web run texts          # each text of the scripts is in each language
npm --prefix web test
npm --prefix web run vendor        # rebuilds web/src/preact.js; it must not change
cargo build -p yw -p yw-server && cargo test -p yw-e2e
npm --prefix web exec playwright install chromium   # once
npm --prefix web run e2e
```

- `scripts/check-domain-deps.sh` keeps the inner layers from importing outer ones.
- `scripts/check-host-names.sh` keeps agent hosts' names out of the core crates and docs, apart from the adapters, the
  integrations, `README.md` and `docs/hosts.md`.
- `scripts/check-clean.sh` fails when a word from a maintainers' list appears in the tree or in the history. Its list is
  not in the repository, so a contributor cannot run it; CI runs it with the list as a secret.
- `cargo xtask integrations --check` verifies that the agents' workflow text, rendered from `docs/agent-workflow.md`
  into every integration, matches its source. Change the source and run `cargo xtask integrations`.
- `cargo xtask layers` holds each crate to its row in `xtask/layers.toml`, which names the crates of the workspace it is
  built from. A new edge between two crates is a new name in a row, so it is seen in the review.
- `cargo xtask surface --check` compares the code with `docs/surface.txt`: the keys of `run.toml`, of `release.toml`, of
  `comparison.toml` and of a pipeline's file, what a command that lists changes prints, the manifest of an extension,
  the cases it is tried on and what it is asked and answers, the routes of the API with the keys each takes, the keys of
  its answers and the codes of its refusals, the tools of agents with their inputs, and the exit statuses of `yw`. When
  it fails, read the lines it names. A line that goes away, a key that becomes required, or a key of an answer that may
  now be absent or null, breaks a file or a program somebody has. Then run `cargo xtask surface` and commit the file
  with the change. An answer of a route is a type that derives `Serialize`: the check refuses `json!` in the routes,
  whose keys it cannot read. The same command renders `docs/run-settings.md`, `docs/release-settings.md` and
  `docs/comparison-settings.md`, the pages of every key of `run.toml`, `release.toml` and `comparison.toml`, from the
  doc comments of the types each file is read into. Say there what a person has to know to write the key, its bounds and
  what holds without it: a key without a doc comment is refused. It renders the JSON Schemas in `docs/schemas/` as well,
  from the types that yw reads the files and the answers of an extension into; a rule of theirs that no type shows is
  said in the doc comment of the key.
- `cargo xtask release-notes` prints what [the changelog](#the-changelog) says of the workspace's version, and fails
  when it says nothing.
- `yw ratchet` refuses a change that raises a count of `.yw-ratchet.toml`, by the rules of the commit the change starts
  from. See [Keep a count from growing](docs/ratchet.md).
- `tests/e2e/` runs the built `yw-server` and `yw` as separate processes on an ephemeral port with a temporary database
  and a home of their own for each member (races between two claimants, the guard's hooks, a project over two
  repositories). `web/e2e/` drives the pages in Chromium with Playwright against the same binary (`YW_SERVER_BIN`
  names another build) and fails a test when the page reports a content security policy violation. Both run in CI in
  the `e2e` job; `cargo test --workspace` also runs the first.
- The scripts have tests of their own under `scripts/tests/`, run in CI. The install script's test signs its
  releases with a key it makes, so it needs [minisign](https://jedisct1.github.io/minisign/) installed.
  `extension-guide.test.sh <yw>` takes the samples of "Your first check" and "Write it in Rust" out of
  `docs/extensions.md`, runs them and compares what they print with the guide. It needs `python3` and
  `rustup target add wasm32-wasip1`, and on macOS a `TMPDIR` that is not on a RAM disk.
- `deploy/` is validated in CI: every Caddyfile with `caddy validate` in the `caddy:2` image, the compose file with
  `docker compose config`, and the image by building it and starting it. `actionlint` checks the workflows.
- `cargo bench -p yw` measures a hook on a warm cache, process start included. CI reports it and does not gate on it.

## Rules the code follows

- `unsafe` code is forbidden. `unwrap`, `expect`, `panic!`, `todo!`, `unimplemented!` and `dbg!` are denied outside
  tests. `#[allow]`, `#[expect]`, `// @ts-*` comments and `eslint-disable` do not appear in source, and no check is
  silenced to make a gate pass. `yw ratchet` holds this.
- A `match` on an enum names every variant instead of `_`, so that a new variant shows every place that has to handle it.
  Where one variant of many matters, `if let`, `let … else` or `matches!` says so. A text is cut with `split_at`,
  `split_once`, `strip_prefix` or `get`, never by an index in brackets, which panics inside a letter. A number that may
  not fit where it goes is converted with `try_from`, not with `as`, which cuts it without a word. Clippy denies the
  three outside tests, and each crate root turns the lints on; a new crate does the same.
- Errors are a `thiserror` enum per crate. The server maps them to `{ "error": { "code", "message" } }` with a stable
  snake_case `code` and an English sentence for the person reading it: never an internal error's text, a SQL message,
  a path or a type name. Details go to the log.
- Time and randomness are ports (`Clock`, `IdGen`, `TokenGenerator`). Nothing in `domain`, `app` or `run` reads the
  system clock, and nothing in `domain` or `app` the random number generator. The `clippy.toml` of each of the three
  crates refuses the clock. Clippy reads the nearest such file only, so they repeat the settings of the root's.
- Behaviour that varies by kind is dispatched through a registry or a trait, not a `match` on the kind in the caller.
- Comments describe the unit they annotate. They do not refer to tickets, plans or other people's work.
- Tests come at two levels: unit tests, which are pure and do no I/O, and integration tests through the real wiring: a
  real SQLite file in a temporary directory, the real router driven with `tower::ServiceExt::oneshot`, a spawned binary
  for end to end. There is no mocked database. A test runs code; it does not read a source or configuration file and
  assert its text.
- The web bundle is plain modules with typed boundaries (`tsc --noEmit` over JSDoc), tested with `node --test`. The
  views of the Kanban board use Preact without a build step: `web/src/preact.js` is generated from the pinned package by
  `npm --prefix web run vendor` and committed, because the server's image is built without Node. CI fails when the file
  is not what the package builds.

### The help of the pages

`docs/guide/*.md` is the help at `/ui/help`, built into the server. Its reader uses the pages in a browser: name each
button as the page does, and change the text with the page it describes. When a picture shows a screen you changed, draw
the pictures again and look at them:

```sh
cargo build -p yw-server
npm --prefix web run guide:pictures   # writes docs/guide/images
```

### The language of the pages

The code and the templates hold the English text, and each other language a table by it: `web/src/texts-uk*.js` for the
scripts and `crates/server/src/ui/language/ukrainian/` for what the server draws. A text whose English changed is a
text without a translation, so change the table with it.

- In a script, `tr('Runs on {host}', { host })` from `translate.js` gives the text in the language of the page.
  `trCount` takes an amount, `trWith` a value that is drawn rather than written, and `trOf` tells two uses of one
  English word apart. Write the text out in the call: `npm --prefix web run texts` finds it there, and names those that
  a table lacks, those that no script holds, and those that stand in a script without `tr`. A text that is the same in
  every language, like what an agent is told, stands in `web/texts/stays.js`. Words in small letters alone, like
  `no pool`, are taken for names of classes, so look for those yourself.
- In a template or in the server's code, `tr!("Runs on {host}", host = host)` does the same in the language of the
  request that is being answered, and does not compile when a table lacks the text. `tr_count!` takes an amount,
  `tr_pieces!` a value that is drawn rather than written, and `tr_of!` tells two uses of one English word apart.
- A refusal is an error of `yw-app` or `yw-domain`, whose own text is the English one. Its Ukrainian sentence stands in
  `ukrainian/refusals/`, by the variant, and that of a rule for a field in `ukrainian/rules.rs`. A new variant does not
  compile until it has a sentence there, or `None` when only a command, an agent or the operator meets it. The answers
  of `/v1` stay English.
- A word that a script compares, like the state of a pull request, stays a code in what the server sends; the server
  sends the words of it beside the code.
- Say a whole sentence in one call. A sentence put together from pieces cannot be said in another language.
- Commands, codes, what people and agents write, the help and the change log are not translated.

### Environment variables

Edition 2024 makes `std::env::set_var` an `unsafe fn`, so no code or test sets environment variables in-process. Every
configuration parser is a pure function over an injected lookup (`impl Fn(&str) -> Option<String>`): binaries pass
`std::env::var`, and tests pass a map. A test of the command line sets variables on the child process
(`assert_cmd`'s `.env()`), never on its own.

### Dependencies

Add a dependency with `cargo add <crate>`, which takes the latest stable version, not a version written from memory.
`cargo deny check` must pass: licences from the allowed list, no advisory, no yanked crate.

## The changelog

`CHANGELOG.md` tells the people who use yw what a release brings them. The server shows it at `/ui/new`, and the
release on GitHub takes its description from it.

- A change that a user notices adds a line under `## Unreleased`, in *New*, *Changed* or *Fixed*. What somebody has to
  do or know when they upgrade goes under *Upgrading*. The server does not show this part.
- The commit that raises the workspace's version renames that heading to the version and the day, as in
  `## 1.2.3 (2026-03-02)`. Without such a heading CI and the release workflow fail.
- The page draws headings, paragraphs, lists of one level, blocks of code, `code`, **bold** and links to `https`
  addresses. Everything else stays the text it is.

## Release signing

A release is published by pushing a tag `v<version>` that matches the workspace's version and the `version` of every
plugin manifest under `integrations/` (a plugin with auto-update on sees a new release only by that string). The release workflow signs the release's `SHA256SUMS` with the project's minisign key and publishes
the signature as `SHA256SUMS.minisig`; `yw self-update` installs nothing that signature does not cover. The workflow
refuses to publish when the secret is missing or its signature does not verify against `keys/release.pub`, which is
compiled into every binary and written into the released `install.sh` (`scripts/stamp-release-key.sh`), so that
script checks the same signature when minisign is installed.

Until a key is made, `keys/release.pub` holds a placeholder: builds then refuse every self-update, and no release can be
published. To make the key, once, on a trusted machine with [minisign](https://jedisct1.github.io/minisign/)
installed (`brew install minisign`, `apt install minisign`):

```sh
minisign -G -W -p keys/release.pub -s yw-release.key   # -W: no password, as the workflow signs unattended
gh secret set YW_RELEASE_SIGNING_KEY < yw-release.key    # the repository secret the workflow reads
```

The workflow reads `DIBS_RELEASE_SIGNING_KEY` when `YW_RELEASE_SIGNING_KEY` is not set. Commit the new
`keys/release.pub`. Store `yw-release.key` in the maintainers' password manager, then delete the file from the machine;
nothing else needs it. Binaries built before the commit trust no key and update only through the install scripts.

Replacing the key (it leaked, or its holder left) is the same two commands and a commit. Binaries built with the old
key refuse every release signed with the new one, so announce that each member reinstalls with the install script once.

## A public repository

Anything committed here is public. Examples, fixtures, tests, documentation and commit messages use made-up names:
`example.com` hosts, `acme/widgets#42` references, areas such as `billing` and `search`, members such as `alice` and
`bob`. They do not name a real organisation, person or internal system.

## Pull requests from forks

CI runs `scripts/check-clean.sh` with a repository secret, and GitHub does not give secrets to a workflow started by a
pull request from a fork. On a fork's pull request the check is skipped with a notice, so a green run proves less than
it does for a branch of this repository. A maintainer therefore checks a fork's pull request by hand before merging it:
run `scripts/check-clean.sh` on the branch, and read the whole diff, including the commit messages and the author
details of every commit.
