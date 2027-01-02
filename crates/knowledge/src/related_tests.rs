use std::collections::BTreeSet;

use yw_app::records::DocumentAt;
use yw_domain::ids::DocumentId;

use crate::testing::{Bases, Project};
use crate::{FindRelated, MeaningUsed, Standing, Why};

async fn around(bases: &Bases, project: &Project, id: DocumentId) -> Vec<(String, Vec<Why>)> {
    let find = FindRelated::new(&bases.deps);
    let found = find.execute(&project.alice, &DocumentAt::Id(id)).await;
    let related = found.unwrap().related.into_iter();
    let why = |why: BTreeSet<Why>| why.into_iter().collect();
    related
        .map(|one| (one.document.path.to_string(), why(one.why)))
        .collect()
}

fn near(path: &str, why: &[Why]) -> (String, Vec<Why>) {
    (path.to_owned(), why.to_vec())
}

#[tokio::test]
async fn links_from_and_to_a_note_and_its_meaning_lead_to_what_is_near() {
    let mut bases = Bases::new().await;
    let id = bases
        .write(&bases.acme, "One.md", "An apple. [[Two]]")
        .await;
    bases.write(&bases.acme, "Two.md", "Nothing. [[One]]").await;
    bases
        .write(&bases.acme, "Three.md", "Nothing. [[One]]")
        .await;
    bases.write(&bases.acme, "Four.md", "Another apple.").await;
    bases.write(&bases.acme, "Five.md", "A pear.").await;
    bases
        .write(&bases.globex, "Six.md", "An apple. [[One]]")
        .await;
    bases.index().await;
    let found = around(&bases, &bases.acme, id).await;
    assert_eq!(
        found,
        [
            near("Two.md", &[Why::LinksHere, Why::LinkedFromHere]),
            near("Three.md", &[Why::LinksHere]),
            near("Four.md", &[Why::Close]),
        ]
    );
}

#[tokio::test]
async fn a_link_leads_where_it_leads_now_although_its_note_was_not_changed() {
    let mut bases = Bases::new().await;
    let first = bases.write(&bases.acme, "A/One.md", "First.").await;
    let linking = bases.write(&bases.acme, "Linking.md", "[[One]]").await;
    bases.index().await;
    let links_here = [near("Linking.md", &[Why::LinksHere])];
    assert_eq!(around(&bases, &bases.acme, first).await, links_here);

    let second = bases.write(&bases.acme, "B/One.md", "Second.").await;
    bases.index().await;
    assert_eq!(around(&bases, &bases.acme, first).await, []);
    assert_eq!(around(&bases, &bases.acme, second).await, []);

    bases.remove(&bases.acme, first).await;
    assert_eq!(around(&bases, &bases.acme, second).await, links_here);
    let linked = [near("B/One.md", &[Why::LinkedFromHere])];
    assert_eq!(around(&bases, &bases.acme, linking).await, linked);

    // The link still says the name that the document had.
    bases.put_at(&bases.acme, second, "B/Other.md").await;
    bases.index().await;
    assert_eq!(around(&bases, &bases.acme, second).await, links_here);
}

#[tokio::test]
async fn an_answer_says_that_nobody_looked_for_what_is_close() {
    let mut bases = Bases::new().await;
    let id = bases.write(&bases.acme, "One.md", "An apple.").await;
    bases.write(&bases.acme, "Two.md", "An apple.").await;
    bases.read_all().await;
    let find = FindRelated::new(&bases.deps);
    let at = DocumentAt::Id(id);
    let found = find.execute(&bases.acme.alice, &at).await.unwrap();
    assert_eq!(found.related, []);
    assert_eq!(found.coverage.meaning, MeaningUsed::Used);
    assert_eq!(found.coverage.sections_without_meaning, 2);
    bases.meanings.put(Standing::Off);
    let found = find.execute(&bases.acme.alice, &at).await.unwrap();
    assert_eq!(found.coverage.meaning, MeaningUsed::Off);
}
