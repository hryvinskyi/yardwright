//! Pictures of what a change shows, taken before and after the work by commands of the person's own.

use std::time::Instant;

use yw_domain::radar::BranchName;
use yw_domain::run::view::{After, ViewName};
use yw_run::output::{OutputEnd, OutputStage};
use yw_run::{Does, FilesAtHand, StartCommit};
use yw_run_local::{Outputs, Side, StartBranch, TreeStart, ViewCommand, ViewFiles};

use super::round_merges::{asked_for, base_gets};
use super::round_returns::{WORKS, back_after, doing, go_on_told, more};
use super::round_steps::{pipeline, required, work};
use super::*;
use crate::started_trees::{bob_pushes, bring};

const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x01";

fn name(name: &str) -> ViewName {
    ViewName::parse(name).unwrap()
}

/// What a command does that leaves a picture.
const TAKEN: &str = "cp \"$HERE/picture\" \"$YW_VIEW_FILE\"";

/// Has the run of `factory` take a picture of the view `name` by the command `then`, which knows the
/// directory of the test as `$HERE`. Every run of it is written down first, with its side and commit.
fn view(factory: &mut Factory, name: &str, needed: bool, then: &str) {
    let here = factory.bench.dir.path();
    fs::write(here.join("picture"), PICTURE).unwrap();
    let command = format!(
        "HERE='{}'; echo \"{name} $YW_VIEW $(git rev-parse HEAD)\" >> \"$HERE/looks\"; {then}",
        here.display()
    );
    factory.settings.views.push(ViewCommand {
        name: self::name(name),
        command,
        needed,
        timeout: time::Duration::minutes(5),
    });
}

/// Every run of the commands of the views: the name, the side and the commit of the tree.
fn looks(factory: &Factory) -> Vec<String> {
    let looks = fs::read_to_string(factory.bench.dir.path().join("looks")).unwrap_or_default();
    looks.lines().map(str::to_owned).collect()
}

/// The commits that views were looked at of after the work.
fn commits_after(factory: &Factory) -> Vec<String> {
    let looks = looks(factory);
    let after = looks
        .iter()
        .filter_map(|look| look.split_once(" after "))
        .map(|(_, commit)| commit.to_owned());
    after.collect()
}

fn files(factory: &Factory) -> ViewFiles {
    ViewFiles::beside(&factory.bench.dir.path().join("records"))
}

/// A run that follows `pipeline` and whose tree is yet to be made ready.
fn begun(factory: &Factory, pipeline: &Pipeline) -> Progress {
    let trees = &factory.bench.trees;
    let place = trees.make(&key("r-1"), &branch(), &factory.settings.base);
    let run = Run::new(key("r-1"), ItemId(42), factory.settings.limits)
        .following(pipeline.clone())
        .after(Step::Assigned(place.unwrap()), Spent::default())
        .unwrap();
    Progress::of(run)
}

/// A run that begins from a commit of Bob's, and whose tree is yet to be made ready.
pub(super) fn begun_from(factory: &Factory, bobs: &BranchName, shown: &CommitSha) -> Progress {
    let trees = &factory.bench.trees;
    bring(&factory.bench, bobs, shown);
    let name = branch();
    let start = TreeStart {
        base: &factory.settings.base,
        branch: StartBranch::Free {
            name: &name,
            from: Some(&StartCommit::Shown(shown.clone())),
        },
        is_pushed: true,
    };
    let place = trees.reserve(&key("r-1"), &start).unwrap();
    trees.materialize(&place, &start).unwrap();
    let run = Run::new(key("r-1"), ItemId(42), factory.settings.limits)
        .after(Step::Assigned(place), Spent::default())
        .unwrap();
    Progress::of(run)
}

/// The run's work, after which its pictures can go with the directory of the test.
fn go_on(factory: &Factory, progress: Progress, checkpoint: impl FnMut(&Progress)) -> Progress {
    let progress = factory.go_on(progress, checkpoint);
    let_the_pictures_go(factory);
    progress
}

/// Has the pictures go with the directory of the test.
fn let_the_pictures_go(factory: &Factory) {
    let folder = factory.bench.dir.path().join("views");
    if folder.exists() {
        fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).unwrap();
    }
}

