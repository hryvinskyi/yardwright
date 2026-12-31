//! A place to try `yw run` against a real server: the project `acme` with alice signed in, a
//! checkout of `acme/api` whose pushes go to a local remote, `refund.rs` to fix, and scripts in
//! place of the agent's program and `gh`. The scripts can end the run's process in each state, as
//! a crash or a closed laptop would.
//!
//! Each host's tests bring the script of their own program; this file names none.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;
use tempfile::TempDir;

use yw_test_server::{Person, TestServer, two_repositories};

/// The address the project knows `api` by.
pub const API_REMOTE: &str = "https://github.com/acme/api.git";

/// `gh` as far as a run uses it, keeping a pull request for each head. A file `crash-create` beside
/// it ends the run's process right after it opened one, once; `state` holds the status response.
/// Its one check, `tests`, judges the commit asked about: it refuses one whose `refund.rs` lacks the
/// word in the file `ci-wants`, and with a file `ci-flaky` the first run of it fails whatever the
/// commit holds. While a file `ci-slow` is there, the check still runs; when it says `merge`, only
/// on a merge. `comments` keeps what was said on the pull request, `title` and `body` its text. A
/// file `stop-in-log` has the run's process asked to stop while it reads a job's log, once. With a file `refuse-text` it changes no text,
/// and with `refuse-retarget` no base;
/// with `lose-text` it changes it and fails, as a connection lost before the answer came would. A
/// file `ci-advisories` adds a check `advisories` that refuses every commit but one that holds the
/// file it names, and `retargeted` holds another base the pull request was given. With a file
/// `ci-breaks-with`, `tests` refuses a commit that holds the file it names. The base is brought into
/// the pull request as GitHub does it, a moment after its answer, unless a file `refuse-base` is
/// there; with a file `overtake-base` a merge somebody made on their machine lands on the branch in
/// its place, and with `typed-base` one that somebody finished in GitHub's editor, which signs it as
/// its own. With a file `base-moves` the base gets one more commit once its merge is made, and
/// `advisories` refuses every commit that is not of the base while `ci-advisories-of-work` is there.
/// What a pull request was opened against, and whether as a draft, is left in `opened`. `gh` is not
/// signed in while a file `signed-out` is there, and asks GitHub for nothing then. While a file
/// `pause-pr-read` is there, nobody is told of one pull request; `reading-pr` says that somebody asked.
/// Alice opened every pull request, or whoever the file `author-<number>` names. The branch of one is in the
/// repository that a file `fork-<number>` names, where there is one.
/// A file `crash-base` ends the run's process once the forge has taken its request, once. The merge
/// does not land while a file `base-waits` is there. No answer comes to the request to run a refused job again
/// with a file `rerun-unanswered`, and with `rerun-lost` the forge never got it either; `crash-rerun` ends the
/// run's process once it is sent, once. An issue has the labels in the file
/// `labels-<number>`, a line each, whatever repository it is of; GitHub knows none without that file.
const GH: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
if [ "$1 $2" = 'auth token' ]; then [ ! -f "$here/signed-out" ]; exit; fi
if [ -f "$here/signed-out" ]; then echo 'To get started with GitHub CLI, please run:  gh auth login' >&2; exit 4; fi
[ "$1 $2" = 'api --method' ] || exit 2
method=$3
shift 3
endpoint=
while [ "$#" -gt 0 ]; do
  case "$1" in
    repos/*|user) endpoint=$1 ;;
    --raw-field)
      shift
      case "$1" in
        head=*) head=${1#head=} ;;
        base=*) base=${1#base=} ;;
        title=*) title=${1#title=} ;;
        body=*) [ "$method" = PATCH ] && [ -f "$here/refuse-text" ] || printf '%s' "${1#body=}" > "$here/body" ;;
      esac ;;
    --field)
      shift
      [ "$1" != draft=true ] || draft=true ;;
  esac
  shift
done
echo "$method $endpoint" >> "$here/forge-calls"
answer() { printf 'HTTP/2 %s\r\n\r\n%s' "$1" "$2"; }
at_remote() { /usr/bin/git --git-dir="$(dirname "$here")/remote.git" "$@"; }
reply() {
  printf '{"number":%s,"state":"%s","merged_at":%s,"user":{"login":"%s"},"base":{"ref":"%s","repo":{"full_name":"acme/api","default_branch":"main"}},"head":{"ref":"%s","sha":"%s","repo":{"full_name":"%s"}},"title":"%s","body":"%s"}' "$n" "${state:-open}" "${merged:-null}" "$(cat "$here/author-$n" 2>/dev/null || echo alice)" "${base:-main}" "${head:-work}" "${sha:-}" "$(cat "$here/fork-$n" 2>/dev/null || echo acme/api)" "$(cat "$here/title" 2>/dev/null)" "$(sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' "$here/body" 2>/dev/null | awk '{printf "%s\\n", $0}')"
}
load_state() {
  case "$(cat "$here/state" 2>/dev/null)" in
    MERGED) state=closed; merged='"2025-01-02T03:04:05Z"' ;;
    CLOSED) state=closed ;;
  esac
}
mkdir -p "$here/prs"
case "$method $endpoint" in
"GET repos/acme/api/pulls?state=open&sort=updated&"*)
  load_state
  base=$(cat "$here/retargeted" 2>/dev/null || cut -d' ' -f1 "$here/opened" 2>/dev/null)
  printf 'HTTP/2 200 OK\r\n\r\n['
  before=
  for file in "$here"/prs/*; do
    [ -f "$file" ] && [ -z "$state" ] || continue
    n=$(cut -d' ' -f1 "$file")
    head=$(basename "$file" | sed 's|_|/|g')
    sha=$(at_remote rev-parse --verify --quiet "refs/heads/$head" || cut -d' ' -f2 "$file")
    printf '%s' "$before"
    reply
    before=,
  done
  printf ']' ;;
"GET repos/acme/api/pulls?"*)
  if [ -f "$here/crash-before-push" ]; then
    rm "$here/crash-before-push"; kill -9 $PPID; exit 1
  fi
  qualified=${endpoint#*head=}
  head=$(printf '%s' "${qualified%%&*}" | sed -e 's/^acme%3A//' -e 's/%2F/\//g')
  base=${endpoint#*base=}
  base=$(printf '%s' "${base%%&*}" | sed 's/%2F/\//g')
  file="$here/prs/$(printf '%s' "$head" | tr / _)"
  goes_into=$(cat "$here/retargeted" 2>/dev/null || cut -d' ' -f1 "$here/opened" 2>/dev/null)
  printf 'HTTP/2 200 OK\r\n\r\n'
  if [ -f "$file" ] && [ "${goes_into:-$base}" = "$base" ]; then
    n=$(cut -d' ' -f1 "$file")
    sha=$(at_remote rev-parse --verify --quiet "refs/heads/$head" || cut -d' ' -f2 "$file")
    case "$endpoint" in *state=all*) load_state ;; esac
    printf '['; reply; printf ']'
  else echo '[]'; fi ;;
"POST repos/acme/api/pulls")
  if [ -f "$here/refuse-create" ]; then
    printf 'HTTP/2 403 Forbidden\r\n\r\n{"message":"private fixture"}'
    exit 1
  fi
  if [ -f "$here/crash-before-create-reply" ]; then rm "$here/crash-before-create-reply"; kill -9 $PPID; exit 1; fi
  file="$here/prs/$(printf '%s' "$head" | tr / _)"
  n=$(( $(ls "$here/prs" | wc -l) + 7 ))
  sha=$(/usr/bin/git --git-dir="$(dirname "$here")/remote.git" rev-parse "refs/heads/$head")
  printf '%s %s\n' "$n" "$sha" > "$file"
  printf '%s' "$title" > "$here/title"
  printf '%s %s' "$base" "${draft:-ready}" > "$here/opened"
  echo create >> "$here/creates"
  if [ -f "$here/crash-create" ]; then rm "$here/crash-create"; kill -9 $PPID; exit 1; fi
  printf 'HTTP/2 201 Created\r\n\r\n'
  reply ;;
"GET repos/acme/api/pulls/"*)
  if [ -f "$here/pause-pr-read" ]; then
    touch "$here/reading-pr"
    while [ -f "$here/pause-pr-read" ]; do sleep .05; done
  fi
  n=${endpoint##*/}
  for file in "$here"/prs/*; do
    if [ "$(cut -d' ' -f1 "$file")" = "$n" ]; then
      head=$(basename "$file" | sed 's|_|/|g')
      sha=$(at_remote rev-parse --verify --quiet "refs/heads/$head" || cut -d' ' -f2 "$file")
      break
    fi
  done
  load_state
  base=$(cat "$here/retargeted" 2>/dev/null || cut -d' ' -f1 "$here/opened" 2>/dev/null)
  if [ -f "$here/base-comes" ] && [ ! -f "$here/base-waits" ]; then
    at_remote update-ref "refs/heads/$head" "$(cat "$here/base-comes")"; rm "$here/base-comes"
  fi
  printf 'HTTP/2 200 OK\r\n\r\n'
  reply ;;
"GET repos/acme/api/commits/"*"/check-runs?"*)
  sha=${endpoint#*/commits/}; sha=${sha%%/*}
  id=$(( 100 + $(cat "$here/reruns" 2>/dev/null | wc -l) ))
  conclusion=success
  if [ -f "$here/ci-wants" ] && ! at_remote show "$sha:refund.rs" | grep -q "$(cat "$here/ci-wants")"; then
    conclusion=failure
  fi
  if [ -f "$here/ci-flaky" ] && [ "$id" = 100 ]; then conclusion=$(cat "$here/ci-flaky"); fi
  if [ -f "$here/ci-breaks-with" ] && at_remote cat-file -e "$sha:$(cat "$here/ci-breaks-with")"; then conclusion=failure; fi
  if [ -f "$here/ci-slow" ] && { [ ! -s "$here/ci-slow" ] || at_remote rev-parse -q --verify "$sha^2" > /dev/null; }; then
    touch "$here/ci-asked"
    answer '200 OK' '{"check_runs":[{"id":100,"name":"tests","status":"in_progress","conclusion":null}]}'
    exit 0
  fi
  more=
  if [ -f "$here/ci-advisories" ]; then
    advisories=failure
    if [ -s "$here/ci-advisories" ] && at_remote cat-file -e "$sha:$(cat "$here/ci-advisories")"; then advisories=success; fi
    if [ -f "$here/ci-advisories-of-work" ] && ! at_remote merge-base --is-ancestor "$sha" main; then advisories=failure; fi
    more=',{"id":900,"name":"advisories","status":"completed","conclusion":"'$advisories'"}'
  fi
  answer '200 OK' "{\"check_runs\":[{\"id\":$id,\"name\":\"tests\",\"status\":\"completed\",\"conclusion\":\"$conclusion\",\"details_url\":\"https://github.com/acme/api/actions/runs/31/job/$id\",\"app\":{\"slug\":\"github-actions\"}}$more]}" ;;
"GET repos/acme/api/commits/"*"/status?"*) answer '200 OK' '{"statuses":[]}' ;;
"GET repos/acme/api/actions/jobs/"*)
  if [ -f "$here/stop-in-log" ]; then rm "$here/stop-in-log"; kill -TERM $PPID; fi
  answer '200 OK' "2026-01-02T03:04:05.1234567Z the refund leaves no $(cat "$here/ci-wants" 2>/dev/null)
2026-01-02T03:04:06.1234567Z ##[error]Process completed with exit code 1." ;;
"POST repos/acme/api/actions/runs/31/rerun-failed-jobs")
  [ -f "$here/rerun-lost" ] || echo again >> "$here/reruns"
  if [ -f "$here/crash-rerun" ]; then rm "$here/crash-rerun"; kill -9 $PPID; exit 1; fi
  if [ -f "$here/rerun-lost" ] || [ -f "$here/rerun-unanswered" ]; then exit 1; fi
  answer '201 Created' '{}' ;;
"GET repos/acme/api/actions/runs/31") answer '200 OK' '{"status":"completed"}' ;;
"GET repos/acme/api/compare/"*)
  range=${endpoint#*/compare/}; range=${range%%\?*}
  if at_remote merge-base --is-ancestor "${range%%...*}" "${range##*...}"; then answer '200 OK' '{"status":"ahead"}'
  else answer '200 OK' '{"status":"diverged"}'; fi ;;
