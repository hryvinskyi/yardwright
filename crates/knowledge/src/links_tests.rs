use yw_domain::document::{DocumentRole, LinkFault};
use yw_domain::statement::StatementState;

use crate::testing::{Bases, Project, path};
use crate::{ListStale, ListStaleInput, StaleNotes};

const ALL: ListStaleInput = ListStaleInput {
    state: None,
    role: None,
    folder: None,
    after: None,
    most: 10,
};

const WITH_JOURNAL: &str = r#"{"knowledge": {"enabled": true, "roles": [
    {"folder": "Journal", "role": "journal"}
]}}"#;

async fn stale(bases: &Bases, project: &Project, input: ListStaleInput) -> StaleNotes {
    let list = ListStale::new(&bases.deps);
    list.execute(&project.alice, input).await.unwrap()
}

/// Each row as its path, the link and what is wrong, once every link is looked at.
async fn faults(bases: &mut Bases) -> Vec<String> {
    bases.check_links().await;
    let found = stale(bases, &bases.acme, ALL).await;
    assert_eq!((found.notes_to_come, found.notes_to_check), (0, 0));
    told(&found)
}

fn told(found: &StaleNotes) -> Vec<String> {
    let rows = found.rows.iter().map(|row| {
        let why = match &row.link.fault {
            LinkFault::NoDocument => "nothing",
            LinkFault::Removed { .. } => "removed",
            LinkFault::Ambiguous { .. } => "several",
            LinkFault::NoPlace { .. } => "no place",
            LinkFault::NoSuccessor => "no successor",
            LinkFault::NoLinkBack { .. } => "no link back",
        };
        format!("{} {} {why}", row.document.path, row.link.at.written)
    });
    rows.collect()
}

#[tokio::test]
async fn a_link_goes_wrong_and_right_again_with_what_it_leads_to() {
    let mut bases = Bases::new().await;
    bases
        .write(&bases.acme, "One.md", "By [[Two#Steps]].")
        .await;
    assert_eq!(faults(&mut bases).await, ["One.md [[Two#Steps]] nothing"]);

    let two = bases.write(&bases.acme, "A/Two.md", "# Plan\n").await;
    assert_eq!(faults(&mut bases).await, ["One.md [[Two#Steps]] no place"]);
    bases.overwrite(&bases.acme, two, "# Steps\n").await;
    assert_eq!(faults(&mut bases).await, Vec::<String>::new());

    let other = bases.write(&bases.acme, "B/Two.md", "# Steps\n").await;
    assert_eq!(faults(&mut bases).await, ["One.md [[Two#Steps]] several"]);
    bases.remove(&bases.acme, other).await;
    assert_eq!(faults(&mut bases).await, Vec::<String>::new());
    bases.remove(&bases.acme, two).await;
    assert_eq!(faults(&mut bases).await, ["One.md [[Two#Steps]] removed"]);

    // While nobody looked, and while the index was kept, something changed.
    bases.write(&bases.acme, "Two.md", "# Steps\n").await;
    bases.restart();
    assert_eq!(faults(&mut bases).await, Vec::<String>::new());
}

#[tokio::test]
async fn a_note_and_what_took_its_place_name_each_other() {
    let mut bases = Bases::new().await;
    let old = "---\nstatus: superseded by [[New]]\n---\nOld.\n";
    bases.write(&bases.acme, "Old.md", old).await;
    let new = bases.write(&bases.acme, "New.md", "New.\n").await;
    assert_eq!(faults(&mut bases).await, ["Old.md [[New]] no link back"]);
    bases
        .overwrite(&bases.acme, new, "In place of [[Old]].\n")
        .await;
    assert_eq!(faults(&mut bases).await, Vec::<String>::new());

    bases.put_at(&bases.acme, new, "Newest.md").await;
    bases
        .overwrite(&bases.acme, new, "In place of nothing.\n")
        .await;
    assert_eq!(faults(&mut bases).await, ["Old.md [[New]] no link back"]);
}

#[tokio::test]
async fn what_is_broken_comes_first_and_page_by_page() {
    let mut bases = Bases::new().await;
    bases.set(&bases.acme, WITH_JOURNAL).await;
    bases.write(&bases.acme, "A/Two.md", "").await;
    bases.write(&bases.acme, "B/Two.md", "").await;
    let text = "# Plan\n\n## Steps\n\nBy [[Two]].\n\nBy [[Nobody]] and [[Nobody]].\n";
    let first = bases.write(&bases.acme, "Journal/First.md", text).await;
    bases
        .write(&bases.acme, "Last.md", "By [[Nowhere]].\n")
        .await;
    bases
        .write(&bases.globex, "Other.md", "By [[Nobody]].\n")
        .await;
    let all = [
        "Journal/First.md [[Nobody]] nothing",
        "Last.md [[Nowhere]] nothing",
        "Journal/First.md [[Two]] several",
    ];
    assert_eq!(faults(&mut bases).await, all);

    let mut after = None;
    let mut pages = Vec::new();
    loop {
        let input = ListStaleInput {
            after,
            most: 2,
            ..ALL
        };
        let page = stale(&bases, &bases.acme, input).await;
        pages.push(told(&page));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(pages, [&all[..2], &all[2..]]);

    for (what, input, expected) in [
        (
            "uncertain",
            ListStaleInput {
                state: Some(StatementState::Uncertain),
                ..ALL
            },
            &all[2..],
        ),
        (
            "in a folder",
            ListStaleInput {
                folder: Some(path("journal")),
                ..ALL
            },
            &[all[0], all[2]],
        ),
        (
            "of a role",
            ListStaleInput {
                role: Some(DocumentRole::Living),
                ..ALL
            },
            &all[1..2],
        ),
    ] {
        let found = stale(&bases, &bases.acme, input).await;
        assert_eq!(told(&found), expected, "{what}");
    }

    let found = stale(&bases, &bases.acme, ALL).await;
    let part = found.rows[0].part.as_ref().unwrap();
    assert_eq!(part.headings, ["Plan", "Steps"]);
    assert_eq!(part.excerpt, "By [[Nobody]] and [[Nobody]].");

    // It is not shown as it was, and it is said that there is more to look at.
    bases.overwrite(&bases.acme, first, "By [[Other]].\n").await;
    let found = stale(&bases, &bases.acme, ALL).await;
    assert_eq!(told(&found), all[1..2]);
    assert_eq!(found.notes_to_come, 1);
    bases.read_all().await;
    let found = stale(&bases, &bases.acme, ALL).await;
    assert_eq!((found.notes_to_come, found.notes_to_check), (0, 1));
}