fn published_head(factory: &Factory) -> String {
    git(&factory.bench.remote, &["rev-parse", "alice/42-refund"])
}

fn missing(why: &str) -> After {
    After::Missing(why.to_owned())
}

/// `cases` of an agent that first writes down which pictures there are.
fn seeing(cases: &str) -> String {
    let sees = "*) (ls \"$log/../../views\" || true) > \"$log/seen-$n\" 2>/dev/null; ";
    cases.replacen("*) ", sees, 1)
}

#[test]
fn a_view_is_pictured_on_the_base_before_the_first_agent_and_on_the_checked_commit_before_the_review()
 {
    let mut factory = Factory::new(&seeing(RIGHT), &seeing(APPROVE), 0);
    let ready = factory.bench.dir.path().join("ready");
    factory.settings.prepare = vec![CheckCommand {
        name: "dependencies".to_owned(),
        command: format!("touch '{}'", ready.display()),
        on: None,
    }];
    view(
        &mut factory,
        "cart",
        false,
        &format!("test -e \"$HERE/ready\" && {TAKEN}"),
    );
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    assert_eq!(*progress.run.state(), published());

    let base = progress.run.workplace().unwrap().base.clone();
    let head = CommitSha::parse(&published_head(&factory)).unwrap();
    assert_eq!(
        looks(&factory),
        [format!("cart before {base}"), format!("cart after {head}")]
    );
    assert_eq!(factory.implementer.told("seen-1"), "cart-before.png");
    assert_eq!(
        factory.reviewer.told("seen-1"),
        "cart-after.png\ncart-before.png"
    );
    let before = progress.pictures.before(&name("cart")).unwrap();
    assert_eq!(*before.commit(), base);
    let After::Picture(after) = progress.pictures.after(&name("cart"), &head) else {
        panic!("no picture after the work: {progress:?}");
    };
    assert_eq!(*after.commit(), head);
    let file = files(&factory).file(&name("cart"), Side::After).unwrap();
    assert_eq!(fs::read(file).unwrap(), PICTURE);

    let outputs = Outputs::of(&factory.bench.dir.path().join("records"));
    let told = outputs.told(|_| false, None).unwrap();
    let of_the_view: Vec<_> = told
        .iter()
        .filter(|output| output.program.as_str().contains("cart"))
        .map(|output| (output.program.as_str(), output.stage, output.end))
        .collect();
    let passed = Some(OutputEnd::Passed);
    assert_eq!(
        of_the_view,
        [
            ("view cart, before", OutputStage::Preparing, passed),
            ("view cart, after", OutputStage::Checking, passed),
        ]
    );
}

#[test]
fn a_run_that_begins_from_a_commit_of_others_is_made_ready_and_pictured_there() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    view(&mut factory, "cart", true, TAKEN);
    let bobs = BranchName::parse("bob/7-zero").unwrap();
    let shown = bob_pushes(&factory.bench, bobs.as_str(), "zero.rs", "Zero");
    let progress = go_on(&factory, begun_from(&factory, &bobs, &shown), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(looks(&factory)[0], format!("cart before {shown}"));
}

#[test]
fn a_picture_is_written_down_at_once_and_not_taken_again_when_the_run_goes_on_from_there() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    view(&mut factory, "cart", false, TAKEN);
    view(&mut factory, "bill", false, TAKEN);
    factory.stop_at = Some(State::Preparing);
    let mut written = Vec::new();
    go_on(&factory, begun(&factory, Pipeline::feature()), |progress| {
        written.push(serde_json::to_string(progress).unwrap());
    });
    assert_eq!(looks(&factory).len(), 1, "a stop starts no other");

    factory.stop_at = None;
    let first = serde_json::from_str(written.first().unwrap()).unwrap();
    let progress = go_on(&factory, first, |_| {});
    assert_eq!(*progress.run.state(), published());
    let base = progress.run.workplace().unwrap().base.clone();
    let head = published_head(&factory);
    assert_eq!(
        looks(&factory),
        [
            format!("cart before {base}"),
            format!("bill before {base}"),
            format!("cart after {head}"),
            format!("bill after {head}"),
        ]
    );
}

