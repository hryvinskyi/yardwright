use super::{Fault, Faults, MOST_TOLD, PackKind, Refusal};

#[test]
fn only_the_first_faults_are_told_and_all_are_counted() {
    let mut faults = Faults::default();
    assert_eq!(faults.refusal(), None);
    for place in 0..30 {
        faults.add(Fault::Pack {
            kind: PackKind::Files,
            place,
        });
    }
    assert_eq!((faults.first.len(), faults.count), (MOST_TOLD, 30));
    assert_eq!(
        faults.first[0],
        Fault::Pack {
            kind: PackKind::Files,
            place: 0
        }
    );
    let mut found_before = Faults::default();
    found_before.add(Fault::Inputs);
    found_before.append(faults.clone());
    assert_eq!(found_before.first[0], Fault::Inputs);
    let told = (found_before.first.len(), found_before.count);
    assert_eq!(told, (MOST_TOLD, 31));
    faults.add(Fault::Inputs);
    assert_eq!(faults.refusal(), Some(Refusal::Incomplete));
}