"GET repos/acme/api/git/ref/heads/"*)
  sha=$(at_remote rev-parse --verify --quiet "refs/heads/${endpoint#*/heads/}") || { answer '404 Not Found' '{}'; exit 1; }
  answer '200 OK' "{\"object\":{\"sha\":\"$sha\"}}" ;;
"GET repos/acme/api/git/commits/"*)
  parents=$(at_remote log -1 --format=%P "${endpoint##*/}" | tr ' ' '\n' | sed 's/.*/{"sha":"&"}/' | paste -sd, -)
  committer=$(at_remote log -1 --format=%ce "${endpoint##*/}")
  verified=false; [ "$committer" != noreply@github.com ] || verified=true
  answer '200 OK' "{\"parents\":[$parents],\"committer\":{\"email\":\"$committer\"},\"verification\":{\"verified\":$verified}}" ;;
"PUT repos/acme/api/pulls/"*"/update-branch")
  head=$(basename "$(ls "$here"/prs/*)" | sed 's|_|/|g')
  old=$(at_remote rev-parse "refs/heads/$head")
  if [ -f "$here/refuse-base" ] || [ "$(cat)" != "{\"expected_head_sha\":\"$old\"}" ]; then answer '422 Unprocessable' '{}'; exit 1; fi
  committer=noreply@github.com
  [ ! -f "$here/overtake-base" ] || committer=bob@example.com
  export GIT_AUTHOR_NAME=Alice GIT_AUTHOR_EMAIL=alice@example.com GIT_COMMITTER_NAME=Somebody GIT_COMMITTER_EMAIL=$committer
  tree=$(at_remote merge-tree --write-tree "$old" main)
  if [ -f "$here/typed-base" ]; then
    typed=$(echo 'typed by hand' | at_remote hash-object -w --stdin)
    tree=$({ at_remote ls-tree "$tree"; printf '100644 blob %s\ttyped.txt\n' "$typed"; } | at_remote mktree)
  fi
  new=$(at_remote commit-tree -p "$old" -p main -m 'Merge main' "$tree")
  if [ -f "$here/base-moves" ]; then
    rm "$here/base-moves"
    at_remote update-ref refs/heads/main "$(at_remote commit-tree -p main -m 'Move on' 'main^{tree}')"
  fi
  echo "$new" > "$here/base-comes"
  if [ -f "$here/crash-base" ]; then rm "$here/crash-base"; kill -9 $PPID; exit 1; fi
  answer '202 Accepted' '{}' ;;
