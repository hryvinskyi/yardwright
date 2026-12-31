use std::fs;

use yw_code_model::names::RelativePath;

use super::{Disk, OnDisk};

/// The disks of this system take two spellings of a name for one.
#[test]
fn a_directory_is_one_of_the_working_tree_however_the_disk_spells_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    for (listed, on_disk) in [
        ("Src", "src"),
        // One letter, and the same letter as two signs.
        ("\u{439}", "\u{438}\u{306}"),
    ] {
        fs::create_dir(root.join(on_disk)).unwrap();
        fs::write(root.join(on_disk).join("a.py"), "pass\n").unwrap();
        let path = RelativePath::parse(&format!("{listed}/a.py")).unwrap();
        let found = Disk::new(&root).look(&path).unwrap();
        assert!(
            matches!(found, Some(OnDisk::File { size: 5, .. })),
            "{listed}: {found:?}"
        );
    }
}
