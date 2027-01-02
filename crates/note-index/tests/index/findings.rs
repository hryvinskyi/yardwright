use std::collections::BTreeSet;

use yw_note_index::{Finding, Sought};

use crate::support::{Desk, SHELF, facts};

const KIND: &str = "links";

fn finding(rank: u8, since: i64, said: &str) -> Finding {
    Finding {
        rank,
        since,
        said: said.to_owned(),
    }
}

impl Desk {
    fn put_linking(&self, document: u64, name: &str) {
        let links = BTreeSet::from([name.to_owned()]);
        let put = self.index.put(SHELF, &facts(document), &[], &links);
        put.unwrap();
    }

    fn find(&self, document: u64, kind: &str, found: &[Finding]) {
        let put = self
            .index
            .put_findings(SHELF, document, kind, &[7; 32], found);
        put.unwrap();
    }

    fn to_look_at(&self, kind: &str) -> Vec<u64> {
        self.index.to_look_at(SHELF, kind, 9).unwrap().0
    }

    fn said(&self) -> Vec<String> {
        let all = self.index.findings(SHELF, &Sought::default(), 99);
        all.unwrap().into_iter().map(|one| one.said).collect()
    }
}

#[test]
fn a_document_is_looked_at_again_when_it_or_what_it_links_to_changed() {
    let desk = Desk::new();
    desk.put_linking(1, "plan");
    desk.put_linking(2, "other");
    assert_eq!(desk.to_look_at(KIND), [1, 2]);
    for document in [1, 2] {
        desk.find(document, KIND, &[finding(0, 0, &document.to_string())]);
    }
    assert_eq!(desk.to_look_at(KIND), Vec::<u64>::new());
    assert_eq!(desk.to_look_at("code"), [1, 2]);

    let names = ["plan".to_owned()];
    desk.index
        .look_again_at_linking(SHELF, KIND, &names)
        .unwrap();
    assert_eq!(desk.to_look_at(KIND), [1]);
    assert_eq!(desk.said(), ["1", "2"]);
    desk.find(1, KIND, &[]);
    assert_eq!(desk.said(), ["2"]);

    desk.put_linking(2, "other");
    assert_eq!(desk.to_look_at(KIND), [2]);
    assert_eq!(desk.said(), Vec::<String>::new());
    desk.index.look_again_at_all(SHELF, KIND).unwrap();
    assert_eq!(desk.to_look_at(KIND), [1, 2]);

    // It may be taken away while somebody looks at it.
    desk.index.remove(SHELF, &[1]).unwrap();
    desk.find(1, KIND, &[finding(0, 0, "late")]);
    assert_eq!(desk.said(), Vec::<String>::new());
}

#[test]
fn findings_come_by_rank_then_the_latest_then_by_path() {
    let desk = Desk::new();
    desk.put(2, &[]);
    desk.put(1, &[]);
    desk.find(2, KIND, &[finding(0, 5, "second"), finding(0, 9, "first")]);
    desk.find(1, KIND, &[finding(1, 9, "last"), finding(0, 5, "before")]);
    desk.find(1, "code", &[finding(0, 5, "of another kind")]);
    let all = ["first", "of another kind", "before", "second", "last"];
    assert_eq!(desk.said(), all);

    let mut seen = Vec::new();
    let mut after = None;
    loop {
        let sought = Sought {
            after: after.as_ref(),
            ..Sought::default()
        };
        let next = desk.index.findings(SHELF, &sought, 1).unwrap();
        let Some(next) = next.into_iter().next() else {
            break;
        };
        seen.push(next.said);
        after = Some(next.turn);
    }
    assert_eq!(seen, all);
}
