use std::collections::BTreeMap;
use std::os::unix::fs::symlink;

use yw_domain::run::pipeline::{MachinePipelines, PipelineChoice, PipelineTitle};
use yw_run_local::RunFile;

use super::*;

const WITH_REVIEW: &str = "contract = 1\ntitle = 'Read by another'\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n\
    [[steps]]\nname = 'review'\ndoes = 'review'\n";

const WITHOUT_REVIEW: &str = "contract = 1\ntitle = 'Read by nobody'\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n";

const REVIEWED_ON_ONE_WAY: &str = "contract = 2\ntitle = 'Sorted'\n\
    [[steps]]\nname = 'sort'\ndoes = 'answer'\ninstructions = 'Sort it.'\noutcomes = ['bug', 'typo']\n\
    [[steps]]\nname = 'write'\ndoes = 'work'\n[[steps]]\nname = 'checks'\ndoes = 'checks'\n\
    [[steps]]\nname = 'review'\ndoes = 'review'\nwhen = { sort = ['bug'] }\n";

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

/// Run settings that say `lines`.
fn settings(lines: &str) -> RunFile {
    let checks = "[[run.checks]]\nname = 'tests'\ncommand = 'true'\n";
    RunFile::parse(&format!("[run]\n{lines}\n{checks}")).unwrap()
}

/// What a machine offers whose run settings say `lines`.
fn offer(descriptions: &Descriptions, lines: &str) -> Offer {
    Offer::by(descriptions, settings(lines).pipelines().unwrap())
}

/// Rows of the run settings that lead to these pipelines, each by a label of its own.
fn leading_to(pipelines: &[&str]) -> String {
    let rows = pipelines.iter().map(|pipeline| {
        format!("[[run.pipelines]]\nlabel = 'to {pipeline}'\nuse = '{pipeline}'\n")
    });
    rows.collect()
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
    let linked = Descriptions(linked);
    let fit = linked.pipeline(&name("fit"));
    assert!(matches!(fit, Err(Unfit::Linked)));
    let not_there = linked.pipeline(&name("plan-first")).unwrap();
    assert_eq!(not_there.title(), "A plan you approve first");
}

