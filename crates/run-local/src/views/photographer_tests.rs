//! What a command has to leave to have taken a picture, with real commands.

use std::ffi::OsString;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use tempfile::TempDir;

use yw_domain::run::view::ViewName;
use yw_run::RunKey;
use yw_run::output::OutputStage;

use super::*;
use crate::environment::{Environment, Owner};
use crate::outputs::StageRecords;

/// What every picture here begins with: it is two pixels wide and one high.
const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x02\0\0\0\x01";

const HOUR: Duration = Duration::from_secs(60 * 60);

/// A tree with a commit's work in it, and beside it what the commands need.
struct Studio {
    dir: TempDir,
}

impl Studio {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join("tree")).unwrap();
        let largest = usize::try_from(Picture::MAX_BYTES).unwrap();
        for (name, size) in [
            ("small", PICTURE.len()),
            ("largest", largest),
            ("larger", largest + 1),
        ] {
            let mut content = PICTURE.to_vec();
            content.resize(size, 0);
            fs::write(dir.path().join(name), content).unwrap();
        }
        Self { dir }
    }

    /// What came of `command` for a view with a minute for it, `left` before the run's time is up.
    fn take(
        &self,
        command: &str,
        needed: bool,
        side: Side,
        left: Duration,
    ) -> Result<Photographed, CheckedOutcome> {
        let here = self.dir.path();
        let own = |name: &str| match name {
            "PATH" => std::env::var_os("PATH"),
            "HOME" => Some(OsString::from(here)),
            _ => None,
        };
        let commands = Commands::new(
            Environment::new(&own, &[]),
            Duration::from_millis(100),
            Arc::default(),
        );
        let waits = vec![Duration::from_millis(1); 2];
        let view = ViewCommand {
            name: ViewName::parse("cart").unwrap(),
            command: format!("echo run >> \"$HOME/runs\"; {command}"),
            needed,
            timeout: time::Duration::MINUTE,
        };
        let commit = CommitSha::parse(&"a".repeat(40)).unwrap();
        let wanted = WantedPicture {
            view: &view,
            side,
            commit: &commit,
        };
        let stage = OutputStage::Checking;
        let records = StageRecords::make(here, "records".to_owned(), stage, 1).unwrap();
        let run = RunKey::parse("r-1").unwrap();
        let place = Place {
            owner: Owner::run(&run),
            tree: &here.join("tree"),
            records: &records,
        };
        Photographer::new(&commands, &waits).take(wanted, place, || left, || Ok(()))
    }

    /// How many commands were started since this was asked last.
    fn runs(&self) -> usize {
        let runs = self.dir.path().join("runs");
        let count = fs::read_to_string(&runs).map_or(0, |runs| runs.lines().count());
        let _ = fs::remove_file(runs);
        count
    }
}

fn why(taken: Result<Photographed, CheckedOutcome>) -> Option<NoPicture> {
    match taken.unwrap() {
        Photographed::Picture(..) => None,
        Photographed::Nothing { why, .. } => Some(why),
    }
}

#[test]
fn a_picture_is_a_regular_png_file_within_the_limits_of_a_command_that_succeeded() {
    let studio = Studio::new();
    let leaves = |file: &str| format!("cp \"$HOME/{file}\" \"$YW_VIEW_FILE\"");
    for (command, expected) in [
        (leaves("small"), None),
        (leaves("largest"), None),
        (leaves("larger"), Some(NoPicture::TooLarge)),
        (
            format!("{}; exit 3", leaves("small")),
            Some(NoPicture::Exited(3)),
        ),
        ("kill -9 $$".to_owned(), Some(NoPicture::EndedBySignal)),
        ("true".to_owned(), Some(NoPicture::NoFile)),
        (
            "ln -s \"$HOME/small\" \"$YW_VIEW_FILE\"".to_owned(),
            Some(NoPicture::NotPng),
        ),
        (
            "mkdir \"$YW_VIEW_FILE\"".to_owned(),
            Some(NoPicture::NotPng),
        ),
        (
            "echo '<html>' > \"$YW_VIEW_FILE\"".to_owned(),
            Some(NoPicture::NotPng),
        ),
        (
            format!("{}; chmod 0 \"$YW_VIEW_FILE\"", leaves("small")),
            Some(NoPicture::NotPng),
        ),
    ] {
        let taken = studio.take(&command, false, Side::After, HOUR);
        assert_eq!(why(taken), expected, "{command}");
    }
}

