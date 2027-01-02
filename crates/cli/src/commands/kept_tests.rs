use super::*;

#[test]
fn who_only_looks_whether_a_directory_is_in_use_leaves_no_trace_and_keeps_nobody_out() {
    let dir = tempfile::tempdir().unwrap();
    assert!(!Alone::is_held(dir.path()));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

    let alone = Alone::in_dir(dir.path()).unwrap();
    assert!(alone.is_some());
    assert!(Alone::is_held(dir.path()));
    drop(alone);
    assert!(!Alone::is_held(dir.path()));

    let looking = File::open(dir.path().join(Alone::LOCK)).unwrap();
    looking.try_lock_shared().unwrap();
    let looks = thread::spawn(move || {
        thread::sleep(Alone::PAUSE);
        drop(looking);
    });
    // A busy machine wakes the thread late, so this waits longer than a command does.
    assert!(Alone::within(dir.path(), 500).unwrap().is_some());
    looks.join().unwrap();
}
