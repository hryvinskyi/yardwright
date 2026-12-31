use super::*;

#[test]
fn the_work_never_stands_where_it_is_judged_whatever_the_checkout_is_called() {
    let key = RunKey::parse("c-01234567-1").unwrap();
    for name in ["api", "judged", "before", "work", "judged-runs"] {
        let checkout = Path::new("/home/alice").join(name);
        let room = Rooms::of(&checkout, "c-01234567").room("1");
        let judged = room.for_the_judge(Path::new("records")).judged();
        for own in [room.repository(), room.tree(&key)] {
            assert!(!own.starts_with(&judged), "{}", own.display());
            assert!(!judged.starts_with(&own), "{}", own.display());
        }
        assert_eq!(room.repository().file_name(), checkout.file_name());
    }
}
