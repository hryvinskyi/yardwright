use time::Duration;

use super::*;

const WRITTEN: &str = "contract = 1\ntitle = 'Quick'\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n";

/// The descriptions of a checkout in which the pipeline `quick` says `WRITTEN`.
fn described() -> (tempfile::TempDir, Descriptions) {
    let place = tempfile::tempdir().unwrap();
    let directory = place.path().join("pipelines");
    fs::create_dir(&directory).unwrap();
    fs::write(directory.join("quick.toml"), WRITTEN).unwrap();
    (place, Descriptions(directory))
}

fn quick() -> PipelineName {
    PipelineName::parse("quick").unwrap()
}

#[test]
fn each_text_that_runs_begin_with_is_one_version_and_is_compared_with_the_file_as_it_is() {
    let (_place, descriptions) = described();
    let file = descriptions.0.join("quick.toml");
    let of = || Described::of(&quick(), &descriptions).unwrap();
    let told = |from, to| {
        let described = of();
        Difference::of(&described, from, to).map(|(_, text)| text)
    };
    assert_eq!(
        Listed::of(&of()).text(),
        "No run began with the pipeline quick here yet, and nobody saved it from the browser.\n"
    );
    assert_eq!(told(None, None).unwrap_err().code, "no_pipeline_versions");

    descriptions.begun_with(&quick()).unwrap();
    descriptions.begun_with(&quick()).unwrap();
    let listed = Listed::of(&of()).text();
    assert!(listed.ends_with("The file is version 1.\n"), "{listed}");
    let same = "Version 1 of quick and the file as it is say the same.\n";
    assert_eq!(told(None, None).unwrap(), same);

    fs::write(&file, WRITTEN.replace("'Quick'", "'Quicker'")).unwrap();
    let listed = Listed::of(&of()).text();
    assert!(listed.contains("changed since version 1"), "{listed}");
    let changed = "@@ line 1, now 1 @@\n  contract = 1\n- title = 'Quick'\n+ title = 'Quicker'\n  \
         [[steps]]\n  name = 'write'\n  does = 'work'\n";
    let now = told(None, None).unwrap();
    assert_eq!(
        now,
        format!("From version 1 of quick to the file as it is\n{changed}")
    );

    descriptions.begun_with(&quick()).unwrap();
    assert_eq!(
        told(None, None).unwrap(),
        now,
        "the last version is the file itself"
    );
    fs::remove_file(&file).unwrap();
    let between = told(Some(1), Some(2)).unwrap();
    assert_eq!(
        between,
        format!("From version 1 of quick to version 2\n{changed}")
    );
    assert_eq!(
        told(Some(3), Some(2)).unwrap_err().code,
        "unknown_pipeline_version"
    );
    assert_eq!(told(None, None).unwrap_err().code, "unreadable_pipeline");
}

#[test]
fn versions_that_cannot_be_read_are_left_as_they_are_and_stop_no_run() {
    let (_place, descriptions) = described();
    let kept = descriptions.versions(&quick());
    fs::create_dir_all(&kept.0).unwrap();
    fs::write(kept.0.join(KEPT), "half a fi").unwrap();
    descriptions.begun_with(&quick()).unwrap();
    assert_eq!(fs::read_to_string(kept.0.join(KEPT)).unwrap(), "half a fi");
    let refused = Described::of(&quick(), &descriptions).err().unwrap();
    assert_eq!(refused.code, "unreadable_pipeline_versions");
}

#[test]
fn the_oldest_version_goes_first_and_no_number_is_given_twice() {
    let place = tempfile::tempdir().unwrap();
    let versions = Versions::in_dir(place.path().join("quick"));
    let first = OffsetDateTime::UNIX_EPOCH;
    for (text, minutes) in (0..=MOST).zip(0..) {
        let now = first + Duration::minutes(minutes);
        versions.keep(&text.to_string(), now).unwrap();
    }
    let kept = versions.all().unwrap();
    assert_eq!(kept.len(), MOST);
    let ends = (kept.first().unwrap(), kept.last().unwrap());
    assert_eq!((ends.0.number, ends.0.text.as_str()), (2, "1"));
    assert_eq!((ends.1.number, ends.1.text.as_str()), (101, "100"));
}
