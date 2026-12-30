//! What is known of a checkout, and how current that is.

use yw_code_graph::{
    Adapter, AnchorReport, Artifact, Census, Evidence, Kept, Observed, Part, Status, Synchronised,
    Verdict,
};
use yw_code_model::reader::BindingSource;
use yw_secret::model::shown;

use super::{Parts, count, gap, view};

pub(in crate::commands::code) fn census(census: &Census) -> String {
    let root = shown(&census.root.display().to_string());
    let files = view(census.layer, &census.revision);
    let mut told = Parts::new(format!("{root}\n{files}\nNothing was read yet or written."));
    told.add(
        "Languages",
        census.languages.iter().map(|(language, files)| {
            let expected = census.expected.get(language).map(|level| level.words());
            let expected = expected.unwrap_or("nothing");
            format!(
                "{language}  {}, to expect: {expected}",
                count(*files, "file")
            )
        }),
    );
    told.add(
        "Packages",
        census.packages.iter().map(|package| {
            let (name, manifest) = (shown(&package.name), shown(package.manifest.as_str()));
            format!("{} {name}  {manifest}", package.ecosystem)
        }),
    );
    told.add("Adapters", census.adapters.iter().map(adapter));
    told.add(
        "Left out",
        census
            .excluded
            .iter()
            .map(|(reason, files)| format!("{} {}", count(*files, "file"), reason.words())),
    );
    told.add(
        "No adapter reads, by the ending of the name",
        census
            .unread
            .iter()
            .map(|(ending, files)| format!("{}  {}", shown(ending), count(*files, "file"))),
    );
    told.add("Not known", census.gaps.iter().map(gap));
    told.say("The index of a build adds which names it bound: yw code import-scip.");
    told.end()
}

fn adapter(adapter: &Adapter) -> String {
    let able = [
        (adapter.calls, "calls"),
        (adapter.types, "types"),
        (adapter.narrowing, "narrowing by checks"),
        (adapter.conditions, "conditions of compilation"),
    ];
    let able: Vec<_> = able.iter().filter(|(can, _)| *can).collect();
    let able: Vec<_> = able.into_iter().map(|(_, what)| *what).collect();
    let able = if able.is_empty() {
        "names only".to_owned()
    } else {
        able.join(", ")
    };
    format!("{}  {}  {able}", adapter.language, adapter.grammar.0)
}

pub(in crate::commands::code) fn synchronised(done: &Synchronised) -> String {
    let did = &done.did;
    let mut told = Parts::new(format!(
        "{} parsed · {} reused · {} removed",
        did.parsed, did.reused, did.removed
    ));
    kept(&mut told, &done.kept);
    told.add(
        "Covered below what is required",
        done.below.iter().map(|file| {
            let path = shown(file.path.as_str());
            format!("{path}  {}: {}", file.language, file.level.words())
        }),
    );
    told.end()
}

/// So many files and the verb that follows them.
pub(in crate::commands::code) fn files(number: usize) -> String {
    let verb = if number == 1 { "is" } else { "are" };
    let number = u64::try_from(number).unwrap_or(u64::MAX);
    format!("{} {verb}", count(number, "file"))
}

pub(in crate::commands::code) fn status(status: &Status) -> String {
    let what = match &status.kept {
        None => "There is no graph of it yet. Run yw code sync, or ask a question.",
        Some(_) if status.current => "The graph is current.",
        Some(_) => {
            "The graph is not current. Run yw code sync, or ask a question: it is brought up to date first."
        }
    };
    let root = shown(&status.root.display().to_string());
    let mut told = Parts::new(format!(
        "{root}\n{}\n{what}",
        view(status.layer, &status.revision)
    ));
    if let Some(known) = &status.kept {
        kept(&mut told, known);
    }
    told.add(
        "No allowed program is asked for",
        status.unasked.iter().map(|(language, operations)| {
            let names: Vec<_> = operations.iter().map(|one| one.name()).collect();
            format!("{language}  {}", names.join(", "))
        }),
    );
    if let Some(cache) = &status.cache {
        told.say(&format!("Kept in {}", shown(&cache.display().to_string())));
    }
    told.end()
}