"PATCH repos/acme/api/pulls/"*)
  if [ -n "$base" ]; then
    if [ -f "$here/refuse-retarget" ]; then answer '422 Unprocessable' '{}'; exit 1; fi
    if [ -f "$here/crash-before-retarget" ]; then rm "$here/crash-before-retarget"; kill -9 $PPID; exit 1; fi
    printf '%s' "$base" > "$here/retargeted"
    n=${endpoint##*/}; head=$(basename "$(grep -l "^$n " "$here"/prs/*)" | sed 's|_|/|g'); sha=$(at_remote rev-parse "refs/heads/$head")
    printf 'HTTP/2 200 OK\r\n\r\n'
    reply
    exit 0
  fi
  if [ -f "$here/refuse-text" ]; then answer '502 Bad Gateway' '{}'; exit 1; fi
  printf '%s' "$title" > "$here/title"
  if [ -f "$here/lose-text" ]; then exit 1; fi
  answer '200 OK' '{}' ;;
"GET user") answer '200 OK' '{"login":"alice"}' ;;
"GET repos/acme/api/issues/7/comments?"*)
  answer '200 OK' "[$(sed 's/.*/{"body":"&","user":{"login":"alice"}}/' "$here/comments" 2>/dev/null | paste -sd, -)]" ;;
