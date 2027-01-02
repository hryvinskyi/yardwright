use std::collections::BTreeSet;

use super::{Directory, DocumentPath, Leads, LinkForm, PathTaken, Place, Retold, Standing, Target};
use crate::ids::DocumentId;

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

fn directory(places: &[(u64, &str, Standing)]) -> Directory {
    Directory::new(places.iter().map(|&(document, text, standing)| Place {
        document: DocumentId(document),
        path: path(text),
        standing,
    }))
}

const fn wiki(text: &str) -> Target<'_> {
    let form = LinkForm::Wiki;
    Target { text, form }
}

const fn markdown(text: &str) -> Target<'_> {
    let form = LinkForm::Markdown;
    Target { text, form }
}

fn among(documents: &[u64]) -> Leads {
    match documents {
        [] => Leads::Nowhere,
        [one] => Leads::To(DocumentId(*one)),
        several => Leads::Among(several.iter().copied().map(DocumentId).collect()),
    }
}

#[test]
fn a_link_leads_by_its_path_and_else_by_the_only_name() {
    use Standing::{Before, Here, Leaving};
    let directory = directory(&[
        (1, "Plan.md", Here),
        (2, "A/Plan.md", Here),
        (3, "A/B/Notes.md", Here),
        (4, "C/Notes.md", Here),
        (5, "C/v1.2.md", Here),
        (6, "img/View.png", Here),
        (7, "C/Only.md", Here),
        (7, "Moved.md", Leaving),
        (8, "D/New.md", Here),
        (8, "D/Old.md", Before),
        (9, "D/Draft.md", Here),
        (9, "A/New.md", Before),
        (10, "D/board", Here),
        (11, "D/board.md", Here),
        (12, "D/\u{407}\u{436}\u{430}\u{43a}.md", Here),
        (3, "E/Notes.md", Leaving),
    ]);
    let from = path("A/x.md");
    for (target, documents) in [
        // The path from the top is before all that only end with it.
        (wiki("Plan"), &[1_u64][..]),
        (wiki("plan.MD"), &[1]),
        (wiki("/Plan"), &[1]),
        (wiki("A/Plan"), &[2]),
        (wiki("Notes"), &[3, 4]),
        (wiki("B/Notes"), &[3]),
        // The end of a path is whole parts.
        (wiki("otes"), &[]),
        (wiki("/Notes"), &[]),
        (wiki("v1.2"), &[5]),
        (wiki("View.png"), &[6]),
        (wiki("View"), &[]),
        (wiki("board"), &[10, 11]),
        (wiki("board.md"), &[11]),
        (wiki("\u{406}\u{308}\u{436}\u{430}\u{43a}"), &[12]),
        // A path that is being left counts like the present one, a former one after all of them.
        (wiki("Moved"), &[7]),
        (wiki("E/Notes"), &[3]),
        (wiki("Old"), &[8]),
        (wiki("New"), &[8]),
        (wiki("A/New"), &[9]),
        // From the folder of the document.
        (wiki("./Plan"), &[2]),
        (wiki("../Plan"), &[1]),
        (wiki("../../Plan"), &[]),
        (wiki("./Only"), &[]),
        (markdown("Plan.md"), &[2]),
        (markdown("B/Notes.md"), &[3]),
        (markdown("../Plan.md"), &[1]),
        (markdown("/Plan.md"), &[1]),
        (markdown("C/Notes.md"), &[4]),
        (markdown("Only"), &[7]),
        (markdown("../../Plan.md"), &[]),
        (markdown("./B/../Plan.md"), &[2]),
    ] {
        assert_eq!(
            directory.leads(target, &from),
            among(documents),
            "{target:?}"
        );
    }
    // Without a name it is the document itself.
    let own = directory.leads(wiki(""), &path("C/Only.md"));
    assert_eq!(own, among(&[7]));
}

#[test]
fn a_link_tells_by_which_former_path_it_leads() {
    use Standing::{Before, Here, Last, Leaving};
    let directory = directory(&[
        (1, "New.md", Here),
        (1, "A/Old.md", Leaving),
        (1, "B/Old.md", Leaving),
        (1, "First.md", Before),
        (2, "C/New.md", Here),
        (2, "C/First.md", Before),
        (3, "Gone.md", Last),
        (4, "D/Now.md", Here),
        (1, "E/Twice.md", Before),
        (4, "D/Twice.md", Before),
    ]);
    for (target, paths) in [
        ("Old", &["A/Old.md", "B/Old.md"][..]),
        ("B/Old", &["B/Old.md"]),
        ("First", &["First.md"]),
        ("C/First", &["C/First.md"]),
        ("New", &[]),
        ("Gone", &[]),
        // More than one has left a path that ends so.
        ("Twice", &[]),
        ("Nobody", &[]),
    ] {
        let found = directory.left_by(wiki(target), &path("x.md"));
        let found: Vec<_> = found.iter().map(|place| place.path.as_str()).collect();
        assert_eq!(found, paths, "{target}");
    }
}

