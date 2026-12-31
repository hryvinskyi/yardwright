use tempfile::TempDir;

use super::*;

#[test]
fn a_way_back_out_of_a_folder_that_is_not_made_yet_leads_where_it_will_when_it_is() {
    let root = TempDir::new().unwrap();
    fs::create_dir(root.path().join("work")).unwrap();
    let barred = Barred::of([root.path().join("work")]).unwrap();
    for (path, is_inside) in [
        ("new/../work/kept", true),
        ("new/deep/../../work/new/../kept", true),
        ("work/new/../../kept", false),
        ("new/../kept", false),
    ] {
        let held = barred.would_hold(&root.path().join(path)).unwrap();
        assert_eq!(held, is_inside, "{path}");
    }
}
