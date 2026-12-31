//! The program that publishes candidates: which one it is, and what its calls do, with real programs and
//! real git.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use serde_json::json;

use yw_candidate::{Outside as _, Requested, Revision, Seen};
use yw_domain::commit::CommitSha;
use yw_domain::proposal::{ProposedCandidate, ProposedName};
use yw_run_local::{
    Calling, Leave, ReleaseCalls, ReleaseFile, ReleaseProgram, ReleaseProgramRefused,
    ReleasePublication,
};

use crate::assembled_commits::commit;
use crate::extensions::finder;
use crate::programs::write_program;
use crate::trees::{Bench, git};

const BOTH: &str = "operations = [\"publish\", \"published\"]\n";
const KEY: &str = "4f1c09ab77de-12";

/// What a script begins with that answers what it is asked.
const ASKED: &str = r#"request=$(cat)
of() { printf %s "$request" | sed "s/.*\"$1\":\"\([^\"]*\)\".*/\1/"; }
answer() { printf '{"jsonrpc":"2.0","id":"%s","result":%s}\n' "$(of id)" "$1"; }
"#;

/// Puts a program that does what the `script` says into the `folder`, and answers its manifest, which says
/// `more` of it.
fn plugged_in(folder: &Path, more: &str, script: &str) -> PathBuf {
    fs::create_dir_all(folder).unwrap();
    write_program(&folder.join("deploy"), &format!("{ASKED}{script}"));
    let manifest = folder.join("extension.toml");
    let known = "contract = 1\nid = \"example.deploy\"\nversion = \"2.1.0\"\nprotocols = [1]\n\
                 program = \"deploy\"\n";
    fs::write(&manifest, format!("{known}{more}")).unwrap();
    manifest
}

/// What the file of a project says that names the `manifest`, and says `more` of it.
fn publication(manifest: &Path, more: &str) -> ReleasePublication {
    let manifest = manifest.display();
    let file = format!(
        "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
         [[candidates.checks]]\nname = \"tests\"\ncommand = \"true\"\n\
         [candidates.publication]\nmanifest = \"{manifest}\"\n{more}"
    );
    let file = ReleaseFile::parse(&file).unwrap();
    file.named("release").unwrap().publication.clone().unwrap()
}

/// A terminal in which `SHOP_TOKEN` is this.
fn terminal(token: Option<&'static str>) -> impl Fn(&str) -> Option<OsString> {
    move |name| match name {
        "SHOP_TOKEN" => token.map(OsString::from),
        other => std::env::var_os(other),
    }
}

fn find(
    bench: &Bench,
    publication: &ReleasePublication,
    token: Option<&'static str>,
) -> Result<ReleaseProgram, ReleaseProgramRefused> {
    ReleaseProgram::find(publication, &bench.trees, &finder("1"), &terminal(token))
}

fn approved(commit: &CommitSha, base: &CommitSha) -> ProposedCandidate {
    let approved = json!({
        "candidate": "4f".repeat(32),
        "name": "release",
        "recipient": "production",
        "base": { "name": "main", "commit": base },
        "commit": commit,
        "changes": [
            { "name": "#7", "revision": commit, "title": "Tax rates", "item": null, "adds": 1 },
        ],
        "check": { "by": ["tests"], "at": "2026-03-02T09:00:00Z", "host": "alice-mac" },
        "way": {
            "program": "example.deploy",
            "version": "2.1.0",
            "settings": {},
            "variables": [],
            "digest": "d".repeat(64),
        },
        "way_back": null,
        "by_hand": [],
    });
    serde_json::from_value(approved).unwrap()
}

/// A program that does what its script says, and the leave to call it.
struct Lab {
    bench: Bench,
    program: ReleaseProgram,
    leave: Leave,
}

impl Lab {
    fn new(more: &str, given: &str, script: &str) -> Self {
        let bench = Bench::new();
        let manifest = plugged_in(&bench.dir.path().join("tools"), more, script);
        let program = find(&bench, &publication(&manifest, given), Some("t-1")).unwrap();
        Self {
            bench,
            program,
            leave: Leave::default(),
        }
    }

    fn records(&self) -> PathBuf {
        self.bench.dir.path().join("records")
    }