fn kept(told: &mut Parts, kept: &Kept) {
    let version = &kept.version;
    told.add(
        "Indexed",
        [
            view(version.layer, &version.revision),
            format!(
                "{} · {} KiB · snapshot {:.12}",
                count(kept.files, "file"),
                kept.bytes / 1024,
                version.snapshot.to_string()
            ),
        ],
    );
    let languages = kept.coverage.languages.iter().map(|(language, files)| {
        format!(
            "{language}  {} by syntax only · {} with stated types · {} bound by a build",
            files.syntax, files.declared, files.semantic
        )
    });
    let unread = kept.coverage.unread;
    let unread = (unread > 0).then(|| format!("{} not read", count(unread, "file")));
    told.add("Coverage", languages.chain(unread));
    told.add(
        "Builds",
        kept.witnesses
            .iter()
            .map(|witness| format!("{} · {} bound names", who(&witness.source), witness.pairs)),
    );
    told.add(
        "No longer covered by a build",
        kept.witnesses.iter().flat_map(|witness| {
            let who = who(&witness.source);
            let lost = witness.lost.iter();
            lost.map(move |path| format!("{}  {who}", shown(path.as_str())))
        }),
    );
    told.add(
        "Reports of coverage",
        kept.reports.iter().map(|report| {
            let (runs, files) = (count(report.runs, "run"), count(report.files, "file"));
            format!("{:.12} · {runs} in {files}", report.digest.to_string())
        }),
    );
    told.add(
        "Why files were last read anew",
        kept.last
            .reanalysed
            .iter()
            .map(|one| format!("{}: {}", one.reason.words(), count(one.files, "file"))),
    );
    told.add(
        "Not known in a file by itself",
        kept.gaps
            .iter()
            .map(|(reason, places)| format!("{}: {}", reason.words(), count(*places, "place"))),
    );
    told.say(
        "Where a name leads in other files is settled when a question asks for it, and not counted here.",
    );
}

/// Who spoke of a view.
fn who(source: &BindingSource) -> String {
    let who = match source {
        BindingSource::Build {
            build,
            indexer,
            version,
            ..
        } => format!("{build} · {indexer} {version}"),
        BindingSource::Adapter { program, local } => format!(
            "{} {}{}",
            program.id(),
            program.version(),
            if *local { " · of the local files" } else { "" }
        ),
    };
    shown(&who)
}

pub(in crate::commands::code) fn observed(taken: &Observed) -> String {
    let mut told = Parts::new(format!(
        "{} · {} · {} in {}",
        shown(taken.build.as_str()),
        shown(&taken.tool),
        count(taken.runs, "run"),
        count(taken.files, "file")
    ));
    if taken.foreign > 0 {
        let files = count(taken.foreign, "file");
        told.say(&format!(
            "The report also speaks of {files} that the graph does not have at that commit."
        ));
    }
    told.end()
}

pub(in crate::commands::code) fn artifact(taken: &Artifact) -> String {
    let mut told = Parts::new(format!(
        "{} · {} · {} files · {} occurrences · {} bound references · {} into other packages · {} unexplained",
        shown(&taken.build.to_string()),
        shown(&taken.indexer.to_string()),
        taken.documents,
        taken.occurrences,
        taken.bindings,
        taken.outside,
        taken.unexplained
    ));
    told.add(
        "Covered by the index before this one and not by it",
        taken.lost.iter().map(|path| shown(path.as_str())),
    );
    told.end()
}

pub(in crate::commands::code) fn anchors(report: &AnchorReport) -> String {
    let head = format!(
        "Reviewed {}\nSelected {} · files {:.12}",
        report.base.revision,
        report.current.revision,
        report.current.files.to_string()
    );
    let mut told = Parts::new(head);
    let checks = report.checks.iter().map(|check| {
        let label = match check.verdict {
            Verdict::Unchanged => "unchanged",
            Verdict::Changed => "changed",
            Verdict::Missing => "missing",
            Verdict::Uncertain => "uncertain",
        };
        let cited = &check.reference;
        let part = match cited.part {
            Part::Signature => "signature",
            Part::Definition => "definition",
        };
        let place = |evidence: &Evidence| match evidence {
            Evidence::Matched { line, column, .. } => format!("{line}:{column}"),
            Evidence::Missing { reason } | Evidence::Uncertain { reason } => (*reason).to_owned(),
        };
        format!(
            "{label}  {}  {}  {}  {part}  {} → {}",
            shown(&cited.id),
            shown(&cited.path.to_string()),
            shown(&cited.symbol),
            place(&check.before),
            place(&check.after)
        )
    });
    told.add("Cited code", checks);
    told.say("This compares the cited code. Changes to other code can still affect behavior.");
    told.end()
}
