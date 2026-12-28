# AGENTS.md

Guidance for coding agents that work in this repository. `CONTRIBUTING.md` describes the layers, the rules the code
follows and the gates of a pull request; read it before the first change.

## Commands

- `cargo check -p <crate>`: type-check one crate. It links nothing.
- `cargo check --workspace --all-targets`: find the callers after a change to a crate's public interface.
- `cargo test -p <crate> [--lib | --test <name>] [filter]`: the tests of one crate, one test program or one test. Leave
  `--workspace` out: beside it cargo ignores `-p` and builds every crate.
- `cargo clippy -p <crate> --all-targets -- -D warnings`: lint one crate.
- `cargo fmt`: format the code.
- In `web/`: `npm run typecheck`, `npm test`, `npx playwright test <spec> -g "<test>"`.

## Validation order

A full test build links more than sixty executables and writes gigabytes to the disk. Check what the change touches, and
leave the whole workspace to CI, which runs every gate on every push.

1. **While you edit,** run only the smallest `cargo check` that tells you something, after a group of edits. Leave tests
   until the change is written. The exception is one named test whose result decides what you do next, such as the
   failing test you write first.
2. **When the code is written and you have read it through,** run the tests of the crates you changed. Fix what fails,
   and run only the failed test program again until it passes.
3. **Then lint the same crates** and fix what clippy or the type check reports. Go back to the tests only when a fix
   changed what the code does.
4. **Format last,** once, after every other change.
5. **Commit and push.** Do not repeat tests or lints after formatting, and do not add a run of all gates. When CI fails,
   fix that failure as a new change.

- Run all gates of `CONTRIBUTING.md` locally only when the person you work for, or the task, asks for it. For agents,
  this order replaces a full local run before a push.
- A result stands until the code it covers changes. After a later change to source, tests, a manifest or generated code,
  repeat only the steps that the change affects. A commit message or a pull request's text changes nothing.
- A local commit is a checkpoint. It does not need to pass every check by itself.
- A subagent that reviews or verifies builds nothing. It reads the code and the results that exist, and names the test it
  wants run; the session that commits runs it. Say so in its brief.

## The build directory

- Build into `target/` only. Set no `CARGO_TARGET_DIR`, `--target-dir` or `CARGO_BUILD_BUILD_DIR`: each new directory is
  a build of everything from the start. When another build holds the lock, wait for it.
- Cargo never deletes the output of earlier builds. Run `cargo clean` after a version bump, or when `target/` slows the
  builds down, and only while no other cargo process runs.

## Code

- Name every variant of an enum of this workspace in a `match`, without `_`, so that a new variant shows every place that
  has to handle it.
- Remove a parameter nobody uses, and change its callers. Do not hide it behind a leading `_`.
- Import names at the top of the file rather than writing long paths in the code.
- Comment only what the code cannot say itself: a reason, a limit from outside, a case nobody expects. Do not retell the
  code line by line.
- A doc comment describes its own item. It does not list the callers, and the doc of a struct or an enum does not repeat
  the docs of its fields or variants.
- A comment describes the code as it is now. What you changed, and why, belongs in the commit message or the pull
  request.

## Pull requests

- Push when steps 1 to 4 are done. CI is the gate for the whole workspace and for the other systems.
- Never describe an unpublished security vulnerability in a public issue or pull request.
- The repository is public: examples, tests and messages use made-up names only.