"POST repos/acme/api/issues/7/comments")
  if [ -f "$here/refuse-comment" ]; then answer '403 Forbidden' '{}'; exit 1; fi
  said=$(cat | sed 's/^{"body":"\(.*\)"}$/\1/')
  echo "$said" >> "$here/comments"
  answer '201 Created' "{\"body\":\"$said\",\"user\":{\"login\":\"alice\"}}" ;;
"GET repos/acme/api/labels/factory")
  if [ -f "$here/missing-label" ]; then printf 'HTTP/2 404 Not Found\r\n\r\n{}'; exit 1; fi
  printf 'HTTP/2 200 OK\r\n\r\n{"name":"factory"}' ;;
"POST repos/acme/api/issues/7/labels")
  [ "$(cat)" = '{"labels":["factory"]}' ] || exit 2
  if [ -f "$here/refuse-label" ]; then printf 'HTTP/2 403 Forbidden\r\n\r\n{}'; exit 1; fi
  echo factory >> "$here/labels-added"
  printf 'HTTP/2 200 OK\r\n\r\n[{"name":"existing"},{"name":"factory"}]' ;;
"GET repos/acme/api/issues/31"|"GET repos/acme/api/issues/32")
  printf 'HTTP/2 200 OK\r\n\r\n{"number":%s}' "${endpoint##*/}" ;;