#[test]
fn each_commit_that_passes_the_required_checks_is_pictured_also_when_the_base_moved_under_it() {
    let review = format!("1) {REVISE}\n{APPROVE}");
    let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, &review, 1);
    view(&mut factory, "cart", false, TAKEN);
    let first = begun(&factory, Pipeline::feature());
    let base = first.run.workplace().unwrap().base.clone();
    let mut is_moved = false;
    let progress = go_on(&factory, first, |progress| {
        if *progress.run.state() == State::Publishing && !is_moved {
            is_moved = true;
            base_gets(&factory, "other.rs", "fn other() {}\n");
        }
    });
    assert_eq!(*progress.run.state(), published());
    let mut commits = commits_after(&factory);
    assert_eq!(commits.last(), Some(&published_head(&factory)));
    commits.dedup();
    assert_eq!(commits.len(), 3, "{commits:?}");
    assert_eq!(commits_after(&factory), commits);
    assert_ne!(progress.run.workplace().unwrap().base, base);
    let before = progress.pictures.before(&name("cart")).unwrap();
    assert_eq!(*before.commit(), base);
}

#[test]
fn a_run_that_goes_back_to_work_of_its_own_takes_no_picture_there_of_what_was_before_it() {
    let mut factory = doing(WORKS);
    // There is nothing to see before the work, so no picture is kept of that side.
    let shown = format!("grep -q skip_zero refund.rs && {TAKEN}");
    view(&mut factory, "bill", false, &shown);
    let begins = begun(&factory, Pipeline::feature());
    let base = begins.run.workplace().unwrap().base.clone();
    let says = [(1, more()), (2, back_after(1, true))];
    let progress = go_on_told(&factory, begins, &says, |_| {});
    let_the_pictures_go(&factory);
    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.run.turns().returns().len(), 1);
    let looks = looks(&factory);
    let before: Vec<_> = looks
        .iter()
        .filter(|look| look.contains(" before "))
        .collect();
    assert_eq!(before, [&format!("bill before {base}")]);
}

#[test]
fn work_on_an_open_pull_request_is_pictured_after_it_and_never_as_what_was_there_before() {
    let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, APPROVE, 0);
    view(&mut factory, "cart", false, TAKEN);
    // There was nothing to see before the work, and there is in a tree that holds it.
    let shown = format!("grep -q skip_zero refund.rs && {TAKEN}");
    view(&mut factory, "bill", false, &shown);
    let mut progress = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    let before = progress.pictures.before(&name("cart")).unwrap().clone();

    factory.began_at = Some(CommitSha::parse(&published_head(&factory)).unwrap());
    let up = TakenUp {
        place: progress.run.workplace().unwrap().clone(),
        said: Some(SaidToRun {
            key: SendingKey::parse("w-1").unwrap(),
            text: RunWords::parse("Remove the button.").unwrap(),
            pictures: WordPictures::default(),
            wish: None,
        }),
        brings: None,
        goes_back: None,
        as_it_is: None,
    };
    let up = Step::TakenUp(Box::new(up));
    progress.run = progress.run.after(up, Spent::default()).unwrap();
    let progress = go_on(&factory, progress, |_| {});
    let base = base_gets(&factory, "other.rs", "fn other() {}\n");
    let asked = asked_for(&mut factory, &base, progress);
    let progress = go_on(&factory, asked, |_| {});

    assert_eq!(*progress.run.state(), published());
    assert_eq!(progress.pictures.before(&name("cart")), Some(&before));
    assert_eq!(progress.pictures.before(&name("bill")), None);
    let mut commits = commits_after(&factory);
    assert_eq!((looks(&factory).len(), commits.len()), (8, 6));
    assert_eq!(commits.last(), Some(&published_head(&factory)));
    commits.dedup();
    assert_eq!(commits.len(), 3, "{commits:?}");
}

