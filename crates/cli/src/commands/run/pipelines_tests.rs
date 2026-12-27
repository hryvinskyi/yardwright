use std::os::unix::fs::symlink;

use yw_run_local::RunFile;

use super::*;

const WITH_REVIEW: &str = "contract = 1\ntitle = 'Read by another'\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n\
    [[steps]]\nname = 'review'\ndoes = 'review'\n";

const WITHOUT_REVIEW: &str = "contract = 1\ntitle = 'Read by nobody'\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n";

fn descriptions(files: &[(&str, &str)]) -> (tempfile::TempDir, Descriptions) {
    let place = tempfile::tempdir().unwrap();
    let directory = place.path().join("pipelines");
    fs::create_dir(&directory).unwrap();
    for (file, text) in files {
        fs::write(directory.join(file), text).unwrap();
    }
    (place, Descriptions(directory))
}

fn name(name: &str) -> PipelineName {
    PipelineName::parse(name).unwrap()
}

/// The rows of run settings that say `lines`.
fn rows(descriptions: Descriptions, lines: &str) -> Rows {
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    let file = RunFile::parse(&format!("[run]\n{lines}\n{checks}")).unwrap();
    Rows::by(descriptions, file.pipelines().unwrap())
}

#[test]
fn only_a_file_that_lies_in_the_directory_itself_under_the_name_of_a_pipeline_describes_one() {
    let (place, descriptions) = descriptions(&[
        ("fit.toml", WITHOUT_REVIEW),
        ("Bug.toml", WITHOUT_REVIEW),
        ("feature.toml", WITHOUT_REVIEW),
        ("notes.txt", WITHOUT_REVIEW),
    ]);
    let outside = place.path().join("outside.toml");
    fs::write(&outside, WITHOUT_REVIEW).unwrap();
    symlink(&outside, descriptions.0.join("linked.toml")).unwrap();
    fs::create_dir(descriptions.0.join("nested.toml")).unwrap();
    let all = descriptions.all().unwrap();
    let told: Vec<(&str, Option<&str>)> = all
        .iter()
        .map(|(file, found)| {
            let why = found.as_ref().err().map(|unfit| match unfit {
                Unfit::Name => "name",
                Unfit::Linked => "link",
                Unfit::NoFile => "no file",
                Unfit::Missing(_) | Unfit::Unreadable => "unread",
                Unfit::Description(_) => "description",
            });
            (file.as_str(), why)
        })
        .collect();
    assert_eq!(
        told,
        [
            ("Bug.toml", Some("name")),
            ("feature.toml", Some("description")),
            ("fit.toml", None),
            ("linked.toml", Some("link")),
            ("nested.toml", Some("no file")),
            ("notes.txt", Some("name")),
        ]
    );
    assert!(
        descriptions
            .pipeline(&name("feature"))
            .unwrap()
            .is_feature()
    );

    // The whole directory can be a link to somewhere a branch reaches, too.
    let linked = place.path().join("linked");
    symlink(&descriptions.0, &linked).unwrap();
    let fit = Descriptions(linked).pipeline(&name("fit"));
    assert!(matches!(fit, Err(Unfit::Linked)));
}

#[test]
fn what_may_repeat_a_description_stays_on_the_machine_and_that_there_is_none_does_not() {
    let (_place, descriptions) = descriptions(&[("odd.toml", "secret = 'example'")]);
    let odd = descriptions.named(&name("odd")).unwrap_err();
    assert!(odd.message.contains("odd.toml"), "{}", odd.message);
    assert_eq!(
        odd.told.as_deref(),
        Some("The pipeline odd of this checkout cannot be used.")
    );
    assert_eq!(descriptions.named(&name("gone")).unwrap_err().told, None);
}

#[test]
fn a_reviewer_is_needed_as_far_as_the_pipelines_the_settings_lead_to_can_be_followed() {
    let bug = "[[run.pipelines]]\nlabel = 'bug'\nuse =";
    for (lines, reviews) in [
        (String::new(), &[true][..]),
        ("pipeline = 'without'".to_owned(), &[false]),
        (format!("{bug} 'without'"), &[true, false]),
        (format!("{bug} 'gone'"), &[true]),
        (format!("pipeline = 'gone'\n{bug} 'without'"), &[false]),
        (format!("pipeline = 'gone'\n{bug} 'with'"), &[true]),
        ("pipeline = 'gone'".to_owned(), &[]),
    ] {
        let (_place, descriptions) =
            descriptions(&[("with.toml", WITH_REVIEW), ("without.toml", WITHOUT_REVIEW)]);
        let rows = rows(descriptions, &lines);
        let needed: Vec<bool> = rows.reviews().collect();
        assert_eq!(needed, reviews, "{lines}");
        assert_eq!(rows.refusal().is_some(), reviews.is_empty(), "{lines}");
    }
}