"GET repos/"*"/issues/"*)
  n=${endpoint##*/}
  if [ ! -f "$here/labels-$n" ]; then answer '404 Not Found' '{}'; exit 1; fi
  answer '200 OK' "{\"number\":$n,\"labels\":[$(sed 's/.*/{"name":"&"}/' "$here/labels-$n" | paste -sd, -)]}" ;;
*) exit 2 ;;
esac
"#;

/// Gives only the lab's local bare push destination a REST identity, and says it is the version in a
/// file `git-version` where there is one. All git operations
/// still run with real git, including resolving every push URL before substituting the fixture. The
/// settings given before a command reach it through the environment, so every command stands at the
/// same place.
const GIT: &str = r#"#!/bin/sh
if [ "$1" = -c ]; then
  GIT_CONFIG_COUNT=0
  while [ "$1" = -c ]; do
    export "GIT_CONFIG_KEY_$GIT_CONFIG_COUNT=${2%%=*}" "GIT_CONFIG_VALUE_$GIT_CONFIG_COUNT=${2#*=}"
    GIT_CONFIG_COUNT=$((GIT_CONFIG_COUNT + 1))
    shift 2
  done
  export GIT_CONFIG_COUNT
fi
if [ "$1" = -C ] && [ "$3 $4 $5 $6" = 'remote get-url --push --all' ]; then
  here=$(cd "$(dirname "$0")" && pwd)
  target=$(/usr/bin/git "$@") || exit "$?"
  if [ "$target" = "$(dirname "$here")/remote.git" ]; then
    printf 'https://github.com/acme/api.git\n'
  else
    printf '%s\n' "$target"
  fi
elif [ "$1" = -C ] && [ "$3 $4" = 'ls-remote --heads' ]; then
  here=$(cd "$(dirname "$0")" && pwd)
  exec /usr/bin/git -C "$2" ls-remote --heads --refs "$(dirname "$here")/remote.git"