#[test]
fn work_that_fails_its_checks_or_is_not_the_last_is_not_pictured() {
    let mut factory = Factory::new(
        "1) echo 'fn refund() { skip_zero() }' > refund.rs; echo 'Skipped.' ;;\n\
         2) echo 'fn refund() { charge() }' > refund.rs; echo 'Charged.' ;;\n\
         *) echo 'fn refund() { skip_zero(); log() }' > refund.rs; echo 'Logged.' ;;",
        APPROVE,
        1,
    );
    view(&mut factory, "cart", false, TAKEN);
    let twice = pipeline(vec![
        ("skip", work("Skip the refund.")),
        ("skipped", required()),
        ("log", work("Log the refund.")),
        ("logged", required()),
    ]);
    let progress = go_on(&factory, factory.prepared(&twice), |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(factory.implementer.calls(), 3);
    assert_eq!(commits_after(&factory), [published_head(&factory)]);
}

/// A pipeline whose only step answers and changes nothing.
fn answering() -> Pipeline {
    let instructions = "Say why refunds are slow.".to_owned();
    pipeline(vec![(
        "research",
        Does::Answer {
            instructions,
            outcomes: Vec::new(),
        },
    )])
}

#[test]
fn a_run_that_changes_nothing_takes_no_picture() {
    let mut factory = Factory::new("*) echo 'It is in refund.rs.' ;;", APPROVE, 0);
    view(&mut factory, "cart", true, TAKEN);
    let progress = go_on(&factory, begun(&factory, &answering()), |_| {});
    assert_eq!(*progress.run.state(), State::Answered);
    assert!(looks(&factory).is_empty());
    assert!(progress.pictures.is_empty());
}

#[test]
fn a_view_that_is_not_needed_and_fails_leaves_the_reason_and_the_run_goes_on() {
    let review = format!("1) {REVISE}\n{APPROVE}");
    let mut factory = Factory::new(RIGHT_THEN_THE_BUTTON, &review, 1);
    // It fails before the work, and again once the first work was sent back.
    let then = format!("grep -q skip_zero refund.rs && ! grep -q button refund.rs && {TAKEN}");
    view(
        &mut factory,
        "cart",
        false,
        &format!("{{ {then}; }} || exit 75"),
    );
    let mut seen = Vec::new();
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |progress| {
        if *progress.run.state() == State::Reviewing {
            seen.push(files(&factory).file(&name("cart"), Side::After).is_some());
        }
    });
    assert_eq!(*progress.run.state(), published());
    assert_eq!(looks(&factory).len(), 3);
    assert_eq!(progress.pictures.before(&name("cart")), None);
    let head = CommitSha::parse(&published_head(&factory)).unwrap();
    assert_eq!(
        progress.pictures.after(&name("cart"), &head),
        missing("The command that takes the picture ended with exit code 75.")
    );
    assert!(seen.first().is_some_and(|there| *there));
    assert_eq!(files(&factory).file(&name("cart"), Side::After), None);
}

#[test]
fn a_needed_view_that_fails_after_the_work_holds_the_run_up_until_it_is_taken() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    factory.also_checks_by("echo checked >> ../../checked");
    view(&mut factory, "bill", false, TAKEN);
    view(
        &mut factory,
        "cart",
        true,
        &format!(
            "[ $YW_VIEW = after ] || exit 1; [ -e \"$HERE/well\" ] && {TAKEN} && exit; exit 75"
        ),
    );
    let mut held_up = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    assert_eq!(*held_up.run.state(), State::Checking);
    let why = held_up.run.held_up().unwrap();
    assert!(
        why.contains("'cart'") && why.contains("exit code 75"),
        "{why}"
    );
    assert_eq!(factory.reviewer.calls(), 0);
    let sides = |factory: &Factory| -> Vec<String> {
        let looks = looks(factory);
        let sides = looks.iter().map(|look| look.rsplit_once(' ').unwrap().0);
        sides.map(str::to_owned).collect()
    };
    assert_eq!(
        sides(&factory),
        [
            "bill before",
            "cart before",
            "bill after",
            "cart after",
            "cart after",
            "cart after",
        ]
    );

    fs::write(factory.bench.dir.path().join("well"), "").unwrap();
    held_up.run.go_on();
    let progress = go_on(&factory, held_up, |_| {});
    assert_eq!(*progress.run.state(), published());
    assert_eq!(sides(&factory)[6..], ["cart after"]);
    let checked = read(&factory.bench.dir.path().join("checked"));
    assert_eq!(checked.lines().count(), 2, "the checks judge it again");
    assert_eq!(progress.pictures.before(&name("cart")), None);
}

