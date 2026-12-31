//! A run's work published with real git, and a script in place of `gh`.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::repo::RemoteUrl;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, StartCommit, Workplace};
use yw_run_local::{
    GhForge, Publication, PublishError, Publisher, PushEvidence, StartBranch, TreeError, TreeStart,
};

use crate::copied_files::paths;
use crate::started_trees::{bob_pushes, bring, going_on};
use crate::trees::{Bench, branch, git, key};

/// `gh` as far as publishing uses it, keeping its one pull request, and the text it was opened
/// with, in files beside it. A file
/// `refuse` makes it refuse to open one; `lose` makes it open one and then fail, as a connection
/// lost before the answer came would.
pub(crate) const GH: &str = r#"#!/bin/sh
here=$(cd "$(dirname "$0")" && pwd)
[ "$1 $2" = 'api --method' ] || exit 2
method=$3
shift 3
while [ "$#" -gt 0 ]; do
  case "$1" in
    repos/*) endpoint=$1 ;;
    --raw-field)
      shift
      case "$1" in
        head=*) head=${1#head=} ;;
        base=*) base=${1#base=} ;;
        body=*) body=${1#body=} ;;
      esac ;;
  esac
  shift
done
echo "$method $endpoint" >> "$here/calls"
reply() {
  printf '{"number":%s,"state":"open","merged_at":null,"base":{"ref":"%s","repo":{"full_name":"Acme/Widgets"}},"head":{"ref":"%s","repo":{"full_name":"%s"}}}' "$1" "$2" "$head" "$3"
}
case "$method $endpoint" in
"GET repos/acme/widgets/pulls?"*)
  if [ -f "$here/checked-pages" ]; then
    printf 'HTTP/2 200 OK\r\n\r\n'
    cat "$here/checked-pages"
    exit
  fi
  qualified=${endpoint#*head=}
  head=$(printf '%s' "${qualified%%&*}" | sed -e 's/^acme%3A//' -e 's/%2F/\//g')
  base=${endpoint#*base=}
  base=${base%%&*}
  printf 'HTTP/2 200 OK\r\n'
  if [ -f "$here/pages" ] && [ "${endpoint##*page=}" = 1 ]; then
    printf 'Link: <https://api.github.com/repos/acme/widgets/pulls?page=2>; rel="next"\r\n\r\n['
    if [ -f "$here/conflict" ]; then reply 8 "$base" "acme/widgets"; else reply 8 "$base" "another/widgets"; fi
    printf ']'
  elif [ -f "$here/open" ] && [ "$(cat "$here/open")" = "$head" ]; then
    printf '\r\n['
    reply 7 "$base" "acme/widgets"
    printf ']'
  else
    printf '\r\n[]'
  fi ;;
"GET repos/acme/widgets/commits/"*"/check-runs?"*)
  printf 'HTTP/2 200 OK\r\n\r\n{"check_runs":[]}' ;;
"GET repos/acme/widgets/commits/"*"/status?"*"&page=1")
  printf 'HTTP/2 200 OK\r\nLink: <https://api.github.com/x?page=2>; rel="next"\r\n\r\n'
  printf '{"statuses":[{"context":"lint","state":"success"}]}' ;;
"GET repos/acme/widgets/commits/"*"/status?"*)
  printf 'HTTP/2 200 OK\r\n\r\n{"statuses":[{"context":"tests","state":"failure"}]}' ;;
"POST repos/acme/widgets/pulls")
  if [ -f "$here/refuse" ]; then
    printf 'HTTP/2 503 Service Unavailable\r\n\r\n{"message":"private response"}'
    exit 1
  fi
  if [ -f "$here/wrong-base" ]; then
    printf 'HTTP/2 201 Created\r\n\r\n'
    reply 7 "wrong" "acme/widgets"
    exit
  fi
  echo "$head" > "$here/open"
  printf '%s' "$body" > "$here/body"
  if [ -f "$here/lose" ]; then echo 'connection reset by peer' >&2; exit 1; fi
  printf 'HTTP/2 201 Created\r\n\r\n'
  reply 7 "$base" "acme/widgets" ;;
*) exit 2 ;;
esac
"#;

pub(crate) fn fixture_forge(gh: &Path, checkout: &Path, base: &str) -> GhForge {
    let remote = RemoteUrl::parse("https://github.com/acme/widgets.git").unwrap();
    GhForge::for_repository(gh, checkout, &remote, base).unwrap()
}

struct Publishing {
    bench: Bench,
    gh: PathBuf,
    place: Workplace,
    known_base: RefCell<CommitSha>,
    pushed: RefCell<Option<CommitSha>>,
}

impl Publishing {
    /// A run's tree with a change in it, and a `gh` in a directory of its own.
    fn new() -> Self {
        Self::on(|bench| {
            let made = bench.trees.make(&key("r-1"), &branch(), "origin/main");
            (made.unwrap(), None)
        })
    }

    /// The same for a run that goes on in the branch of a pull request, with a commit of Bob's that a
    /// run could not make: by its message, and by the file `bobs.toml`.
    fn going_on() -> Self {
        Self::on(|bench| {
            let name = branch();
            let message = "Zero\n\nCloses: acme/widgets#71";
            let shown = bob_pushes(bench, name.as_str(), "bobs.toml", message);
            bring(bench, &name, &shown);
            let start = going_on(&name, &shown);
            let place = bench.trees.reserve(&key("r-1"), &start).unwrap();
            bench.trees.materialize(&place, &start).unwrap();
            (place, Some(shown))
        })
    }

    /// The same for a run with a branch of its own beside that of a pull request.
    fn beside() -> Self {
        Self::on(|bench| {
            let (name, bobs) = (branch(), BranchName::parse("bob/7-zero").unwrap());
            let shown = bob_pushes(bench, bobs.as_str(), "zero.rs", "Zero");
            bring(bench, &bobs, &shown);
            let start = TreeStart {
                base: "origin/main",
                branch: StartBranch::Free {
                    name: &name,
                    from: Some(&StartCommit::Shown(shown)),
                },
                is_pushed: true,
            };
            let place = bench.trees.reserve(&key("r-1"), &start).unwrap();
            bench.trees.materialize(&place, &start).unwrap();
            (place, None)
        })
    }

    /// The same in the tree that `make` makes, whose branch is at the remote where it says.
    fn on(make: impl FnOnce(&Bench) -> (Workplace, Option<CommitSha>)) -> Self {
        let bench = Bench::new();
        let tools = bench.dir.path().join("tools");
        fs::create_dir(&tools).unwrap();
        let gh = tools.join("gh");
        fs::write(&gh, GH).unwrap();
        Command::new("chmod").arg("+x").arg(&gh).status().unwrap();
        let (place, pushed) = make(&bench);
        fs::write(
            place.tree.join("refund.rs"),
            "fn refund() { skip_zero() }\n",
        )
        .unwrap();
        bench
            .trees
            .commit(&place.tree, "Skip refunds of zero")
            .unwrap();
        let known_base = RefCell::new(place.base.clone());
        Self {
            bench,
            gh,
            place,
            known_base,
            pushed: RefCell::new(pushed),
        }
    }

    fn head(&self) -> CommitSha {
        CommitSha::parse(&git(&self.place.tree, &["rev-parse", "HEAD"])).unwrap()
    }

    /// Whether the work may be published as it is there now, on the base as it was brought last.
    fn prepare(&self) -> Result<Option<CommitSha>, PublishError> {
        let place = Workplace {
            base: self.known_base.borrow().clone(),
            ..self.place.clone()
        };
        let forge = self.forge();
        let publisher = Publisher::new(&self.bench.trees, &forge);
        let onto = publisher.prepare(&place, "origin/main", &self.head())?;
        if let Some(onto) = &onto {
            self.known_base.replace(onto.clone());
        }
        Ok(onto)
    }

    /// The commit of the branch at the remote.
    fn at_the_remote(&self) -> Option<CommitSha> {
        let remote = &self.bench.trees;
        remote.remote_head("origin/main", &branch()).unwrap()
    }

    fn forge(&self) -> GhForge {
        fixture_forge(&self.gh, &self.bench.checkout, "main")
    }

    fn publish(&self) -> Result<Publication, PublishError> {
        let place = Workplace {
            base: self.known_base.borrow().clone(),
            ..self.place.clone()
        };
        let head = CommitSha::parse(&git(&place.tree, &["rev-parse", "HEAD"])).unwrap();
        let result = Publisher::new(&self.bench.trees, &self.forge()).publish(
            &place,
            "origin/main",
            PushEvidence {
                head: &head,
                expected_remote: self.pushed.borrow().as_ref(),
            },
            "Skip refunds of zero",
            "Refunds of zero are skipped.",
        );
        match &result {
            Ok(Publication::Rebased(base)) => {
                self.known_base.replace(base.clone());
            }
            Ok(Publication::Opened(_)) => {
                self.pushed.replace(Some(head));
            }
            Err(_) => {}
        }
        result
    }

    fn tool_file(&self, name: &str) -> PathBuf {
        self.gh.with_file_name(name)
    }

    fn creates(&self) -> usize {
        fs::read_to_string(self.tool_file("calls"))
            .unwrap_or_default()
            .lines()
            .filter(|call| call == &"POST repos/acme/widgets/pulls")
            .count()
    }

    /// A commit on the remote's `main` that writes `text` to `file`.
    fn base_moves(&self, file: &str, text: &str) -> String {
        fs::write(self.bench.remote.join(file), text).unwrap();
        git(&self.bench.remote, &["add", "."]);
        git(&self.bench.remote, &["commit", "-q", "-m", "Elsewhere"]);
        git(&self.bench.remote, &["rev-parse", "HEAD"])
    }
}

fn opened() -> Publication {
    Publication::Opened(PrRef::parse("acme/widgets#7").unwrap())
}

pub(crate) fn target_at(head: &str) -> yw_run::PublicationTarget {
    yw_run::PublicationTarget {
        run: key("r-1"),
        repository: "acme/widgets".to_owned(),
        base: BranchName::parse("main").unwrap(),
        branch: branch(),
        head: CommitSha::parse(head).unwrap(),
        items: Vec::new(),
        issues: Vec::new(),
        checks: 1,
        unreviewed: false,
        account: None,
        story: None,
    }
}

#[test]
fn a_check_listed_on_a_later_page_still_refuses_the_commit() {
    let publishing = Publishing::new();
    let jobs = publishing.forge().ci(&target_at(&"a".repeat(40))).unwrap();
    let checks: Vec<_> = jobs.into_iter().map(|job| job.check).collect();
    assert_eq!(yw_run::judge_ci(&checks, &[]), yw_run::CiStanding::Refused);
}

#[test]
fn checked_search_ignores_historical_commits_and_refuses_a_competing_open_pull() {
    let publishing = Publishing::new();
    let checked = "a".repeat(40);
    let old = "b".repeat(40);
    let target = target_at(&checked);
    let pull = |number, state, sha: &str| {
        serde_json::json!({
            "number": number,
            "state": state,
            "merged_at": null,
            "base": {"ref": "main", "repo": {"full_name": "acme/widgets"}},
            "head": {"ref": branch().as_str(), "sha": sha, "repo": {"full_name": "acme/widgets"}}
        })
    };
    let write = |pulls| {
        fs::write(
            publishing.tool_file("checked-pages"),
            serde_json::to_string(&pulls).unwrap(),
        )
        .unwrap();
    };
    let forge = publishing.forge();
    let historical = pull(8, "closed", &old);
    write(vec![historical.clone(), pull(7, "open", &checked)]);
    assert_eq!(
        forge.find_checked(&target).unwrap(),
        Some(PrRef::parse("acme/widgets#7").unwrap())
    );
    write(vec![historical]);
    assert_eq!(forge.find_checked(&target).unwrap(), None);
    write(vec![pull(8, "open", &old)]);
    assert!(forge.find_checked(&target).is_err());
}

#[test]
fn the_work_is_pushed_with_one_pull_request_however_often_it_is_published() {
    let publishing = Publishing::new();
    assert_eq!(publishing.publish().unwrap(), opened());
    let head = git(&publishing.place.tree, &["rev-parse", "HEAD"]);
    assert_eq!(
        git(
            &publishing.bench.remote,
            &["rev-parse", "refs/heads/alice/42-refund"]
        ),
        head
    );
    assert_eq!(
        git(&publishing.place.tree, &["log", "-1", "--format=%s"]),
        "Skip refunds of zero"
    );

    assert_eq!(publishing.publish().unwrap(), opened());
    assert_eq!(publishing.creates(), 1);
}

#[test]
fn a_pull_request_whose_answer_was_lost_is_found_and_a_refused_one_is_an_error() {
    let publishing = Publishing::new();
    fs::write(publishing.tool_file("lose"), "").unwrap();
    assert_eq!(publishing.publish().unwrap(), opened());

    let refused = Publishing::new();
    fs::write(refused.tool_file("refuse"), "").unwrap();
    let error = refused.publish().unwrap_err();
    assert!(
        matches!(&error, PublishError::Forge(ForgeError::Refused { said, .. }) if said.contains("503") && !said.contains("private")),
        "{error:?}"
    );
    assert_eq!(refused.creates(), 1);
}

#[test]
fn a_matching_pull_on_later_pages_is_found_and_a_second_exact_match_is_refused() {
    let publishing = Publishing::new();
    fs::write(publishing.tool_file("open"), branch().as_str()).unwrap();
    fs::write(publishing.tool_file("pages"), "").unwrap();
    let forge = publishing.forge();
    let pull_request = PrRef::parse("acme/widgets#7").unwrap();
    assert_eq!(
        forge.open_pull_request(&branch()).unwrap(),
        Some(pull_request)
    );
    fs::write(publishing.tool_file("conflict"), "").unwrap();
    let error = forge.open_pull_request(&branch()).unwrap_err().to_string();
    assert!(error.contains("multiple"), "{error}");
}

#[test]
fn a_create_reply_naming_a_different_base_is_refused() {
    let publishing = Publishing::new();
    fs::write(publishing.tool_file("wrong-base"), "").unwrap();
    let error = publishing.publish().unwrap_err();
    assert!(matches!(
        error,
        PublishError::Forge(ForgeError::Unreadable { .. })
    ));
    assert_eq!(publishing.creates(), 1);
}

#[test]
fn several_push_urls_refuse_a_forge_target_before_a_request() {
    let publishing = Publishing::new();
    let git_config = &publishing.bench.checkout;
    for url in [
        "https://github.com/acme/widgets.git",
        "https://github.com/acme/other.git",
    ] {
        git(
            git_config,
            &["config", "--add", "remote.delivery.pushurl", url],
        );
    }
    let result = GhForge::for_base(&publishing.gh, &publishing.bench.trees, "delivery/main");
    let error = result.err().unwrap().to_string();
    assert!(error.contains("one GitHub push URL"), "{error}");
    assert!(!publishing.tool_file("calls").exists());
}

#[test]
fn a_relative_git_path_does_not_name_a_forge_repository() {
    let publishing = Publishing::new();
    git(
        &publishing.bench.checkout,
        &[
            "remote",
            "set-url",
            "--push",
            "origin",
            "github.com/acme/widgets",
        ],
    );
    let result = GhForge::for_base(&publishing.gh, &publishing.bench.trees, "origin/main");
    let error = result.err().unwrap().to_string();
    assert!(error.contains("one GitHub push URL"), "{error}");
    assert!(!publishing.tool_file("calls").exists());
}

#[test]
fn work_moved_onto_a_newer_base_is_checked_again_before_it_is_published() {
    let publishing = Publishing::new();
    let newer = publishing.base_moves("other.rs", "fn other() {}\n");
    assert_eq!(
        publishing.publish().unwrap(),
        Publication::Rebased(yw_domain::commit::CommitSha::parse(&newer).unwrap())
    );
    assert_eq!(git(&publishing.place.tree, &["rev-parse", "HEAD~1"]), newer);
    assert_eq!(publishing.creates(), 0);
    assert_eq!(publishing.publish().unwrap(), opened());
}

#[test]
fn a_push_replaces_the_runs_own_earlier_one_and_nobody_elses() {
    let publishing = Publishing::new();
    assert_eq!(publishing.publish().unwrap(), opened());
    publishing.base_moves("other.rs", "fn other() {}\n");
    assert!(matches!(
        publishing.publish().unwrap(),
        Publication::Rebased(_)
    ));
    assert_eq!(publishing.publish().unwrap(), opened());
    let ours = git(&publishing.place.tree, &["rev-parse", "HEAD"]);

    let person = publishing.bench.dir.path().join("person");
    git(
        publishing.bench.dir.path(),
        &[
            "clone",
            "-q",
            "--branch",
            "alice/42-refund",
            publishing.bench.remote.to_str().unwrap(),
            "person",
        ],
    );
    git(
        &person,
        &[
            "-c",
            "user.name=Bob",
            "-c",
            "user.email=bob@example.com",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "Bob's",
        ],
    );
    git(&person, &["push", "-q", "origin", "alice/42-refund"]);
    let bobs = git(&person, &["rev-parse", "HEAD"]);

    fs::write(publishing.place.tree.join("refund.rs"), "fn refund() {}\n").unwrap();
    publishing
        .bench
        .trees
        .commit(&publishing.place.tree, "Change our work again")
        .unwrap();
    git(
        &publishing.bench.checkout,
        &["fetch", "origin", "alice/42-refund"],
    );
    assert!(matches!(
        publishing.publish(),
        Err(PublishError::Tree(TreeError::Refused { .. }))
    ));
    assert_ne!(bobs, ours);
    assert_eq!(
        git(
            &publishing.bench.remote,
            &["rev-parse", "refs/heads/alice/42-refund"]
        ),
        bobs
    );
}

#[test]
fn work_that_conflicts_with_the_base_is_left_as_it_was() {
    let publishing = Publishing::new();
    publishing.base_moves("refund.rs", "fn refund() { charge_twice() }\n");
    let error = publishing.publish().unwrap_err();
    assert!(
        matches!(&error, PublishError::Tree(TreeError::Conflict(files)) if files == &["refund.rs"]),
        "{error:?}"
    );
    assert_eq!(git(&publishing.place.tree, &["status", "--porcelain"]), "");
    assert_eq!(
        fs::read_to_string(publishing.place.tree.join("refund.rs")).unwrap(),
        "fn refund() { skip_zero() }\n"
    );
}

#[test]
fn a_push_runs_the_repositorys_own_hooks_and_none_from_the_tree() {
    let publishing = Publishing::new();
    let marks = publishing.bench.dir.path();
    let hook = |path: &Path, mark: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(
            path,
            format!("#!/bin/sh\ntouch {}\n", marks.join(mark).display()),
        )
        .unwrap();
        Command::new("chmod").arg("+x").arg(path).status().unwrap();
    };
    hook(
        &publishing.bench.checkout.join(".git/hooks/pre-push"),
        "own",
    );
    git(
        &publishing.bench.checkout,
        &["config", "core.hooksPath", "hooks"],
    );
    hook(&publishing.place.tree.join("hooks/pre-push"), "agents");
    publishing
        .bench
        .trees
        .commit(&publishing.place.tree, "Add a project hook")
        .unwrap();

    assert_eq!(publishing.publish().unwrap(), opened());
    assert!(marks.join("own").exists());
    assert!(!marks.join("agents").exists());
}

#[test]
fn any_outgoing_commit_can_refuse_publication_even_under_a_safe_tip() {
    let publishing = Publishing::new();
    let place = &publishing.place;
    for (name, message) in [
        ("bad.rs", "Adjust refunds\n\nCloses: acme/widgets#71"),
        ("safe.rs", "Add another check\n\nRefs #71"),
    ] {
        fs::write(place.tree.join(name), "fn example() {}\n").unwrap();
        publishing.bench.trees.commit(&place.tree, message).unwrap();
    }
    let head = CommitSha::parse(&git(&place.tree, &["rev-parse", "HEAD"])).unwrap();
    let forge = publishing.forge();
    let prepared =
        Publisher::new(&publishing.bench.trees, &forge).prepare(place, "origin/main", &head);
    assert!(matches!(
        prepared,
        Err(PublishError::Tree(TreeError::WorkChanged(_)))
    ));
    assert_eq!(publishing.creates(), 0);
    assert!(
        git(
            &publishing.bench.remote,
            &["branch", "--list", "alice/42-refund"]
        )
        .is_empty()
    );
}

/// Has somebody commit `file` past yw in the tree of the work, with what `began` there before.
fn somebody_commits(publishing: &Publishing, file: &str, began: &[&str]) -> String {
    let tree = &publishing.place.tree;
    let no_hooks = ["-c", "core.hooksPath=/dev/null"];
    if !began.is_empty() {
        git(tree, &[&no_hooks, began].concat());
    }
    let path = tree.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "key = 1\n").unwrap();
    git(tree, &["add", "--force", file]);
    let commit = ["commit", "-q", "-m", "Add a file"];
    git(tree, &[&no_hooks, &commit[..]].concat());
    git(tree, &["rev-parse", "HEAD"])
}

#[test]
fn work_is_not_pushed_while_any_of_its_commits_holds_a_copied_file() {
    let merge = ["merge", "-q", "--no-ff", "--no-commit", "beside"];
    let copied = "config/local.toml";
    for (file, began, is_replaced) in [
        (copied, &[][..], false),
        (copied, &merge[..], false),
        (copied, &[][..], true),
        ("Config/local.toml", &[][..], false),
    ] {
        let mut publishing = Publishing::new();
        let tree = publishing.place.tree.clone();
        publishing.bench.trees = publishing.bench.trees.clone().with_copied(paths(&[copied]));
        git(&tree, &["config", "core.ignoreCase", "true"]);
        let base = publishing.place.base.as_str();
        let own = branch().to_string();
        git(&tree, &["switch", "-q", "-c", "beside", base]);
        somebody_commits(&publishing, "beside.rs", &[]);
        git(&tree, &["switch", "-q", &own]);
        let at = somebody_commits(&publishing, file, began);
        git(&tree, &["rm", "-q", file]);
        let no_hooks = "core.hooksPath=/dev/null";
        git(&tree, &["-c", no_hooks, "commit", "-q", "-m", "Without it"]);
        if is_replaced {
            let harmless = format!("{own}^{{tree}}");
            let harmless = git(
                &tree,
                &["commit-tree", "-p", base, "-m", "Round", &harmless],
            );
            git(&tree, &["replace", &own, &harmless]);
        }

        let head = CommitSha::parse(&git(&tree, &["rev-parse", "HEAD"])).unwrap();
        let forge = publishing.forge();
        let publisher = Publisher::new(&publishing.bench.trees, &forge);
        let prepared = publisher.prepare(&publishing.place, "origin/main", &head);
        for refused in [prepared.map(drop), publishing.publish().map(drop)] {
            let Err(PublishError::Tree(error)) = refused else {
                panic!("{refused:?}");
            };
            let why = error.diagnostic();
            assert!(why.contains(file) && why.contains(&at), "{why}");
        }
        assert_eq!(publishing.creates(), 0);
        let pushed = ["branch", "--list", own.as_str()];
        assert_eq!(git(&publishing.bench.remote, &pushed), "");
    }
}

#[test]
fn a_file_that_the_base_holds_at_a_copied_path_keeps_no_work_from_it() {
    let mut publishing = Publishing::new();
    publishing.bench.trees = publishing
        .bench
        .trees
        .clone()
        .with_copied(paths(&["shared.toml"]));
    publishing.base_moves("shared.toml", "theirs\n");
    let tree = &publishing.place.tree;
    git(tree, &["fetch", "-q", "origin"]);
    let merge = ["merge", "-q", "--no-ff", "--no-commit", "origin/main"];
    somebody_commits(&publishing, "beside.rs", &merge);

    assert!(matches!(
        publishing.publish().unwrap(),
        Publication::Rebased(_)
    ));
    assert_eq!(publishing.publish().unwrap(), opened());
}

#[test]
fn a_remote_rewind_does_not_republish_removed_upstream_work() {
    let publishing = Publishing::new();
    let original = git(&publishing.bench.remote, &["rev-parse", "HEAD"]);
    publishing.base_moves("withdrawn", "Old upstream content");
    assert!(matches!(
        publishing.publish().unwrap(),
        Publication::Rebased(_)
    ));
    git(&publishing.bench.remote, &["reset", "--hard", &original]);
    assert!(matches!(
        publishing.publish(),
        Err(PublishError::Tree(TreeError::WorkChanged(_)))
    ));
    assert_eq!(publishing.creates(), 0);
}

#[test]
fn work_in_the_branch_of_a_pull_request_gets_the_base_as_a_merge_and_no_commit_is_written_anew() {
    let publishing = Publishing::going_on();
    let work = publishing.head();
    let newer = publishing.base_moves("other.rs", "fn other() {}\n");
    let is_brought = publishing.publish().unwrap();
    assert_eq!(
        is_brought,
        Publication::Rebased(CommitSha::parse(&newer).unwrap())
    );
    let tree = &publishing.place.tree;
    let parents = git(tree, &["log", "-1", "--format=%P"]);
    assert_eq!(parents, format!("{work} {newer}"));
    assert_eq!(publishing.publish().unwrap(), opened());
    assert_eq!(publishing.at_the_remote(), Some(publishing.head()));

    let conflicting = Publishing::going_on();
    let work = conflicting.head();
    conflicting.base_moves("refund.rs", "fn refund() { charge_twice() }\n");
    let refused = conflicting.publish().unwrap_err();
    assert!(
        matches!(&refused, PublishError::Tree(TreeError::Conflict(files)) if files == &["refund.rs"]),
        "{refused:?}"
    );
    let place = &conflicting.place;
    assert!(conflicting.bench.trees.is_at(&place.tree, &work).unwrap());
}

#[test]
fn a_run_answers_for_its_own_commits_and_not_for_those_it_began_from_or_got_with_the_base() {
    let mut publishing = Publishing::going_on();
    let copied = paths(&["bobs.toml", "shared.toml"]);
    let trees = publishing.bench.trees.clone().with_copied(copied);
    publishing.bench.trees = trees;
    let remote = &publishing.bench.remote;
    fs::write(remote.join("shared.toml"), "theirs\n").unwrap();
    git(remote, &["add", "."]);
    let message = "Share\n\nCloses: acme/widgets#72";
    git(remote, &["commit", "-q", "-m", message]);

    assert!(publishing.prepare().unwrap().is_some(), "the base came in");
    assert_eq!(publishing.prepare().unwrap(), None);
    assert_eq!(publishing.publish().unwrap(), opened());

    let tree = &publishing.place.tree;
    let own = |file: &str, message: &str| {
        fs::write(tree.join(file), "fn own() {}\n").unwrap();
        git(tree, &["add", "--force", file]);
        let commit = ["commit", "-q", "-m", message];
        git(
            tree,
            &[&["-c", "core.hooksPath=/dev/null"], &commit[..]].concat(),
        );
    };
    own("bobs.toml", "Change it");
    let refused = publishing.prepare().unwrap_err();
    assert!(
        matches!(&refused, PublishError::Tree(TreeError::Committed { file, .. }) if file == "bobs.toml"),
        "{refused:?}"
    );
    own("own.rs", message);
    let refused = publishing.prepare().unwrap_err();
    assert!(
        matches!(refused, PublishError::Tree(TreeError::WorkChanged(_))),
        "{refused:?}"
    );
}

/// Another run left it on a branch here, and may have been kept from pushing it for just that.
#[test]
fn a_run_answers_for_the_messages_of_commits_that_it_began_from_and_only_this_machine_has() {
    let publishing = Publishing::on(|bench| {
        let message = "Zero\n\nCloses: acme/widgets#71";
        let commit = ["commit-tree", "main^{tree}", "-p", "main", "-m", message];
        let commit = CommitSha::parse(&git(&bench.checkout, &commit)).unwrap();
        let from = StartCommit::OnlyHere {
            commit,
            shown: None,
        };
        let name = branch();
        let start = TreeStart {
            base: "origin/main",
            branch: StartBranch::Free {
                name: &name,
                from: Some(&from),
            },
            is_pushed: true,
        };
        let place = bench.trees.reserve(&key("r-1"), &start).unwrap();
        bench.trees.materialize(&place, &start).unwrap();
        (place, None)
    });
    let refused = publishing.prepare();
    assert!(
        matches!(&refused, Err(PublishError::Tree(TreeError::WorkChanged(_)))),
        "{refused:?}"
    );
}

/// The branch is one that others may have, whoever wrote it anew.
#[test]
fn nothing_is_pushed_that_leaves_out_what_the_run_began_from_or_what_the_remote_has() {
    let no_hooks = ["-c", "core.hooksPath=/dev/null"];
    for forgets_the_start in [true, false] {
        let publishing = Publishing::beside();
        let tree = &publishing.place.tree;
        let lost = if forgets_the_start {
            let base = publishing.place.base.as_str();
            git(tree, &["reset", "-q", "--soft", base]);
            publishing.place.start().clone()
        } else {
            assert_eq!(publishing.publish().unwrap(), opened());
            publishing.head()
        };
        let there = publishing.at_the_remote();
        let commit = ["commit", "-q", "-m", "Anew"];
        let amends: &[&str] = if forgets_the_start { &[] } else { &["--amend"] };
        git(tree, &[&no_hooks[..], &commit, amends].concat());

        let refused = publishing.publish().unwrap_err();
        assert!(
            matches!(&refused, PublishError::Tree(TreeError::WouldRewrite(commit)) if *commit == lost),
            "{refused:?}"
        );
        assert_eq!(publishing.at_the_remote(), there);
    }
}