elif [ "$1" = -C ] && [ "$3" = ls-remote ] && [ "$4" != --get-url ]; then
  here=$(cd "$(dirname "$0")" && pwd)
  if [ -f "$here/pause-remote-git" ]; then
    touch "$here/remote-git-started"
    sleep 4
  fi
  checkout=$2
  shift 6
  for ref do :; done
  if [ "$#" = 2 ]; then
    printf '%s %s\n' "$1" "$2" >> "$here/paired-refs"
  fi
  result=$(/usr/bin/git -C "$checkout" ls-remote --refs "$(dirname "$here")/remote.git" "$@") || exit "$?"
  case "$ref" in refs/heads/alice/*)
    if [ -n "$result" ] && [ -f "$here/block-create-checkpoint" ]; then
      rm "$here/block-create-checkpoint"
      journal=$(find "$(dirname "$here")/alice/state/runs" -name run.json -type f | head -n1)
      mv "$journal" "$journal.saved" && mkdir "$journal" || exit 2
      printf '%s' "$journal" > "$here/blocked-journal"
    fi ;;
  esac
  printf '%s' "$result"
elif [ "$1" = --version ] && [ -f "$(dirname "$0")/git-version" ]; then
  cat "$(dirname "$0")/git-version"
elif [ "$1" = -C ] && [ "$3" = fetch ] && [ "$6" = --no-write-fetch-head ]; then
  here=$(cd "$(dirname "$0")" && pwd)
  exec /usr/bin/git -C "$2" fetch --quiet --no-tags --no-write-fetch-head -- "$(dirname "$here")/remote.git" "$9"
else
  exec /usr/bin/git "$@"
fi
"#;

/// The program a run starts, as a test gives it.
pub struct Program<'a> {
    /// Its name in `run.toml`.
    pub name: &'a str,
    /// The command a run starts.
    pub command: &'a str,
    /// Its script, where `@YW@` stands for the path of `yw`. It counts its calls in
    /// `<implement|review>-count` beside it, and adds a line naming each to `<command>-calls`.
    pub script: &'a str,
}

pub struct Lab {
    pub server: TestServer,
    pub alice: Person,
    pub root: TempDir,
    pub api: PathBuf,
    pub bin: PathBuf,
}

impl Lab {
    /// The lab, with `programs` installed, `run.toml` naming the first to implement and checking
    /// for the fix unless `checked` is false. A file `crash-check` beside the scripts ends the run's
    /// process in its check, once.
    pub fn new(programs: &[Program<'_>], checked: bool) -> Self {
        Self::on(TestServer::start().unwrap(), programs, checked)
    }

    /// The lab with the named server fixture.
    pub fn on(server: TestServer, programs: &[Program<'_>], checked: bool) -> Self {
        Self::at(tempfile::tempdir().unwrap(), server, programs, checked)
    }

    /// The same, in the folder `root`.
    pub fn at(root: TempDir, server: TestServer, programs: &[Program<'_>], checked: bool) -> Self {
        let alice = server.project("acme", "alice").unwrap();
        server.settings(&alice, two_repositories()).unwrap();
        let api = root.path().join("api");
        let bin = root.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        let lab = Self {
            server,
            alice,
            root,
            api,
            bin,
        };
        lab.sign_in();
        lab.checkout();
        let scripts = programs
            .iter()
            .map(|program| {
                let script = program.script.replace("@YW@", env!("CARGO_BIN_EXE_yw"));
                (program.command, script)
            })
            .chain([("gh", GH.to_owned()), ("git", GIT.to_owned())]);
        for (name, script) in scripts {
            fs::write(lab.bin.join(name), script).unwrap();
            let made = Command::new("chmod")
                .arg("+x")
                .arg(lab.bin.join(name))
                .status()
                .unwrap();
            assert!(made.success());
        }
        if checked {
            let crash = lab.bin.join("crash-check");
            write(
                &lab.api,
                ".git/yw/run.toml",
                &format!(
                    "[run]\nbase = \"main\"\nimplementer = \"{1}\"\n[[run.checks]]\nname = \"tests\"\ncommand = \"if [ -f {0} ]; then rm {0}; kill -9 $PPID; fi; grep -q skip_zero refund.rs\"\n",
                    crash.display(),
                    programs.first().map_or("", |program| program.name)
                ),
            );
        }
        lab
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("alice")
    }

    fn sign_in(&self) {
        let mut login = self
            .process_in(self.root.path(), &["login", "--server", &self.server.url()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(mut input) = login.stdin.take() {
            writeln!(input, "{}", self.alice.token).unwrap();
        }
        let out = login.wait_with_output().unwrap();
        assert!(out.status.success(), "{}", text(&out.stderr));
    }

    fn checkout(&self) {
        fs::create_dir_all(&self.api).unwrap();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.name", "Alice"],
            &["config", "user.email", "alice@example.com"],
            &["config", "commit.gpgsign", "false"],
            &["config", "maintenance.auto", "false"],
            &["remote", "add", "origin", API_REMOTE],
        ] {
            git(&self.api, args);
        }
        let config = format!(
            "server = \"{}\"\nproject = \"acme\"\nrepo = \"api\"\n",
            self.server.url()
        );
        write(&self.api, ".yw.toml", &config);
        write(&self.api, "refund.rs", "fn refund() { charge() }\n");
        git(&self.api, &["add", "-A"]);
        git(&self.api, &["commit", "-q", "-m", "refund"]);
        let remote = self.remote();
        git(
            self.root.path(),
            &[
                "init",
                "-q",
                "--bare",
                "-b",
                "main",
                &remote.to_string_lossy(),
            ],
        );
        git(&self.api, &["config", &self.push_rewrite(), API_REMOTE]);
        git(&self.api, &["push", remote.to_str().unwrap(), "main:main"]);
    }

    /// The remote the checkout's pushes go to.
    pub fn remote(&self) -> PathBuf {
        self.root.path().join("remote.git")
    }

    /// The setting that sends the checkout's pushes to [`Lab::remote`].
    pub fn push_rewrite(&self) -> String {
        format!("url.{}.pushInsteadOf", self.remote().display())
    }

    /// `yw` as alice in the checkout, with nothing of the test's environment: the scripts and the
    /// system's own commands are all its path holds, so no program installed on the machine runs.
    pub fn process(&self, args: &[&str]) -> Command {
        self.process_in(&self.api, args)
    }

    fn process_in(&self, cwd: &Path, args: &[&str]) -> Command {
        let home = self.home();
        let path = format!("{}:/usr/bin:/bin", self.bin.display());
        let mut command = Command::new(env!("CARGO_BIN_EXE_yw"));
        command
            .current_dir(cwd)
            .env_clear()
            .env("PATH", path)
            .env("HOME", &home)
            .env("YW_CONFIG_DIR", home.join("config"))
            .env("YW_STATE_DIR", home.join("state"))
            .args(args);
        command
    }

    pub fn yw(&self, args: &[&str]) -> Output {
        self.process(args).output().unwrap()
    }

    /// A new item `gh:acme/api#<number>`.
    pub fn item(&self, number: u32, title: &str) -> String {
        let reference = format!("gh:acme/api#{number}");
        let created = self.yw(&["new", &reference, "--title", title]);
        assert!(created.status.success(), "{}", text(&created.stderr));
        reference
    }

    pub fn item_json(&self, reference: &str) -> Value {
        let out = self.yw(&["item", reference, "--json"]);
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("not JSON: {}", text(&out.stdout)))
    }

    /// The branch of a run of `reference`.
    pub fn branch(&self, reference: &str) -> String {
        let id = self.item_json(reference)["item"]["id"].to_string();
        format!("alice/{id}-work")
    }

    /// The run's key, from the first line `yw run` printed.
    pub fn key(output: &Output) -> String {
        Self::key_in(&text(&output.stdout))
    }

    pub fn key_in(line: &str) -> String {
        line.split_whitespace()
            .nth(1)
            .unwrap_or_default()
            .to_owned()
    }

    /// How often the program was started for `what`, `implement` or `review`.
    pub fn calls(&self, what: &str) -> u32 {
        fs::read_to_string(self.bin.join(format!("{what}-count")))
            .map(|count| count.trim().parse().unwrap_or(0))
            .unwrap_or(0)
    }

    /// What `command` was started for, in order, a line each.
    pub fn calls_of(&self, command: &str) -> String {
        fs::read_to_string(self.bin.join(format!("{command}-calls"))).unwrap_or_default()
    }

    /// How many pull requests were opened.
    pub fn creates(&self) -> usize {
        fs::read_to_string(self.bin.join("creates"))
            .unwrap_or_default()
            .lines()
            .count()
    }
}

pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", text(&out.stderr));
    text(&out.stdout)
}

pub fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, content).unwrap();
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}