#[test]
fn a_link_is_told_by_the_documents_that_have_its_names() {
    let all = [
        "Plan.md",
        "A/Plan.md",
        "A/v1.2.md",
        "A/board",
        "A/board.md",
        "A.md",
        "img/View.png",
        "A/B/x.md",
        "x.md",
        "Plan.md.md",
    ];
    let place = |(at, text): (usize, &&str)| Place {
        document: DocumentId(u64::try_from(at).unwrap()),
        path: path(text),
        standing: Standing::Here,
    };
    let whole = Directory::new(all.iter().enumerate().map(place));
    let from = path("A/B/x.md");
    for text in [
        "Plan",
        "plan.md",
        "A/Plan.MD",
        "../Plan",
        "v1.2",
        "board",
        "../board",
        "..",
        "../..",
        ".",
        "",
        "View.png",
        "../../img/View.png",
        "../../../Plan.md",
        "/x",
        "Nobody",
    ] {
        for target in [wiki(text), markdown(text)] {
            let names = target.names(&from);
            let named = all.iter().enumerate();
            let named = named.filter(|(_, text)| names.contains(&path(text).name_key()));
            let some = Directory::new(named.map(place));
            let led = whole.leads(target, &from);
            assert_eq!(some.leads(target, &from), led, "{target:?}: {names:?}");
        }
    }
    // The way up from the folder leads to the document that has the folder's name.
    assert_eq!(whole.leads(markdown(".."), &from), among(&[5]));
}

#[test]
fn a_link_to_a_document_that_moved_is_written_in_the_way_it_was() {
    use Standing::{Before, Here, Last, Leaving};
    let moved = |new: &str| {
        directory(&[
            (1, new, Here),
            (1, "A/Old.md", Leaving),
            (1, "A/Older.md", Before),
            (2, "Same.md", Here),
            (3, "A/x.md", Here),
            (4, "C/A/N.md", Here),
        ])
    };
    let of = |text: &str| Retold::To(text.to_owned());
    for (new, target, retold) in [
        ("B/New.md", wiki("Old"), of("New")),
        ("B/New.md", wiki("Old.md"), of("New.md")),
        ("B/New.md", wiki("A/Old"), of("B/New")),
        ("B/New.md", wiki("/A/Old"), of("/B/New")),
        ("B/New.md", wiki("./Old"), of("../B/New")),
        ("B/New.md", markdown("Old.md"), of("../B/New.md")),
        ("B/New.md", markdown("A/Old.md"), of("B/New.md")),
        ("A/New.md", markdown("Old.md"), of("New.md")),
        ("A/New.md", markdown("./Old.md"), of("./New.md")),
        ("A/New.md", wiki("./Old"), of("./New")),
        ("A/B/New.md", markdown("Old.md"), of("B/New.md")),
        // Another one has the name, so only the whole path tells them apart.
        ("B/Same.md", wiki("Old"), of("B/Same")),
        // A path that nobody rewrites any more is left behind too.
        ("B/New.md", wiki("Older"), of("New")),
        ("B/New.md", markdown("Older.md"), of("../B/New.md")),
        // From the folder of the document the whole path would lead to another one.
        ("A/N.md", markdown("/A/Old.md"), of("/A/N.md")),
        // The name did not change, and it still finds the document.
        ("B/Old.md", wiki("Old"), Retold::Stays),
        ("B/Old.md", wiki("A/Old"), of("B/Old")),
        ("B/New.md", wiki("Same"), Retold::Stays),
        ("B/New.md", wiki("Nobody"), Retold::Stays),
        ("B/New.md", wiki(""), Retold::Stays),
    ] {
        let from = path("A/x.md");
        let said = {
            let now = moved(new);
            now.retold(target, &now, &from, &from)
        };
        assert_eq!(said, retold, "{new} {target:?}");
    }
    // Whoever lies in the folder `C` finds `C/A/N.md` first.
    let from = path("C/y.md");
    let said = {
        let now = moved("A/N.md");
        now.retold(markdown("A/Old.md"), &now, &from, &from)
    };
    assert_eq!(said, of("/A/N.md"));

    // The links to a removed document get its last name.
    let removed = directory(&[(1, "B/New.md", Last), (1, "A/Old.md", Leaving)]);
    let from = path("x.md");
    assert_eq!(
        removed.retold(wiki("Old"), &removed, &from, &from),
        of("New")
    );

    // The file and the note leave no words for one of them alone.
    let unclear = directory(&[
        (1, "B/New.md", Here),
        (1, "Old.md", Leaving),
        (2, "B/New", Here),
        (3, "B/New.md.md", Here),
    ]);
    assert_eq!(
        unclear.retold(wiki("Old"), &unclear, &from, &from),
        Retold::Unwritable
    );
}