#[test]
fn a_picture_is_known_by_its_bytes_and_names_the_commit_it_was_taken_of() {
    let studio = Studio::new();
    let command = "cp \"$HOME/small\" \"$YW_VIEW_FILE\"";
    let taken = studio.take(command, false, Side::After, HOUR).unwrap();
    let Photographed::Picture(picture, content) = taken else {
        panic!("no picture was taken");
    };
    assert_eq!(content, PICTURE);
    assert_eq!(
        picture.sha256().as_str(),
        "baf7433a1f43d6b42049222110714b3bb670ec72773b4d4ab4ba6d3c7c561e25"
    );
    assert_eq!((picture.size().width, picture.size().height), (2, 1));
    assert_eq!(picture.bytes(), u64::try_from(PICTURE.len()).unwrap());
    assert_eq!(picture.commit().as_str(), "a".repeat(40));
}

#[test]
fn a_command_finds_an_empty_place_of_its_own_and_is_told_which_side_it_takes() {
    let studio = Studio::new();
    // The second run would find what the first one left, if they had one place.
    for (side, word) in [(Side::Before, "before"), (Side::After, "after")] {
        let command = format!(
            "[ \"$YW_VIEW\" = {word} ] && cd \"$(dirname \"$YW_VIEW_FILE\")\" && \
             [ -z \"$(ls -A)\" ] && [ \"$(ls -ld . | cut -c 1-10)\" = drwx------ ] && \
             touch left && cp \"$HOME/small\" \"$YW_VIEW_FILE\""
        );
        let taken = studio.take(&command, false, side, HOUR);
        assert_eq!(why(taken), None, "{word}");
    }
    let records = fs::read_dir(studio.dir.path().join("records")).unwrap();
    let left = records.map(|entry| entry.unwrap().path());
    assert_eq!(left.filter(|path| path.is_dir()).count(), 0);
}

#[test]
fn only_a_needed_picture_from_after_the_work_is_tried_again_when_the_work_is_not_at_fault() {
    let studio = Studio::new();
    for (needed, side, code, runs) in [
        (true, Side::After, 75, 3),
        (true, Side::After, 1, 1),
        (true, Side::Before, 75, 1),
        (false, Side::After, 75, 1),
    ] {
        let taken = studio.take(&format!("exit {code}"), needed, side, HOUR);
        assert_eq!(why(taken), Some(NoPicture::Exited(code)));
        assert_eq!(studio.runs(), runs, "{needed} {side:?} {code}");
    }
}

#[test]
fn a_picture_that_is_not_needed_is_begun_only_while_four_times_its_time_is_left() {
    let studio = Studio::new();
    let enough = Duration::from_secs(4 * 60);
    let less = enough - Duration::from_millis(1);
    for (needed, side, left, expected) in [
        (false, Side::After, enough, NoPicture::NoFile),
        (false, Side::After, less, NoPicture::NoTimeLeft),
        (true, Side::Before, less, NoPicture::NoTimeLeft),
        (true, Side::After, less, NoPicture::NoFile),
    ] {
        assert_eq!(why(studio.take("true", needed, side, left)), Some(expected));
        let begun = usize::from(expected == NoPicture::NoFile);
        assert_eq!(studio.runs(), begun, "{needed} {side:?} {left:?}");
    }
}

#[test]
fn a_command_at_work_when_the_time_of_the_run_is_up_ends_the_run_and_is_no_missing_picture() {
    let studio = Studio::new();
    let taken = studio.take("sleep 30", true, Side::After, Duration::from_millis(200));
    assert!(matches!(taken, Err(CheckedOutcome::OutOfTime)));
}
