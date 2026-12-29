//! Local code operations use the client's state directory and need no session.
mod tools;
use crate::cli::{CodeCommand, CodeOperation};
use crate::failure::Failure;
use crate::output::Printer;
use std::collections::HashMap;
use std::fmt::Write as _;
use yw_client::locations::Locations;
use yw_code_graph::{
    Anchor, AnchorReport, Census, Error, Evidence, Graph, Impact, Index, Neighborhood, Part,
    Symbol, Verdict,
};

pub fn run(
    op: CodeOperation,
    env: &HashMap<String, String>,
    printer: Printer,
) -> Result<(), Failure> {
    let state = Locations::from_env(&|key| env.get(key).cloned())
        .map_err(|e| Failure::config("no_directory", e.to_string()))?;
    let cwd = std::env::current_dir().map_err(|_| failure(Error::Git))?;
    let graph = Graph::open(&cwd, state.state_dir()).map_err(failure)?;
    match op {
        CodeOperation::Code(command) => match command {
            CodeCommand::Census(src) => {
                let census = graph.census(&src.view()).map_err(failure)?;
                printer.show(&census, || describe(&census));
            }
            CodeCommand::Index(src) => index(&graph, src.view(), true, printer)?,
            CodeCommand::Sync(src) => index(&graph, src.view(), false, printer)?,
            CodeCommand::Prune(src) => {
                let kept = graph.prune(&src.view()).map_err(failure)?;
                printer.show(&kept, || summary(&kept));
            }
            CodeCommand::Status(src) => {
                let status = graph.status(&src.view()).map_err(failure)?;
                printer.show(&status, || {
                    let what = match &status.indexed {
                        None => "No local index. Run yw code sync.".into(),
                        Some(idx) => format!(
                            "{} · {}",
                            if status.current {
                                "Current"
                            } else {
                                "Stale. Run yw code sync."
                            },
                            summary(idx)
                        ),
                    };
                    format!(
                        "{}\n{what}\nCache {}",
                        describe(&status.requested),
                        status.cache.display()
                    )
                });
            }
            CodeCommand::CheckAnchors {
                references,
                base,
                source,
            } => {
                let anchors = Anchor::read(&references).map_err(failure)?;
                let report = graph
                    .check_anchors(&base, &source.view(), &anchors)
                    .map_err(failure)?;
                printer.show(&report, || checks(&report));
            }
            CodeCommand::ImportScip { artifact, manifest } => {
                let result = graph.import_scip(&artifact, &manifest).map_err(failure)?;
                printer.show(&result, || {
                    format!(
                        "{} · {} · {} documents · {} occurrences · {} resolved references",
                        result.build,
                        result.indexer,
                        result.documents,
                        result.occurrences,
                        result.bindings
                    )
                });
            }
            CodeCommand::Mcp => return tools::serve(graph),
        },
        CodeOperation::Explore {
            query,
            source,
            walk,
        } => {
            let answer = graph
                .explore(&source.view(), &query, walk.limits())
                .map_err(failure)?;
            printer.show(&answer, || {
                format!("{}\n{}", summary(&answer.index), show(&answer.result))
            });
        }
        CodeOperation::Impact { base, source, walk } => {
            let answer = graph
                .impact(&base, &source.view(), walk.limits())
                .map_err(failure)?;
            printer.show(&answer, || impact(&answer));
        }
    }
    Ok(())
}

fn checks(report: &AnchorReport) -> String {
    let mut out = format!(
        "Reviewed {}\nSelected {} · snapshot {:.12}\n",
        report.base.revision, report.current.revision, report.current.snapshot
    );
    for check in &report.checks {
        let label = match check.verdict {
            Verdict::Unchanged => "unchanged",
            Verdict::Changed => "changed",
            Verdict::Missing => "missing",
            Verdict::Uncertain => "uncertain",
        };
        let a = &check.reference;
        let part = match a.part {
            Part::Signature => "signature",
            Part::Definition => "definition",
        };
        let detail = |e: &Evidence| match e {
            Evidence::Matched { line, column, .. } => format!("{line}:{column}"),
            Evidence::Missing { reason } | Evidence::Uncertain { reason } => reason.to_string(),
        };
        let _ = writeln!(
            out,
            "{label}  {}  {}  {}  {part}  {} → {}",
            a.id,
            a.path,
            a.symbol,
            detail(&check.before),
            detail(&check.after)
        );
    }
    out.push_str(
        "This compares the cited syntax. Changes to other code can still affect behavior.",
    );
    out
}