#[test]
fn what_a_moved_document_says_by_its_folder_leads_where_it_led() {
    use Standing::{Here, Leaving};
    let directory = directory(&[
        (1, "B/C/x.md", Here),
        (1, "A/x.md", Leaving),
        (2, "A/near.md", Here),
        (3, "B/C/near.md", Here),
        (4, "top.md", Here),
        (5, "B/C/top.md", Here),
        (6, "D/far.md", Here),
        (7, "A/board", Here),
        (8, "A/board.md", Here),
        (9, "A/only.md", Here),
    ]);
    let of = |text: &str| Retold::To(text.to_owned());
    for (target, retold) in [
        (markdown("near.md"), of("../../A/near.md")),
        (markdown("./near.md"), of("../../A/near.md")),
        (wiki("./near"), of("../../A/near")),
        (markdown("../D/far.md"), of("../../D/far.md")),
        // Nothing else has the name, but it does not lie beside any more.
        (markdown("only.md"), of("../../A/only.md")),
        (wiki("only"), Retold::Stays),
        // Found from the top before, and beside it now.
        (markdown("top.md"), of("/top.md")),
        (markdown("far.md"), Retold::Stays),
        (wiki("far"), Retold::Stays),
        (wiki("x"), Retold::Stays),
        (markdown("x.md"), Retold::Stays),
        (wiki("A/x"), of("B/C/x")),
        // More than one lies there, and more than one has the name.
        (markdown("board"), of("../../A/board")),
        (wiki("near"), Retold::Stays),
        // No document of the project lies there.
        (markdown("../README.txt"), of("../../README.txt")),
        (markdown("../../src/lib.rs"), of("../../../src/lib.rs")),
        (markdown("img/a.png"), of("../../A/img/a.png")),
        (markdown("./"), of("../../A/")),
        (markdown("/README.txt"), Retold::Stays),
        (wiki("Nobody"), Retold::Stays),
        (wiki("../Nobody"), of("../../Nobody")),
    ] {
        let said = directory.retold(target, &directory, &path("A/x.md"), &path("B/C/x.md"));
        assert_eq!(said, retold, "{target:?}");
    }
    let up = directory.retold(
        markdown("../../../out.md"),
        &directory,
        &path("A/B/x.md"),
        &path("x.md"),
    );
    assert_eq!(up, of("../out.md"));
    let beside = directory.retold(
        markdown("../y.txt"),
        &directory,
        &path("A/B/x.md"),
        &path("A/x.md"),
    );
    assert_eq!(beside, of("./y.txt"));
}

/// Every way to name the document at `to` in the one at `from`, and some that name nothing.
fn names(from: &DocumentPath, to: &DocumentPath) -> Vec<String> {
    let up = from.folder().map_or(0, |folder| folder.split('/').count());
    let near = format!("{}{to}", "../".repeat(up));
    let end = to.as_str().split_once('/').map(|(_, end)| end.to_owned());
    let whole = [
        to.name().to_owned(),
        to.to_string(),
        format!("/{to}"),
        near.clone(),
        format!("./{near}"),
    ];
    let whole: Vec<String> = whole.into_iter().chain(end).collect();
    let bare: Vec<String> = whole
        .iter()
        .filter_map(|text| text.strip_suffix(".md").map(str::to_owned))
        .collect();
    whole.into_iter().chain(bare).collect()
}

