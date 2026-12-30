//! What came of a measurement.

use std::collections::BTreeMap;

use yw_code_graph::measuring::{
    Around, Finding, Group, Kind, Leads, MOST_ROOTS, Placed, Spread, Tally,
};
use yw_code_model::gaps::GapReason;
use yw_secret::model::shown;

use super::{Parts, count};
use crate::commands::code::measure::{Build, Builds, Report, Sizes};

pub(in crate::commands::code) fn measured(report: &Report) -> String {
    let mut told = Parts::new(head(report));
    let scores = &report.scores;
    told.add("Relations", scores.around.iter().map(group));
    let false_proofs = scores.proven_wrong.len();
    told.say(&format!("Told as proven and wrong: {false_proofs}"));
    told.add("Proven and wrong", scores.proven_wrong.iter().map(finding));
    told.add(
        "Told as proven, though the code does not prove it",
        scores.proven_open.iter().map(finding),
    );
    told.add("Wrong", scores.wrong.iter().map(finding));
    told.add("Missed", scores.missed.iter().map(finding));
    told.add(
        "These questions lead to no definition, or to several",
        scores.without_start.iter().map(|id| shown(id)),
    );
    told.add(
        "The limit of time ended these questions, which count nowhere",
        scores.out_of_time.iter().map(|id| shown(id)),
    );
    if scores.types.questions > 0 {
        let (right, all) = (scores.types.right, scores.types.questions);
        told.say(&format!("Types: {right} of {all} right"));
    }
    if scores.searches.questions > 0 {
        let (found, all) = (scores.searches.found, scores.searches.questions);
        told.add(
            &format!("Searches: {found} of {all} among the first {MOST_ROOTS}"),
            scores.searches.places.iter().map(placed),
        );
    }
    told.add("Where the references lead", references(&report.references));
    let times = [("cold", report.times.cold), ("warm", report.times.warm)];
    told.add(
        "Times of an answer",
        times.into_iter().filter_map(|(which, times)| {
            let Spread {
                p50, p95, largest, ..
            } = times?;
            Some(format!(
                "{which}  p50 {p50:.1} ms · p95 {p95:.1} ms · largest {largest:.1} ms"
            ))
        }),
    );
    told.add(
        "The limit of time ended these answers while their times were taken",
        report.times.out_of_time.iter().map(|id| shown(id)),
    );
    told.add("Reading the commit", builds(&report.builds));
    told.add("Sizes", sizes(&report.sizes));
    let memory = [
        ("after the commit was read", report.memory.after_build),
        ("of the whole run", report.memory.whole_run),
    ];
    told.add(
        "Largest memory",
        memory
            .into_iter()
            .filter_map(|(until, bytes)| Some(format!("{until}  {}", count(bytes?, "byte")))),
    );
    told.add(
        "What the numbers do not cover",
        report.notes.map(str::to_owned),
    );
    told.end()
}

fn head(report: &Report) -> String {
    let what = &report.what;
    let warning = if what.debug_build {
        "This is a debug build of yw: its times mean nothing.\n"
    } else {
        ""
    };
    let processors = what.processors.map_or_else(String::new, |processors| {
        let processors = u64::try_from(processors.get()).unwrap_or(u64::MAX);
        format!(" with {}", count(processors, "processor"))
    });
    let index = match &what.index {
        Some(index) => format!("with the index of {}", shown(index.build.as_str())),
        None => "without the index of a build".to_owned(),
    };
    let questions = u64::try_from(what.questions).unwrap_or(u64::MAX);
    format!(
        "{warning}yw {} on {} {}{processors}\nThe commit {}, {index}\n{}, {}",
        what.yw,
        what.system,
        what.processor,
        what.commit,
        count(questions, "question"),
        count(what.runs.into(), "run"),
    )
}

fn group(group: &Group) -> String {
    let asked = match group.around {
        Around::UsedBy(Kind::Calls) => "who calls it",
        Around::UsedBy(Kind::References) => "who refers to it",
        Around::Uses(Kind::Calls) => "what it calls",
        Around::Uses(Kind::References) => "what it refers to",
        Around::Implementations => "what may run in its place",
    };
    format!(
        "{asked}  {} · {} expected · {} right · {} wrong · {} missed · precision {} · recall {}",
        count(group.questions.into(), "question"),
        group.expected,
        group.right,
        group.wrong,
        group.missed,
        share(group.precision),
        share(group.recall),
    )
}

fn share(share: Option<f64>) -> String {
    share.map_or_else(|| "none".to_owned(), |share| format!("{share:.3}"))
}

fn finding(finding: &Finding) -> String {
    format!("{}  {}", shown(&finding.id), shown(&finding.definition))
}

fn placed(placed: &Placed) -> String {
    let id = shown(&placed.id);
    match placed.place {
        Some(place) => format!("{id}  place {place}"),
        None => format!("{id}  not among them"),
    }
}

fn references(tally: &Tally) -> Vec<String> {
    let mut lines = Vec::new();
    for (language, of_language) in tally {
        for (what, leads) in [
            ("calls", &of_language.calls),
            ("other uses", &of_language.others),
        ] {
            lines.push(format!("{language}, {what}  {}", leads_in_words(leads)));
            lines.extend(reasons(&leads.reasons));
        }
        if !of_language.left_open.is_empty() {
            lines.push(format!("{language}, places that the reader left open"));
            lines.extend(reasons(&of_language.left_open));
        }
    }
    lines
}

fn reasons(all: &BTreeMap<GapReason, u64>) -> impl Iterator<Item = String> {
    all.iter()
        .map(|(reason, times)| format!("  {times}  {}", reason.words()))
}

fn leads_in_words(leads: &Leads) -> String {
    format!(
        "{} in all · {} proven · {} only possible · {} into other packages · {} to no definition · {} \
         nowhere known",
        leads.all(),
        leads.proven,
        leads.possible,
        leads.outside,
        leads.no_definition,
        leads.nowhere,
    )
}

fn builds(builds: &Builds) -> Vec<String> {
    let line = |how: &str, build: &Build| {
        let parsed = count(build.parsed, "file");
        format!(
            "{how}  {:.1} ms · {parsed} parsed · {} reused",
            build.ms, build.reused
        )
    };
    vec![
        line("from nothing", &builds.from_nothing),
        line("again", &builds.again),
        match &builds.from_parent {
            Some(from) => line(&format!("from {}", from.parent), &from.build),
            None => "from its first parent  left out: this clone does not have it".to_owned(),
        },
    ]
}

fn sizes(sizes: &Sizes) -> Vec<String> {
    let mut lines = vec![format!("the store  {}", count(sizes.store, "byte"))];
    if let Some(answers) = &sizes.answers {
        let largest = u64::try_from(answers.largest).unwrap_or(u64::MAX);
        lines.push(format!(
            "an answer  p50 {} · p95 {} · largest {}",
            answers.p50,
            answers.p95,
            count(largest, "byte")
        ));
    }
    lines
}
