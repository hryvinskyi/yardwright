use super::{DocumentKind, DocumentPath, DocumentPathError};

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

#[test]
fn a_path_that_some_folder_or_link_cannot_hold_is_refused_for_its_first_fault() {
    let long = "a".repeat(DocumentPath::LONGEST_PART + 1);
    let deep = "abc/".repeat(DocumentPath::LONGEST / 4) + "a";
    let sign = |part: &str, sign| DocumentPathError::Sign {
        part: part.to_owned(),
        sign,
    };
    let of = |fault: fn(String) -> DocumentPathError, part: &str| fault(part.to_owned());
    for (text, fault) in [
        ("", DocumentPathError::Empty),
        ("/a.md", DocumentPathError::Empty),
        ("a//b.md", DocumentPathError::Empty),
        ("a/", DocumentPathError::Empty),
        ("a/\u{200d}", DocumentPathError::Empty),
        (&deep, DocumentPathError::TooLong),
        (&long, of(DocumentPathError::PartTooLong, &long)),
        ("./a.md", of(DocumentPathError::Dot, ".")),
        ("a/../b.md", of(DocumentPathError::Dot, "..")),
        (
            ".obsidian/app.json",
            of(DocumentPathError::Dot, ".obsidian"),
        ),
        (" a/b.md", of(DocumentPathError::Edge, " a")),
        ("a /b.md", of(DocumentPathError::Edge, "a ")),
        ("a./b.md", of(DocumentPathError::Edge, "a.")),
        ("a\\b.md", sign("a\\b.md", '\\')),
        ("C:/b.md", sign("C:", ':')),
        ("a#b.md", sign("a#b.md", '#')),
        ("a|b.md", sign("a|b.md", '|')),
        ("[a].md", sign("[a].md", '[')),
        ("a\nb.md", sign("a\nb.md", '\n')),
        ("a\u{202e}b.md", sign("a\u{202e}b.md", '\u{202e}')),
        ("aux.md", of(DocumentPathError::Device, "aux.md")),
        ("Con", of(DocumentPathError::Device, "Con")),
        (
            "x/com1.tar.gz",
            of(DocumentPathError::Device, "com1.tar.gz"),
        ),
        ("LPT².md", of(DocumentPathError::Device, "LPT².md")),
    ] {
        assert_eq!(DocumentPath::parse(text), Err(fault), "{text:?}");
    }
}

#[test]
fn a_path_of_any_language_stays_as_it_is_written() {
    let longest = "a".repeat(DocumentPath::LONGEST_PART);
    for text in [
        "a.md",
        "Рішення/2026-01-02 чому так.md",
        "notes, drafts & ideas (old)/50% done!.md",
        "⚙️ settings/👩‍💻.md",
        "command.md",
        "com10.md",
        "console/auxiliary.md",
        "a.b.c",
        &longest,
    ] {
        assert_eq!(path(text).as_str(), text);
    }
}

#[test]
fn paths_that_one_folder_cannot_hold_side_by_side_have_one_key() {
    for (one, other) in [
        ("Notes/Plan.md", "notes/PLAN.MD"),
        ("Їжак.md", "їжак.md"),
        ("caf\u{e9}.md", "cafe\u{301}.md"),
        ("ΟΔΟΣ.md", "οδος.md"),
        ("οδοσ.md", "οδος.md"),
        ("Straße.md", "STRASSE.md"),
        ("⚙️.md", "⚙.md"),
    ] {
        assert_eq!(path(one).key(), path(other).key(), "{one} {other}");
    }
    assert_ne!(path("a/b.md").key(), path("b.md").key());
    assert_ne!(path("и.md").key(), path("й.md").key());
}

#[test]
fn a_name_is_looked_for_without_folders_and_a_note_without_its_ending() {
    let note = path("Guides/How we ship.v2.md");
    assert_eq!(note.kind(), DocumentKind::Note);
    assert_eq!(note.folder(), Some("Guides"));
    assert_eq!(note.title(), "How we ship.v2");
    assert_eq!(note.name_key(), path("other/how WE ship.v2.MD").name_key());

    let file = path("scheme.png");
    assert_eq!(file.kind(), DocumentKind::File);
    assert_eq!(file.folder(), None);
    assert_eq!(file.title(), "scheme.png");
    assert_ne!(file.name_key(), path("scheme.md").name_key());
}