#[test]
fn no_link_leads_elsewhere_after_a_move() {
    let paths = [
        "a.md", "b.md", "A/a.md", "A/b.md", "A/a.png", "A/A/a.md", "B/a.md", "B/A/a.md", "B/c.md",
    ];
    let paths = paths.map(path);
    let mut told = 0;
    for was in &paths {
        for is in paths
            .iter()
            .filter(|is| *is != was && is.kind() == was.kind())
        {
            for other in paths.iter().filter(|other| *other != was && *other != is) {
                let place = |document, path: &DocumentPath, standing| Place {
                    document: DocumentId(document),
                    path: path.clone(),
                    standing,
                };
                let old = Directory::new([
                    place(1, was, Standing::Here),
                    place(2, other, Standing::Here),
                ]);
                let now = Directory::new([
                    place(1, is, Standing::Here),
                    place(1, was, Standing::Leaving),
                    place(2, other, Standing::Here),
                ]);
                let done = Directory::new([
                    place(1, is, Standing::Here),
                    place(1, was, Standing::Before),
                    place(2, other, Standing::Here),
                ]);
                // From the moved document to both, and from the other one to the moved one.
                for (from, lies, to, document) in [
                    (was, is, was, 1),
                    (was, is, other, 2),
                    (other, other, was, 1),
                ] {
                    for text in names(from, to) {
                        for target in [wiki(&text), markdown(&text)] {
                            let led = Leads::To(DocumentId(document));
                            if old.leads(target, from) != led {
                                continue;
                            }
                            let said = match now.retold(target, &old, from, lies) {
                                Retold::Stays => text.clone(),
                                Retold::To(new) => new,
                                Retold::Unwritable => panic!("{was} {is} {other} {target:?}"),
                            };
                            let new = Target {
                                text: &said,
                                ..target
                            };
                            assert_eq!(
                                done.leads(new, lies),
                                led,
                                "{was} to {is} beside {other}: {target:?} in {from} became {said:?}"
                            );
                            told += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(told > 1000, "{told}");
}

#[test]
fn a_path_that_links_still_mean_is_not_given_to_another_document() {
    use Standing::{Before, Here, Last, Leaving};
    let directory = directory(&[
        (1, "A/New.md", Here),
        (1, "A/Old.md", Leaving),
        (2, "B/Gone.md", Last),
        (3, "C/Now.md", Here),
        (3, "C/Then.md", Before),
    ]);
    let being = |document| Err(PathTaken::BeingRewritten(DocumentId(document)));
    let free = |before: &[u64]| {
        let before: BTreeSet<_> = before.iter().copied().map(DocumentId).collect();
        Ok(before)
    };
    for (text, document, admitted) in [
        ("a/new.md", None, Err(PathTaken::By(DocumentId(1)))),
        ("A/New.md", Some(3), Err(PathTaken::By(DocumentId(1)))),
        ("A/New.md", Some(1), free(&[])),
        ("D/New.md", None, free(&[])),
        ("A/Old.md", None, being(1)),
        // `[[Old]]` would find it.
        ("D/old.md", Some(3), being(1)),
        ("A/Old.md", Some(1), free(&[])),
        ("B/Gone.md", None, being(2)),
        ("B/Gone.md", Some(2), free(&[])),
        ("D/Gone.md", None, free(&[])),
        ("C/Then.md", None, free(&[3])),
        ("D/Then.md", Some(1), free(&[3])),
        ("D/Fresh.md", None, free(&[])),
    ] {
        let said = directory.admits(&path(text), document.map(DocumentId));
        assert_eq!(said, admitted, "{text} {document:?}");
    }
    let named = directory.namesakes(&path("D/new.md"), DocumentId(9));
    assert_eq!(named, BTreeSet::from([DocumentId(1)]));
    let named = directory.namesakes(&path("A/New.md"), DocumentId(1));
    assert_eq!(named, BTreeSet::new());
}

#[test]
fn a_path_names_the_document_that_lies_there_or_was_the_only_one_to_leave_it() {
    use Standing::{Before, Here, Last, Leaving};
    let directory = directory(&[
        (1, "A/Plan.md", Here),
        (2, "B/Plan.md", Here),
        (2, "A/Plan.md", Before),
        (2, "Old.md", Before),
        (3, "New.md", Here),
        (3, "Draft.md", Leaving),
        (3, "Both.md", Before),
        (1, "Both.md", Leaving),
        (4, "Gone.md", Last),
    ]);
    for (named, document) in [
        ("a/plan.md", Some(1)),
        ("Old.md", Some(2)),
        ("Draft.md", Some(3)),
        ("Both.md", None),
        ("Gone.md", None),
        ("Plan.md", None),
    ] {
        let found = directory.document_at(&path(named));
        assert_eq!(found, document.map(DocumentId), "{named}");
    }
}