    /// What `calls` make of the program, for the last commit of the checkout.
    fn calling<T>(&self, calls: impl FnOnce(&mut ReleaseCalls<'_>) -> T) -> T {
        self.calling_by(&SystemTime::now, calls)
    }

    /// The same by another `clock` on the wall.
    fn calling_by<T>(
        &self,
        clock: &(dyn Fn() -> SystemTime + Sync),
        calls: impl FnOnce(&mut ReleaseCalls<'_>) -> T,
    ) -> T {
        let head = commit(&self.bench.checkout, "HEAD");
        let approved = approved(&head, &head);
        let calling = Calling {
            trees: &self.bench.trees,
            terminal: &terminal(Some("t-1")),
            records: &self.records(),
            leave: &self.leave,
            clock,
            stop: Arc::new(AtomicBool::new(false)),
        };
        calls(&mut ReleaseCalls::new(&self.program, (KEY, &approved), calling).unwrap())
    }

    fn publish(&self) -> Requested {
        self.calling(|calls| calls.publish())
    }
}

/// A file that a script makes when it is called.
fn mark(bench: &Bench) -> PathBuf {
    bench.dir.path().join("tools/called")
}

#[test]
fn what_cannot_publish_is_refused_and_the_refusal_says_what_is_in_the_way() {
    let bench = Bench::new();
    let asks = format!("{BOTH}variables = [\"SHOP_TOKEN\"]\n");
    let at = |folder: &str, more: &str| plugged_in(&bench.dir.path().join(folder), more, "");
    let half = at("half", "operations = [\"publish\"]\n");
    let usual = at("usual", BOTH);
    let asking = at("asking", &asks);
    let among = plugged_in(&bench.checkout.join("tools"), BOTH, "");
    let as_own = at("as-own", BOTH);
    let known = fs::read_to_string(&as_own).unwrap();
    fs::write(&as_own, known.replace("example.deploy", "host.deploy")).unwrap();
    let given = "variables = [\"SHOP_TOKEN\"]\n";
    for (manifest, more, token, why) in [
        (&half, "", None, "does not do a 'published'"),
        (&among, "", None, "where the work is done"),
        (&as_own, "", None, "only what is built in"),
        (
            &usual,
            "settings = { service = \"shop\" }\n",
            None,
            "does not take its settings",
        ),
        (&asking, "", Some("t-1"), "name it in variables of"),
        (&usual, given, Some("t-1"), "does not ask for"),
        (&asking, given, None, "has none or an empty one"),
    ] {
        let refused = find(&bench, &publication(manifest, more), token);
        let refused = refused.unwrap_err().to_string();
        assert!(refused.contains(why), "{refused}");
    }
}

#[test]
fn an_approval_is_of_one_program_and_of_what_it_is_set_to() {
    let bench = Bench::new();
    let folder = bench.dir.path().join("tools");
    let more = format!(
        "{BOTH}variables = [\"SHOP_TOKEN\"]\n[settings]\nservice = {{ type = \"text\" }}\n"
    );
    let set_to = |service: &str| {
        format!("variables = [\"SHOP_TOKEN\"]\nsettings = {{ service = \"{service}\" }}\n")
    };
    let manifest = plugged_in(&folder, &more, "exit 1");
    let way = |service: &str, token| {
        let publication = publication(&manifest, &set_to(service));
        find(&bench, &publication, Some(token))
            .unwrap()
            .way()
            .clone()
    };
    let approved = way("shop", "t-1");
    let told = (approved.program.as_str(), approved.version.as_str());
    assert_eq!(told, ("example.deploy", "2.1.0"));
    let settings = approved.settings.iter();
    let settings: Vec<_> = settings
        .map(|(name, to)| (name.as_str(), to.as_str()))
        .collect();
    assert_eq!(settings, [("service", "\"shop\"")]);
    let variables = approved.variables.iter().map(ProposedName::as_str);
    assert_eq!(variables.collect::<Vec<_>>(), ["SHOP_TOKEN"]);
    assert_eq!(way("shop", "t-2"), approved);
    assert_ne!(way("billing", "t-1").digest, approved.digest);
    plugged_in(&folder, &more, "exit 0");
    assert_ne!(way("shop", "t-1").digest, approved.digest);
}

#[test]
fn the_program_publishes_with_the_person_s_own_git_and_its_records_hold_no_value_of_a_variable() {
    let script = r#"[ "$SHOP_TOKEN" = t-1 ] || exit 3
echo "speaks to the shop" >&2
case $(of method) in
publish)
    git --git-dir="$(of repository)" push -q origin "$(of commit):refs/heads/live/$(of key)" || exit 4
    answer '{"outcome":"taken","reference":"deploys/41"}' ;;
published)
    live=$(git --git-dir="$(of repository)" ls-remote origin "refs/heads/live/$(of key)" | cut -f1)
    [ -n "$live" ] || { answer '{"outcome":"absent"}'; exit; }
    answer "{\"outcome\":\"live\",\"version\":\"41\",\"commit\":\"$live\"}" ;;
esac"#;
    let more = format!("{BOTH}variables = [\"SHOP_TOKEN\"]\n");
    let lab = Lab::new(&more, "variables = [\"SHOP_TOKEN\"]\n", script);
    let head = commit(&lab.bench.checkout, "HEAD");
    lab.leave.given(SystemTime::now());
    let (before, taken, after) =
        lab.calling(|calls| (calls.published(), calls.publish(), calls.published()));
    assert_eq!(before, Seen::Absent);
    let reference = "deploys/41".to_owned();
    assert_eq!(taken, Requested::Taken { reference });
    let live = Seen::Live {
        version: "41".to_owned(),
        commit: Some(Revision::parse(head.as_str()).unwrap()),
    };
    assert_eq!(after, live);
    let pushed = format!("refs/heads/live/{KEY}");
    assert_eq!(
        git(&lab.bench.remote, &["rev-parse", &pushed]),
        head.as_str()
    );

