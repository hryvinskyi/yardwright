//! The local process boundary of the REST forge.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::repo::RemoteUrl;
use yw_domain::review::PrRef;
use yw_domain::run::starts::PullsRest;
use yw_domain::tracker::{IssueNumber, TrackerRepo};
use yw_run::{
    Forge, ForgeBranch, ForgeError, HeadRepository, NamedPullError, NewPullRequest, PrState,
    PublicationTarget, PullRequests, RetargetError, RunKey,
};
use yw_run_local::{GhForge, Rerun};

use crate::programs::write_program;

struct Fake {
    directory: tempfile::TempDir,
    program: PathBuf,
}

impl Fake {
    /// One that only reads.
    fn new(script: &str) -> Self {
        Self::taking("'api --method GET'", script)
    }

    /// One that takes only what the shell `pattern` lets through.
    fn taking(pattern: &str, script: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let program = directory.path().join("gh");
        write_program(
            &program,
            &format!(
                "printf '%s\\n' \"$*\" >> calls\ncase \"$1 $2 $3\" in {pattern}) ;; *) exit 2 ;; esac\n{script}"
            ),
        );
        Self { directory, program }
    }

    fn forge(&self) -> GhForge {
        GhForge::new(&self.program, self.directory.path())
    }

    /// One that publishes to `acme/widgets`.
    fn of_widgets(&self) -> GhForge {
        let widgets = RemoteUrl::parse("https://github.com/acme/widgets.git").unwrap();
        GhForge::for_repository(&self.program, self.directory.path(), &widgets, "main").unwrap()
    }

    /// Keeps the answer that the script prints with `cat`.
    fn keep(&self, name: &str, headers: &str, body: &serde_json::Value) {
        let answer = format!("HTTP/2.0 {headers}\r\n\r\n{body}");
        fs::write(self.directory.path().join(name), answer).unwrap();
    }

