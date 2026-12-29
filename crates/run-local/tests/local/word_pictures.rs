//! The copies of the pictures that go with what a person says to a run.

use std::fs;
use std::path::Path;

use yw_domain::item::{FileKind, FileName, SendingKey};
use yw_domain::run::words::WordPicture;
use yw_run_local::WordPictureFiles;

fn picture(key: &str, name: &str, kind: FileKind, size: u64) -> WordPicture {
    WordPicture {
        key: SendingKey::parse(key).unwrap(),
        name: FileName::parse(name).unwrap(),
        kind,
        size,
    }
}

fn names(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = files
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_copy_is_named_by_the_key_and_the_kind_of_its_picture_whatever_that_is_called() {
    let run = tempfile::tempdir().unwrap();
    let copies = WordPictureFiles::beside(&run.path().join("records"));
    let (long, longest) = ("a".repeat(64), "b".repeat(FileName::LONGEST));
    let first = picture(&long, &longest, FileKind::Png, 3);
    let second = picture("p-2", &longest, FileKind::Jpeg, 4);
    assert_eq!(copies.file(&first), None);
    copies.put(&first, b"one").unwrap();
    copies.put(&second, b"two!").unwrap();

    let folder = copies.folder().unwrap();
    assert_eq!(
        names(&folder),
        [format!("{long}.png"), "p-2.jpeg".to_owned()]
    );
    let file = copies.file(&second).unwrap();
    assert_eq!(file, folder.join("p-2.jpeg"));
    assert_eq!(fs::read(file).unwrap(), b"two!");
    let longer = WordPicture { size: 5, ..second };
    assert_eq!(copies.file(&longer), None, "a copy cut short is none");
    copies.remove().unwrap();
}

#[test]
fn the_copies_of_the_pictures_that_are_named_stay_and_every_other_one_goes() {
    let run = tempfile::tempdir().unwrap();
    let copies = WordPictureFiles::beside(&run.path().join("records"));
    copies.keep_only([]).unwrap();
    let keys = ["p-1", "p-2", "p-3"];
    let all = keys.map(|key| picture(key, "cart.png", FileKind::Png, 3));
    for picture in &all {
        copies.put(picture, b"one").unwrap();
    }
    copies.keep_only(&all[1..]).unwrap();
    let folder = copies.folder().unwrap();
    assert_eq!(names(&folder), ["p-2.png", "p-3.png"]);

    copies.keep_only([]).unwrap();
    assert!(!folder.exists());
}