    let kept = fs::read_dir(lab.records().join("calls")).unwrap();
    let kept: Vec<_> = kept
        .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    assert_eq!(kept.len(), 9, "{kept:?}");
    let having = |text: &str| kept.iter().filter(|file| file.contains(text)).count();
    assert_eq!(having(KEY), 3);
    assert_eq!(having("speaks to the shop"), 3);
    assert_eq!(having("t-1"), 0);
}

#[test]
fn only_the_program_itself_says_that_it_refused() {
    for (script, answer) in [
        (
            r#"answer '{"outcome":"refused","reason":"The branch is locked."}'"#,
            Ok("The branch is locked."),
        ),
        (
            r#"answer '{"outcome":"broken","reason":"No way to the shop."}'"#,
            Err("No way to the shop."),
        ),
        (
            "echo 'no such service' >&2; exit 1",
            Err("records/calls/publish-errors-"),
        ),
        ("echo done", Err("records/calls/publish-")),
    ] {
        let lab = Lab::new(BOTH, "", script);
        lab.leave.given(SystemTime::now());
        match (lab.publish(), answer) {
            (Requested::Refused { reason }, Ok(told)) => assert_eq!(reason, told),
            (Requested::Unknown { why }, Err(told)) => assert!(why.contains(told), "{why}"),
            (other, told) => panic!("{other:?} for {told:?}"),
        }
    }
}

#[test]
fn a_leave_is_good_for_one_call_within_half_a_minute() {
    let script = r#"touch "$(dirname "$0")/called"
answer '{"outcome":"taken","reference":"deploys/41"}'"#;
    let lab = Lab::new(BOTH, "", script);
    let now = SystemTime::now();
    let is_called = || {
        let answer = lab.publish();
        let was_called = fs::remove_file(mark(&lab.bench)).is_ok();
        assert_eq!(was_called, matches!(answer, Requested::Taken { .. }));
        assert_eq!(was_called, !matches!(answer, Requested::Unknown { .. }));
        was_called
    };
    assert!(!is_called());
    for asked_at in [
        now - Duration::from_secs(31),
        now + Duration::from_secs(600),
    ] {
        lab.leave.given(asked_at);
        assert!(!is_called(), "{asked_at:?}");
    }
    lab.leave.given(SystemTime::now());
    assert!(is_called());
    assert!(!is_called());
}

#[test]
fn a_program_that_still_works_when_the_computer_wakes_is_stopped_before_it_publishes() {
    let script = r#"until [ -e "$(dirname "$0")/awake" ]; do sleep 0.1; done
sleep 2
touch "$(dirname "$0")/called"
answer '{"outcome":"taken","reference":"deploys/41"}'"#;
    let lab = Lab::new(BOTH, "", script);
    let awake = lab.bench.dir.path().join("tools/awake");
    let fell_asleep = SystemTime::now();
    lab.leave.given(fell_asleep);
    let looks = AtomicUsize::new(0);
    // It is read when the call begins, once more while the program works, and then after a night.
    let clock = || match looks.fetch_add(1, Ordering::Relaxed) {
        0 | 1 => fell_asleep,
        _ => {
            fs::write(&awake, "").unwrap();
            fell_asleep + Duration::from_secs(8 * 3600)
        }
    };
    let Requested::Unknown { why } = lab.calling_by(&clock, |calls| calls.publish()) else {
        panic!("it published");
    };
    assert!(why.contains("the computer slept"), "{why}");
    assert!(!mark(&lab.bench).exists());
}

#[test]
fn a_program_that_was_changed_is_not_started() {
    let lab = Lab::new(BOTH, "", "exit 1");
    let touches = format!("{ASKED}touch \"$(dirname \"$0\")/called\"");
    write_program(&lab.bench.dir.path().join("tools/deploy"), &touches);
    lab.leave.given(SystemTime::now());
    for why in [
        match lab.publish() {
            Requested::Unknown { why } => why,
            other @ (Requested::Taken { .. } | Requested::Refused { .. }) => panic!("{other:?}"),
        },
        match lab.calling(|calls| calls.published()) {
            Seen::Unknown { why } => why,
            other => panic!("{other:?}"),
        },
    ] {
        assert!(why.contains("was changed"), "{why}");
    }
    assert!(!mark(&lab.bench).exists());
}