/// Whether the process whose number is in `file` ends within half a minute.
fn ends(file: &Path) -> bool {
    let number = read(file);
    let asked = Instant::now();
    while asked.elapsed() < Duration::from_secs(30) {
        let there = Command::new("kill").args(["-0", number.trim()]).output();
        if !there.unwrap().status.success() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn a_command_has_its_own_time_and_none_begins_that_could_take_the_time_of_the_run() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    view(
        &mut factory,
        "cart",
        false,
        "[ $YW_VIEW = after ] || exit 1; sleep 300 & echo $! > \"$HERE/helper\"; wait",
    );
    factory.settings.views[0].timeout = time::Duration::milliseconds(500);
    view(&mut factory, "bill", false, TAKEN);
    // The run has an hour for all of its work.
    factory.settings.views[1].timeout = time::Duration::minutes(16);
    let (mut checking, mut checked) = (None, None);
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |progress| {
        let worked = progress.run.spent().worked();
        match progress.run.state() {
            State::Checking => checking = Some(worked),
            State::Reviewing => {
                checked.get_or_insert(worked);
            }
            _ => {}
        }
    });
    assert_eq!(*progress.run.state(), published());
    let took = checked.unwrap() - checking.unwrap();
    assert!(took >= time::Duration::milliseconds(500), "{took}");
    let head = CommitSha::parse(&published_head(&factory)).unwrap();
    assert_eq!(
        progress.pictures.after(&name("cart"), &head),
        missing("The time of the command that takes the picture was up.")
    );
    assert_eq!(
        progress.pictures.after(&name("bill"), &head),
        missing("The run had too little time left to take the picture.")
    );
    assert!(looks(&factory).iter().all(|look| look.starts_with("cart ")));
    assert!(ends(&factory.bench.dir.path().join("helper")));
}

#[test]
fn a_command_that_changes_the_tree_ends_the_run_as_a_check_that_does() {
    let mut factory = Factory::new(RIGHT, APPROVE, 0);
    let then = format!("[ $YW_VIEW = after ] && echo 'an edit' >> refund.rs; {TAKEN}");
    view(&mut factory, "cart", false, &then);
    view(&mut factory, "bill", false, TAKEN);
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    assert!(
        matches!(progress.run.state(), State::Failed(Failure::WorkChanged(_))),
        "{progress:?}"
    );
    assert_eq!((factory.reviewer.calls(), factory.body()), (0, None));
    let after = commits_after(&factory);
    assert_eq!(after.len(), 1, "no other view is taken of a changed tree");
    let commit = CommitSha::parse(&after[0]).unwrap();
    assert_eq!(
        progress.pictures.after(&name("cart"), &commit),
        missing("No picture was taken of this commit.")
    );
}

#[test]
fn no_text_for_others_names_the_directory_of_the_pictures() {
    let mut factory = Factory::new("", APPROVE, 0);
    let views = factory.bench.dir.path().join("views");
    let said = format!("*) echo 'It is in {}/cart-after.png.' ;;", views.display());
    let log = factory.implementer.log.clone();
    factory.implementer = Scripted::new(log, &said);
    let progress = go_on(&factory, factory.prepared(&answering()), |_| {});
    let answers = progress.run.step_answers().iter();
    let texts: Vec<_> = answers.map(|answer| answer.text.as_str()).collect();
    assert_eq!(texts, ["It is in cart-after.png."]);
}

#[test]
fn a_journal_says_nothing_of_pictures_that_nobody_took_and_of_views_that_nobody_named() {
    let factory = Factory::new(RIGHT, APPROVE, 0);
    let written = serde_json::to_value(factory.prepared(Pipeline::feature())).unwrap();
    for field in ["pictures", "views", "no_views"] {
        assert_eq!(written.get(field), None);
    }
    let read: Progress = serde_json::from_value(written).unwrap();
    assert!(read.pictures.is_empty() && read.views.is_empty());
}