fn index(
    graph: &Graph,
    view: yw_code_graph::View,
    rebuild: bool,
    printer: Printer,
) -> Result<(), Failure> {
    let idx = graph.index(&view, rebuild).map_err(failure)?;
    printer.show(&idx, || summary(&idx));
    Ok(())
}

fn failure(error: Error) -> Failure {
    tracing::debug!(?error, "local code graph");
    Failure::config("code_graph", error.to_string())
}

fn describe(c: &Census) -> String {
    let mut out = format!("{} · {}\n", c.root.display(), c.revision);
    for (lang, count) in &c.languages {
        let _ = writeln!(out, "  {lang}  {count} files");
    }
    let _ = write!(
        out,
        "{} excluded · {} other files · {} bytes per file at most\nSkip hidden paths, symlinks and {}.",
        c.excluded,
        c.unsupported,
        c.max_file_bytes,
        c.excluded_directories.join(", ")
    );
    out
}

fn summary(idx: &Index) -> String {
    let mut out = format!(
        "{} · {} · snapshot {:.12}\n",
        idx.generation, idx.revision, idx.snapshot
    );
    for (lang, c) in &idx.languages {
        let _ = writeln!(
            out,
            "  {lang}  {} files · {} symbols · {} references · {} incomplete",
            c.files, c.symbols, c.links, c.incomplete
        );
    }
    for a in &idx.semantic {
        let _ = writeln!(
            out,
            "  {} · {} · {} resolved references",
            a.build, a.indexer, a.bindings
        );
    }
    for (path, issue) in &idx.issues {
        let _ = writeln!(out, "  {path}  {issue}");
    }
    let _ = write!(
        out,
        "{} parsed · {} reused · {} removed · {:.1} MiB in local cache",
        idx.parsed,
        idx.reused,
        idx.removed,
        idx.storage_bytes as f64 / 1048576.
    );
    out
}

fn address(s: &Symbol) -> String {
    format!(
        "{}{}  {}:{}:{}",
        if s.test { "[test] " } else { "" },
        s.qualified(),
        s.path,
        s.line,
        s.column
    )
}

fn show(graph: &Neighborhood) -> String {
    let mut out = String::new();
    if graph.roots.is_empty() {
        return "No matching indexed declaration.".into();
    }
    if graph.ambiguous {
        out.push_str("Several declarations match. Select one by path:line:byte-column.\n");
    }
    for id in &graph.roots {
        let s = &graph.nodes[id];
        let _ = writeln!(out, "{}  {}", s.kind, address(s));
    }
    for edge in &graph.edges {
        let from = &graph.nodes[&edge.from];
        let to = &graph.nodes[&edge.to];
        let _ = writeln!(
            out,
            "  {}  {}{}  {} → {}  {}:{}:{}  [{}]",
            edge.distance,
            if from.test { "[test] " } else { "" },
            from.qualified(),
            edge.kind,
            address(to),
            from.path,
            edge.line,
            edge.column,
            edge.evidence
        );
    }
    if graph.unresolved != 0 {
        let _ = writeln!(
            out,
            "{} outgoing references without a narrow target.",
            graph.unresolved
        );
    }
    if graph.truncated {
        out.push_str("Result limited. Narrow the query or raise --limit.\n");
    }
    out.push_str("Syntax gives candidates. Test locations do not prove coverage.");
    out
}

fn impact(result: &Impact) -> String {
    let mut out = format!(
        "Before  {}\nAfter  {}\n{} changed files\n",
        summary(&result.base),
        summary(&result.current),
        result.changed_files
    );
    for change in &result.changes {
        if let Some(symbol) = change
            .after
            .and_then(|id| result.after.nodes.get(&id))
            .or_else(|| change.before.and_then(|id| result.before.nodes.get(&id)))
        {
            let _ = writeln!(out, "{}  {}", change.kind, address(symbol));
        }
    }
    for (label, graph) in [("Before", &result.before), ("After", &result.after)] {
        if !graph.roots.is_empty() {
            let _ = writeln!(out, "\n{label}\n{}", show(graph));
        }
    }
    if result.truncated {
        out.push_str("Impact limited. Increase --limit for more changes.\n");
    }
    out
}
