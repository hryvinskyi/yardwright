use std::path::Path;

use crate::isolation::profile_identity;

#[test]
fn a_differently_located_or_changed_profile_has_a_distinct_identity() {
    let profile = Path::new("/isolated/one/profile");
    let original: &[&[u8]] = &[b"config", b"hooks"];
    let changed: &[&[u8]] = &[b"changed config", b"hooks"];
    let identity = profile_identity(profile, original);
    assert_eq!(identity, profile_identity(profile, original));
    assert_ne!(
        identity,
        profile_identity(Path::new("/isolated/two/profile"), original),
    );
    assert_ne!(identity, profile_identity(profile, changed));
}