    fn state(&self) -> Result<PrState, ForgeError> {
        self.forge().state(&PrRef::parse("acme/widgets#7").unwrap())
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.directory.path().join("calls"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

const OPEN: &str = r#"printf 'HTTP/2.0 200 OK\r\n\r\n{"number":7,"state":"open","merged_at":null,"base":{"ref":"main","repo":{"full_name":"acme/widgets"}},"head":{"ref":"work","repo":{"full_name":"acme/widgets"}}}'"#;

#[test]
fn polling_reads_both_large_streams_and_returns_the_rest_state() {
    let fake = Fake::new(&format!(
        r#"ulimit -t 2
        dd if=/dev/zero bs=1024 count=100 2>/dev/null | tr '\000' ' ' >&2
        {OPEN}
        dd if=/dev/zero bs=1024 count=150 2>/dev/null | tr '\000' ' '
        "#,
    ));
    assert_eq!(fake.state().unwrap(), PrState::Open);
    assert!(fake.calls()[0].contains("repos/acme/widgets/pulls/7"));
}

#[test]
fn polling_retries_a_transient_response_within_its_budget() {
    let fake = Fake::new(&format!(
        r#"
        if [ ! -f tried ]; then
            touch tried
            printf 'HTTP/2.0 503 Service Unavailable\r\nRetry-After: 0\r\n\r\n{{}}'
            exit 1
        fi
        {OPEN}
    "#
    ));
    assert_eq!(fake.state().unwrap(), PrState::Open);
    assert_eq!(fake.calls().len(), 2);
}

#[test]
fn polling_stops_with_retry_advice_when_rate_limited_beyond_its_budget() {
    let fake = Fake::new(
        "printf 'HTTP/2.0 429 Too Many Requests\\r\\nRetry-After: 3600\\r\\n\\r\\n{}'; exit 1",
    );
    let started = Instant::now();
    let error = fake.state().unwrap_err().to_string();
    assert!(error.contains("retry") && error.contains("3600"), "{error}");
    assert_eq!(fake.calls().len(), 1);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn invalid_or_oversized_replies_keep_both_streams_out_of_errors() {
    for invalid in [
        "printf 'private-response'; printf 'private-stderr' >&2",
        "printf 'private-response'; dd if=/dev/zero bs=1024 count=9000 2>/dev/null",
    ] {
        let fake = Fake::new(&format!("printf 'HTTP/2.0 200 OK\\r\\n\\r\\n'; {invalid}"));
        let error = fake.state().unwrap_err();
        assert!(matches!(error, ForgeError::Unreadable { .. }), "{error:?}");
        assert!(!format!("{error:?}").contains("private-"), "{error:?}");
        assert_eq!(fake.calls().len(), 1);
    }
}

/// The labels of an issue of another repository than the one the forge publishes to, where `gh` runs
/// `script`, and what it was asked.
fn labels(script: &str) -> (Result<Vec<String>, ForgeError>, Vec<String>) {
    let fake = Fake::new(script);
    let publishes_to = RemoteUrl::parse("https://github.com/acme/widgets.git").unwrap();
    let forge =
        GhForge::for_repository(&fake.program, fake.directory.path(), &publishes_to, "main");
    let repo = TrackerRepo::parse("acme/gadgets").unwrap();
    let read = forge
        .unwrap()
        .issue_labels(&repo, IssueNumber::new(42).unwrap());
    (read, fake.calls())
}

#[test]
fn the_labels_of_an_issue_are_read_once_in_its_own_repository_and_none_is_an_answer() {
    for (named, told) in [
        (
            r#"{"name":"bug","color":"d73a4a"},{"name":"Size: S"}"#,
            &["bug", "Size: S"][..],
        ),
        ("", &[]),
    ] {
        let (read, calls) = labels(&format!(
            r#"printf 'HTTP/2.0 200 OK\r\n\r\n{{"number":42,"title":"Refunds","labels":[{named}]}}'"#
        ));
        assert_eq!(read.unwrap(), told);
        let [call] = calls.as_slice() else {
            panic!("{calls:?}");
        };
        assert!(call.ends_with(" repos/acme/gadgets/issues/42"), "{call}");
    }
}

#[test]
fn labels_that_were_not_read_are_never_told_as_none() {
    for (script, why) in [
        ("exit 1", "no readable HTTP status"),
        (
            "printf 'HTTP/2.0 404 Not Found\\r\\n\\r\\n{}'; exit 1",
            "HTTP 404",
        ),
        (
            "printf 'HTTP/2.0 403 Forbidden\\r\\n\\r\\n{}'; exit 1",
            "HTTP 403",
        ),
        (
            r#"printf 'HTTP/2.0 200 OK\r\n\r\n{"number":42}'"#,
            "cannot be read",
        ),
        (
            r#"printf 'HTTP/2.0 200 OK\r\n\r\n{"number":43,"labels":[]}'"#,
            "another issue",
        ),
    ] {
        let error = labels(script).0.unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn creation_reports_when_the_request_never_left_the_client() {
    let fake = Fake::new("exit 86");
    let repository = RemoteUrl::parse("https://github.com/acme/widgets.git").unwrap();
    let forge = || {
        GhForge::for_repository(&fake.program, fake.directory.path(), &repository, "main").unwrap()
    };
    let branch = BranchName::parse("work").unwrap();
    let request = NewPullRequest {
        head: &branch,
        base: "main",
        title: "Work",
        body: "Checked.",
        draft: false,
    };
    let errors = [
        (Instant::now(), false),
        (Instant::now() + Duration::from_secs(5), true),
    ]
    .map(|(deadline, stopped)| {
        forge()
            .with_budget(deadline, Arc::new(AtomicBool::new(stopped)))
            .open(&request)
            .unwrap_err()
    });
    assert_eq!(
        errors
            .each_ref()
            .map(|error| error.to_string().contains("was not dispatched")),
        [true, true],
        "{errors:?}"
    );
    assert!(!fake.directory.path().join("calls").exists());
}

/// Pull request `number` as GitHub tells it: alice's own, of a branch of the repository.
fn pull(number: u64) -> serde_json::Value {
    serde_json::json!({
        "number": number,
        "title": format!("Change {number}"),
        "state": "open",
        "merged_at": null,
        "draft": false,
        "user": {"login": "alice"},
        "base": {"ref": "main", "repo": {"full_name": "acme/widgets"}},
        "head": {
            "ref": format!("alice/{number}-work"),
            "sha": format!("{number:040x}"),
            "repo": {"full_name": "acme/widgets"}
        }
    })
}

/// A `gh` signed in as alice that lists the pull requests of `pages`, and says of each page but the
/// last that another follows.
fn listing(pages: &[Vec<serde_json::Value>]) -> Fake {
    let fake = Fake::new(r#"cat "page${7##*page=}""#);
    fake.keep("pageuser", "200 OK", &serde_json::json!({"login": "alice"}));
    for (at, page) in pages.iter().enumerate() {
        let next = "200 OK\r\nLink: <https://api.github.com/next>; rel=\"next\"";
        let headers = if at + 1 < pages.len() { next } else { "200 OK" };
        fake.keep(
            &format!("page{}", at + 1),
            headers,
            &serde_json::json!(page),
        );
    }
    fake
}

#[test]
fn the_open_pull_requests_are_the_fifty_changed_last_and_a_word_that_there_are_more() {
    let mut newest: Vec<_> = (11..=60).rev().map(pull).collect();
    newest[0]["title"] = "Round\u{1b}[31m the\r\nrefunds".into();
    newest[0]["draft"] = true.into();
    newest[1]["head"]["repo"]["full_name"] = "bob/widgets".into();
    let fake = listing(&[newest, (1..=10).rev().map(pull).collect()]);

    let open = fake.of_widgets().open_pull_requests("").unwrap();

    let numbers: Vec<u64> = open
        .listed
        .iter()
        .map(|pull| pull.reference.number())
        .collect();
    assert_eq!(numbers, (11..=60).rev().collect::<Vec<_>>());
    assert_eq!(open.rest, PullsRest::More);
    let marks = |at: usize| (open.listed[at].draft, open.listed[at].is_from_a_fork());
    assert_eq!(
        [marks(0), marks(1), marks(2)],
        [(true, false), (false, true), (false, false)]
    );
    assert_eq!(open.listed[0].title.as_str(), "Round [31m the refunds");
    assert_eq!(open.signed_in.as_str(), "alice");
    let [call, _] = fake.calls().try_into().unwrap();
    assert!(
        call.contains("repos/acme/widgets/pulls?state=open&sort=updated&direction=desc&"),
        "{call}"
    );
}

#[test]
fn a_search_reads_on_and_says_whether_it_missed_any() {
    /// The pull requests of `numbers`, of which those in `sought` are about refunds.
    fn page(numbers: std::ops::Range<u64>, sought: std::ops::Range<u64>) -> Vec<serde_json::Value> {
        let told = |number| {
            let mut told = pull(number);
            if sought.contains(&number) {
                told["title"] = "Refunds".into();
            }
            told
        };
        numbers.map(told).collect()
    }
    let endless: Vec<_> = (0..11)
        .map(|at| page(at * 50 + 1..at * 50 + 51, 7..8))
        .collect();
    for (case, pages, listed, rest, asked) in [
        (
            "the last of page one is told again on page two, where it moved",
            vec![page(1..51, 50..51), page(50..60, 50..53)],
            3,
            PullsRest::Nothing,
            2,
        ),
        (
            "the fifty-first is on page two",
            vec![page(1..51, 1..31), page(51..101, 51..81)],
            50,
            PullsRest::More,
            2,
        ),
        (
            "page one fills the list",
            vec![page(1..51, 1..51), page(51..53, 0..0)],
            50,
            PullsRest::NotLookedAt,
            1,
        ),
        (
            "there are too many to look through",
            endless,
            1,
            PullsRest::NotLookedAt,
            10,
        ),
    ] {
        let fake = listing(&pages);
        let found = fake.of_widgets().open_pull_requests("refunds").unwrap();
        assert_eq!((found.listed.len(), found.rest), (listed, rest), "{case}");
        let is_page = |call: &&String| call.contains("&page=");
        let pages = fake.calls().iter().filter(is_page).count();
        assert_eq!(pages, asked, "{case}");
    }
}

#[test]
fn a_named_pull_request_is_told_with_its_text_its_state_and_who_is_signed_in() {
    let fake = Fake::new(r#"cat "${7##*/}""#);
    let mut told = pull(7);
    told["state"] = "closed".into();
    told["user"]["login"] = "bob".into();
    told["head"]["repo"] = serde_json::Value::Null;
    told["body"] = "Half a cent is lost.".into();
    fake.keep("7", "200 OK", &told);
    fake.keep("user", "200 OK", &serde_json::json!({"login": "alice"}));

    let named = fake
        .of_widgets()
        .named_pull_request("https://github.com/acme/widgets/pull/7/files")
        .unwrap();

    assert_eq!(named.state, PrState::Closed);
    assert_eq!(named.signed_in.as_str(), "alice");
    assert_eq!(named.text, "Half a cent is lost.");
    let pull = named.pull_request;
    assert_eq!(pull.reference, PrRef::parse("acme/widgets#7").unwrap());
    assert_eq!(pull.author.unwrap().as_str(), "bob");
    assert_eq!(
        pull.head,
        ForgeBranch::Named(BranchName::parse("alice/7-work").unwrap())
    );
    assert_eq!(pull.head_repository, HeadRepository::Gone);
}

/// GitHub leaves out the text of a pull request that has none.
#[test]
fn a_named_pull_request_is_of_the_default_branch_when_github_says_that_its_branch_is_that() {
    for (default, is_of_default) in [("alice/7-work", true), ("main", false)] {
        let fake = Fake::new(r#"cat "${7##*/}""#);
        let mut told = pull(7);
        told["base"]["repo"]["default_branch"] = default.into();
        told["body"] = serde_json::Value::Null;
        fake.keep("7", "200 OK", &told);
        fake.keep("user", "200 OK", &serde_json::json!({"login": "alice"}));
        let named = fake.of_widgets().named_pull_request("7").unwrap();
        assert_eq!(
            (named.pull_request.is_of_default, named.text.as_str()),
            (is_of_default, "")
        );
    }
}

#[test]
fn a_pull_request_that_is_not_of_the_repository_is_refused_by_what_is_wrong_with_it() {
    let fake = Fake::new("printf 'HTTP/2.0 404 Not Found\\r\\n\\r\\n{}'; exit 1");
    let named = |named| fake.of_widgets().named_pull_request(named).unwrap_err();

    let elsewhere = named("https://github.com/acme/gadgets/pull/7");
    assert!(
        matches!(&elsewhere, NamedPullError::Elsewhere { named, .. } if named.repo_path() == "acme/gadgets"),
        "{elsewhere:?}"
    );
    assert!(matches!(named("the refunds"), NamedPullError::Unnamed));
    assert!(!fake.directory.path().join("calls").exists());

    let unknown = named("99");
    assert!(
        matches!(&unknown, NamedPullError::Unknown(pull) if pull.number() == 99),
        "{unknown:?}"
    );
}

#[test]
fn a_pull_request_that_github_tells_in_place_of_the_named_one_is_not_taken_for_it() {
    let fake = Fake::new(r#"cat "${7##*/}""#);
    fake.keep("7", "200 OK", &pull(8));
    fake.keep("user", "200 OK", &serde_json::json!({"login": "alice"}));
    let other = fake.of_widgets().named_pull_request("7");
    assert!(
        matches!(
            other,
            Err(NamedPullError::Forge(ForgeError::Unreadable { .. }))
        ),
        "{other:?}"
    );
}

/// The commit that a run has published to `acme/widgets`.
fn published() -> PublicationTarget {
    PublicationTarget {
        run: RunKey::parse("r-1").unwrap(),
        repository: "acme/widgets".to_owned(),
        base: BranchName::parse("main").unwrap(),
        branch: BranchName::parse("alice/7-work").unwrap(),
        head: CommitSha::parse(&format!("{:040x}", 7)).unwrap(),
        items: Vec::new(),
        issues: Vec::new(),
        checks: 1,
        unreviewed: false,
        account: None,
        story: None,
    }
}

/// Only a base that is another one is told as one: a pull request of another branch is not the run's.
#[test]
fn a_pull_request_that_goes_elsewhere_now_is_refused_with_the_branch_it_goes_into() {
    let target = published();
    for (base, head, told) in [
        ("release/2", "alice/7-work", Some("release/2")),
        ("release/2", "bob/other", None),
        ("main", "bob/other", None),
        ("--upload-pack", "alice/7-work", None),
    ] {
        let fake = Fake::new("cat GET");
        let mut now = pull(7);
        now["base"]["ref"] = base.into();
        now["head"]["ref"] = head.into();
        fake.keep("GET", "200 OK", &now);
        let seen = fake
            .forge()
            .observe(&target, &PrRef::parse("acme/widgets#7").unwrap());
        let Err(ForgeError::Retargeted {
            base: goes_into, ..
        }) = seen
        else {
            panic!("{base} {head}: {seen:?}");
        };
        let goes_into = goes_into.map(|base| base.to_string());
        assert_eq!(goes_into.as_deref(), told, "{base} {head}");
    }
}

/// An agent must not mend what may already run again.
#[test]
fn a_request_to_run_jobs_again_is_refused_only_where_github_surely_did_not_take_it() {
    let answered = |status: &str| format!("printf 'HTTP/2.0 {status}\\r\\n\\r\\n{{}}'; exit 1");
    let again = |script: &str, is_stopped: bool| {
        let fake = Fake::taking("'api --method POST'", script);
        let stop = Arc::new(AtomicBool::new(is_stopped));
        let forge = fake
            .forge()
            .with_budget(Instant::now() + Duration::from_secs(20), stop);
        forge.rerun_failed(&published(), 31)
    };
    let taken = "printf 'HTTP/2.0 201 Created\\r\\n\\r\\n{}'";
    assert_eq!(again(taken, false), Rerun::Taken);
    assert_eq!(again(taken, true), Rerun::Refused, "gh was never started");
    for (script, answer) in [
        (answered("404 Not Found"), Rerun::Refused),
        // So GitHub answers for a workflow that runs already.
        (answered("403 Forbidden"), Rerun::Unknown),
        (answered("408 Request Timeout"), Rerun::Unknown),
        (answered("502 Bad Gateway"), Rerun::Unknown),
        (
            "echo 'unexpected EOF' >&2; exit 1".to_owned(),
            Rerun::Unknown,
        ),
    ] {
        assert_eq!(again(&script, false), answer, "{script}");
    }
}

#[test]
fn the_jobs_of_a_workflow_are_over_only_once_github_says_that_it_is_completed() {
    for (status, is_over) in [("completed", true), ("queued", false)] {
        let fake = Fake::new("cat GET");
        fake.keep("GET", "200 OK", &serde_json::json!({ "status": status }));
        assert_eq!(fake.forge().is_over(&published(), 31).unwrap(), is_over);
        assert!(fake.calls()[0].ends_with(" repos/acme/widgets/actions/runs/31"));
    }
}

/// What comes of making `release` the base of a pull request that stands as `told`, where GitHub
/// answers the change with `status` and the base `answered`; and how often it was asked for.
fn retarget(
    told: &serde_json::Value,
    status: &str,
    answered: &str,
) -> (Result<(), RetargetError>, usize) {
    let fake = Fake::taking("'api --method GET'|'api --method PATCH'", r#"cat "$3""#);
    let mut changed = told.clone();
    changed["base"]["ref"] = answered.into();
    fake.keep("GET", "200 OK", told);
    fake.keep("PATCH", status, &changed);
    let pull = PrRef::parse("acme/widgets#7").unwrap();
    let release = BranchName::parse("release").unwrap();
    let result = fake.of_widgets().retarget(&pull, &release);
    let asked = |call: &String| {
        call.contains("--method PATCH ")
            && call.ends_with("repos/acme/widgets/pulls/7 --raw-field base=release")
    };
    (
        result,
        fake.calls().iter().filter(|call| asked(call)).count(),
    )
}

#[test]
fn the_base_of_an_open_pull_request_is_changed_once_and_only_as_github_confirms_it() {
    let (changed, asked) = retarget(&pull(7), "200 OK", "release");
    assert!(changed.is_ok(), "{changed:?}");
    assert_eq!(asked, 1);

    let (refused, _) = retarget(&pull(7), "422 Unprocessable Entity", "main");
    let refused = refused.unwrap_err();
    assert!(refused.to_string().contains("HTTP 422"), "{refused}");

    let (unconfirmed, _) = retarget(&pull(7), "200 OK", "main");
    assert!(
        matches!(
            unconfirmed,
            Err(RetargetError::Forge(ForgeError::Unreadable { .. }))
        ),
        "{unconfirmed:?}"
    );
}

#[test]
fn a_base_is_not_asked_for_where_it_stands_already_or_the_pull_request_ended() {
    let ended = |merged_at: Option<&str>, base: &str| {
        let mut ended = pull(7);
        ended["state"] = "closed".into();
        ended["merged_at"] = merged_at.into();
        ended["base"]["ref"] = base.into();
        retarget(&ended, "200 OK", "release")
    };
    let merged_at = Some("2026-01-02T03:04:05Z");

    let (stands, asked) = ended(merged_at, "release");
    assert!(stands.is_ok() && asked == 0, "{stands:?}");
    let (merged, asked) = ended(merged_at, "main");
    assert!(
        matches!(merged, Err(RetargetError::Merged(_))) && asked == 0,
        "{merged:?}"
    );
    let (closed, asked) = ended(None, "main");
    assert!(
        matches!(closed, Err(RetargetError::Closed(_))) && asked == 0,
        "{closed:?}"
    );
}