#[test]
fn the_owners_own_plan_first_is_followed_in_place_of_yws_and_one_that_does_not_fit_is_refused() {
    let (_place, none) = descriptions(&[]);
    let followed = none.named(&name("plan-first")).unwrap();
    assert_eq!(followed.title(), "A plan you approve first");

    let (_place, own) = descriptions(&[("plan-first.toml", WITHOUT_REVIEW)]);
    let followed = own.named(&name("plan-first")).unwrap();
    assert_eq!(followed.title(), "Read by nobody");
    let offered = offer(&own, "");
    let title = PipelineTitle::parse("Read by nobody").unwrap();
    assert_eq!(
        offered.named[&name("plan-first")],
        PipelineChoice::Fit(title)
    );
    assert!(offered.has_unreviewed);

    let (_place, odd) = descriptions(&[("plan-first.toml", "contract = 1")]);
    let refused = odd.named(&name("plan-first")).unwrap_err();
    assert!(
        refused.message.contains("plan-first.toml"),
        "{}",
        refused.message
    );
    let offered = offer(&odd, "");
    assert_eq!(offered.named[&name("plan-first")], PipelineChoice::Unfit);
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
fn a_machine_names_the_pipelines_of_yw_and_each_described_there_by_its_title_or_as_unfit() {
    let hidden = WITH_REVIEW.replace("Read by", "Read\u{fe0f} by");
    let (_place, descriptions) = descriptions(&[
        ("fit.toml", WITH_REVIEW),
        ("hidden.toml", &hidden),
        ("odd.toml", "secret = 'example'"),
        ("notes.txt", WITH_REVIEW),
    ]);
    let offer = offer(&descriptions, "pipeline = 'gone'");
    let title = |title: &str| PipelineChoice::Fit(PipelineTitle::parse(title).unwrap());
    let named = [
        ("feature", title(Pipeline::feature().title())),
        ("plan-first", title("A plan you approve first")),
        ("fit", title("Read by another")),
        ("hidden", title("Read by another")),
        ("odd", PipelineChoice::Unfit),
    ];
    let named = named.map(|(pipeline, choice)| (name(pipeline), choice));
    assert_eq!(offer.named, BTreeMap::from(named));
    assert_eq!(offer.left_out, []);
}

#[test]
fn of_too_many_pipelines_those_the_settings_lead_to_are_named_first_and_then_the_others_by_name() {
    let numbered: Vec<String> = (1..=17)
        .map(|number| format!("p{number:02}.toml"))
        .collect();
    let mut files: Vec<(&str, &str)> = numbered
        .iter()
        .map(|file| (file.as_str(), WITHOUT_REVIEW))
        .collect();
    // By the names of their files 'p17-b' would come before 'p17'. The file with the name of the
    // usual one describes none, so it takes no place.
    files.extend(
        [
            "feature.toml",
            "p17-b.toml",
            "plan-first.toml",
            "usual.toml",
            "wrong.toml",
        ]
        .map(|file| (file, WITHOUT_REVIEW)),
    );
    let (_place, descriptions) = descriptions(&files);
    let rows = leading_to(&["wrong", "plan-first"]);
    let offer = offer(&descriptions, &format!("pipeline = 'usual'\n{rows}"));
    assert_eq!(offer.named.len(), MachinePipelines::MAX);
    assert_eq!(offer.left_out, [name("p17"), name("p17-b")]);
}

#[test]
fn the_pipelines_of_yw_are_named_however_many_others_the_settings_lead_to() {
    let others: Vec<String> = (1..=19).map(|number| format!("p{number:02}")).collect();
    let files: Vec<String> = others.iter().map(|other| format!("{other}.toml")).collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|file| (file.as_str(), WITHOUT_REVIEW))
        .collect();
    let (_place, descriptions) = descriptions(&files);
    let others: Vec<&str> = others.iter().map(String::as_str).collect();
    let offer = offer(&descriptions, &leading_to(&others));
    for of_yw in ["feature", "plan-first"] {
        assert!(offer.named.contains_key(&name(of_yw)), "{of_yw}");
    }
    assert_eq!(offer.left_out, [name("p19")]);
}

#[test]
fn a_run_without_a_review_can_be_started_where_a_description_without_one_fits_whoever_leads_to_it()
{
    for (files, unreviewed) in [
        (&[("with.toml", WITH_REVIEW)][..], false),
        (&[("without.toml", WITHOUT_REVIEW)], true),
        (&[("without.toml", "contract = 1")], false),
        // One way of it has a review, and whoever follows it is told of the other by the pull request.
        (&[("sorted.toml", REVIEWED_ON_ONE_WAY)], false),
    ] {
        let (_place, descriptions) = descriptions(files);
        let offer = offer(&descriptions, "");
        assert_eq!(offer.has_unreviewed, unreviewed, "{files:?}");
    }
}

#[test]
fn a_run_may_publish_unless_every_way_leads_to_a_pipeline_that_only_answers() {
    let answers = "contract = 1\ntitle = 'An answer'\n\
        [[steps]]\nname = 'research'\ndoes = 'answer'\ninstructions = 'Answer.'\n";
    let files = [("answers.toml", answers), ("works.toml", WITHOUT_REVIEW)];
    let (_place, descriptions) = descriptions(&files);
    let others = |pipeline: &str| format!("pipeline = '{pipeline}'\n");
    for (lines, may_publish) in [
        (leading_to(&["answers"]), true),
        (others("answers"), false),
        (others("answers") + &leading_to(&["answers"]), false),
        (others("answers") + &leading_to(&["works"]), true),
        (others("missing"), true),
    ] {
        let rows = Rows::by(&descriptions, settings(&lines).pipelines().unwrap());
        assert_eq!(rows.may_publish(), may_publish, "{lines}");
    }
}