/// What an agent does that skips the refund with `more` and names the view `cart` with `caption`.
fn names_the_cart(more: &str, caption: &str) -> String {
    let answer = format!(
        r#"{{"title":"","why":"","changes":[],"summary":"Skipped.","assumptions":[],"questions":[],"reply":"","views":[{{"name":"cart","caption":"{caption}"}},{{"name":"basket","caption":"Another."}}],"no_views":"Nothing."}}"#
    );
    format!("echo 'fn refund() {{ skip_zero(); {more} }}' > refund.rs; echo '{answer}' ;;")
}

/// The path of a picture as an agent is told it.
fn picture(factory: &Factory, side: &str) -> String {
    let folder = fs::canonicalize(factory.bench.dir.path()).unwrap();
    format!("{}/views/cart-{side}.png", folder.display())
}

#[test]
fn the_reviewer_and_the_agent_that_mends_the_work_can_look_at_the_views_the_work_named() {
    let mut factory = Factory::new(
        &format!(
            "1) {}\n2) echo 'fn refund() {{ charge() }}' > refund.rs; echo 'Charged.' ;;\n*) {}",
            names_the_cart("", "The empty cart."),
            names_the_cart("log()", "The cart with a log.")
        ),
        &format!("1) {REVISE}\n{APPROVE}"),
        2,
    );
    view(&mut factory, "cart", false, TAKEN);
    view(&mut factory, "bill", false, TAKEN);
    factory.files = Some(FilesAtHand {
        folder: "/state/item-files".into(),
        names: vec!["3-steps.txt".to_owned()],
    });
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    assert_eq!(*progress.run.state(), published());

    let folder = fs::canonicalize(factory.bench.dir.path().join("views")).unwrap();
    let both = format!("/state/item-files\n{}", folder.display());
    let before = format!("Before: {}\n", picture(&factory, "before"));
    let after = format!("After: {}\n", picture(&factory, "after"));
    let (implementer, reviewer) = (&factory.implementer, &factory.reviewer);

    let first = implementer.prompt(1);
    assert!(first.contains("- `cart`\n- `bill`\n"), "{first}");
    assert!(!first.contains(&*folder.to_string_lossy()), "{first}");
    assert_eq!(implementer.readable(1), "/state/item-files");

    let shown = format!("## cart: The empty cart.\n{before}{after}</pictures>");
    for prompt in [reviewer.prompt(1), implementer.prompt(2)] {
        assert!(prompt.contains(&shown), "{prompt}");
    }
    // The second work says nothing of a view and fails its checks, which are the end of it.
    let third = implementer.prompt(3);
    assert!(!third.contains("<pictures"), "{third}");
    assert_eq!(implementer.readable(3), "/state/item-files");

    let shown = format!("## cart: The cart with a log.\n{before}{after}</pictures>");
    assert!(reviewer.prompt(2).contains(&shown));
    for told in [
        reviewer.readable(1),
        implementer.readable(2),
        reviewer.readable(2),
    ] {
        assert_eq!(told, both);
    }
}

#[test]
fn work_that_was_not_pictured_is_not_shown_by_a_picture_of_the_work_before_it() {
    let charges = names_the_cart("", "The empty cart.").replace("skip_zero", "charge");
    let mut factory = Factory::new(
        &format!(
            "1) {}\n2) {charges}\n*) {}",
            names_the_cart("", "The empty cart."),
            names_the_cart("log()", "The empty cart.")
        ),
        &format!("1) {REVISE}\n{APPROVE}"),
        2,
    );
    view(&mut factory, "cart", false, TAKEN);
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |_| {});
    assert_eq!(*progress.run.state(), published());
    let shown = format!(
        "Before: {}\nAfter: no picture. No picture was taken of this commit.\n",
        picture(&factory, "before")
    );
    let prompt = factory.implementer.prompt(3);
    assert!(prompt.contains(&shown), "{prompt}");
    assert!(!prompt.contains("cart-after.png"), "{prompt}");
}

