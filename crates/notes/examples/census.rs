//! Counts what the documents of a folder consist of, and tells of each one that is read slowly or not whole:
//! `cargo run -p yw-notes --example census -- <folder> [<begin mark> <end mark>]`.

use std::collections::BTreeMap;
use std::error::Error;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs};

use yw_notes::{CodeAddress, LinkKind, Marks, Note, Said};

/// No document of a person takes this long, also in a build without optimisation.
const SLOW: Duration = Duration::from_secs(1);

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let (folder, marks) = match arguments.as_slice() {
        [folder] => (
            folder,
            Marks {
                begins: "generated:start",
                ends: "generated:end",
            },
        ),
        [folder, begins, ends] => (folder, Marks { begins, ends }),
        _ => {
            return Err(
                "say a folder, and the two marks of generated regions if it has such".into(),
            );
        }
    };
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut longest = Duration::ZERO;
    for file in documents(Path::new(folder))? {
        let Ok(text) = fs::read_to_string(&file) else {
            println!("no text: {}", file.display());
            continue;
        };
        let begun = Instant::now();
        let note = Note::read(&text, &marks);
        let took = begun.elapsed();
        longest = longest.max(took);
        if took > SLOW {
            println!("slow, {took:?}: {}", file.display());
        }
        let whole: String = note.parts.iter().map(|part| part.span.of(&text)).collect();
        if whole != text {
            println!("not whole: {}", file.display());
        }
        for fault in &note.faults {
            println!("{}: {}", fault.why, file.display());
        }
        for name in names(&note) {
            *counts.entry(name).or_default() += 1;
        }
    }
    for (name, count) in counts {
        println!("{count:>8} {name}");
    }
    println!("the longest took {longest:?}");
    Ok(())
}

/// A name for each thing that is counted.
fn names(note: &Note) -> Vec<&'static str> {
    let mut names = vec!["documents"];
    names.extend(note.front.iter().map(|_| "with metadata"));
    names.extend(note.regions.first().map(|_| "with generated regions"));
    names.extend(note.regions.iter().map(|_| "generated regions"));
    names.extend(note.sections.iter().map(|_| "headings"));
    names.extend(note.paragraphs.iter().map(|_| "paragraphs"));
    names.extend(note.labels.iter().map(|_| "labels"));
    for link in &note.links {
        names.push(match link.kind {
            LinkKind::Wiki => "links [[…]]",
            LinkKind::Property => "links [[…]] in metadata",
            LinkKind::Markdown => "links […](…)",
        });
        names.extend((!link.headings.is_empty()).then_some("links to a heading"));
        names.extend(
            link.shown
                .filter(|_| link.kind != LinkKind::Markdown)
                .map(|_| "links with a text"),
        );
    }
    for mention in &note.mentions {
        names.push(match &mention.said {
            Said::Commit(_) => "commits",
            Said::Item { .. } => "numbers of a tracker",
            Said::Tag(_) => "tags",
            Said::Code(addresses) => match addresses.first() {
                Some(CodeAddress::File { lines: Some(_), .. }) => "code: lines of a file",
                Some(CodeAddress::File { lines: None, .. }) => "code: files",
                Some(CodeAddress::InFile { .. }) => "code: symbols of a file",
                Some(CodeAddress::Symbol(_)) => "code: symbols",
                Some(CodeAddress::Name(_)) | None => "code: names",
            },
        });
    }
    names
}

fn documents(folder: &Path) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            found.extend(documents(&path)?);
        } else if kind.is_file() && path.extension() == Some(OsStr::new("md")) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}