#[test]
fn a_round_goes_on_without_pictures_that_are_not_on_the_machine_any_more() {
    let mut factory = Factory::new(
        &format!("*) {}", names_the_cart("", "The empty cart.")),
        APPROVE,
        0,
    );
    view(&mut factory, "cart", false, TAKEN);
    let folder = factory.bench.dir.path().join("views");
    let progress = go_on(&factory, begun(&factory, Pipeline::feature()), |progress| {
        if *progress.run.state() == State::Reviewing && folder.exists() {
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
            fs::remove_dir_all(&folder).unwrap();
        }
    });
    assert_eq!(*progress.run.state(), published());
    let prompt = factory.reviewer.prompt(1);
    let shown = "<pictures>\n## cart: The empty cart.\n\
         Before: no picture. What it shows may be new.\n\
         After: no picture. It is not on this machine any more.\n</pictures>";
    assert!(prompt.contains(shown), "{prompt}");
    assert_eq!(factory.reviewer.readable(1), "");
}

#[test]
fn a_step_that_answers_hears_nothing_of_views_and_the_next_work_is_given_none_to_look_at() {
    let mut factory = Factory::new(
        &format!(
            "1) echo 'It is in refund.rs.' ;;\n2) {}\n*) {}",
            names_the_cart("", "The empty cart."),
            names_the_cart("log()", "The empty cart.")
        ),
        APPROVE,
        0,
    );
    view(&mut factory, "cart", false, TAKEN);
    let instructions = "Say where refunds are.".to_owned();
    let steps = pipeline(vec![
        (
            "look",
            Does::Answer {
                instructions,
                outcomes: Vec::new(),
            },
        ),
        ("skip", work("Skip the refund.")),
        ("skipped", required()),
        ("log", work("Log the refund.")),
        ("logged", required()),
    ]);
    let progress = go_on(&factory, begun(&factory, &steps), |_| {});
    assert_eq!(*progress.run.state(), published());
    let agent = &factory.implementer;
    assert!(!agent.prompt(1).contains("picture"), "{}", agent.prompt(1));
    for call in [2, 3] {
        let prompt = agent.prompt(call);
        assert!(prompt.contains("- `cart`\n"), "{prompt}");
        assert!(!prompt.contains("<pictures"), "{prompt}");
    }
    let readable = [1, 2, 3].map(|call| agent.readable(call));
    assert_eq!(readable, ["", "", ""]);
}

#[test]
fn a_run_without_views_keeps_nothing_an_agent_names_and_nobody_hears_of_pictures() {
    let factory = Factory::new(
        &format!("*) {}", names_the_cart("log()", "The empty cart.")),
        &format!("1) {REVISE}\n{APPROVE}"),
        1,
    );
    let mut written = Vec::new();
    let progress = factory.work_with(|progress| {
        written.push(serde_json::to_value(progress).unwrap());
    });
    assert_eq!(progress.run.fixes(), 1);
    for progress in written {
        assert_eq!(
            (progress.get("views"), progress.get("no_views")),
            (None, None)
        );
    }
    for agent in [&factory.implementer, &factory.reviewer] {
        for call in [1, 2] {
            let prompt = agent.prompt(call);
            assert!(!prompt.contains("picture"), "{prompt}");
            assert_eq!(agent.readable(call), "");
        }
    }
}

#[test]
fn views_that_a_run_named_are_not_shown_once_its_settings_have_none() {
    let mut factory = Factory::new(
        &format!("*) {}", names_the_cart("", "The empty cart.")),
        APPROVE,
        0,
    );
    view(&mut factory, "cart", false, TAKEN);
    factory.stop_at = Some(State::Reviewing);
    let mut named = None;
    go_on(&factory, begun(&factory, Pipeline::feature()), |progress| {
        if *progress.run.state() == State::Reviewing {
            named.get_or_insert(progress.clone());
        }
    });
    let named = named.unwrap();
    assert_eq!(named.views.len(), 1);

    factory.stop_at = None;
    factory.settings.views.clear();
    let progress = go_on(&factory, named, |_| {});
    assert_eq!(*progress.run.state(), published());
    let prompt = factory.reviewer.prompt(1);
    assert!(!prompt.contains("picture"), "{prompt}");
    assert_eq!(factory.reviewer.readable(1), "");
}
