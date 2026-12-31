use super::host_and_path;

#[test]
fn an_address_is_told_by_its_host_and_its_path_without_who_signs_in() {
    let widgets = Some("example.com/acme/widgets");
    for (address, expected) in [
        ("https://example.com/acme/widgets.git", widgets),
        (
            "https://alice:hunter2@Example.com:8443/acme/widgets/",
            widgets,
        ),
        ("ssh://git@example.com:22/acme/widgets.git", widgets),
        ("git@example.com:acme/widgets.git", widgets),
        ("file:///srv/git/widgets.git", None),
        ("/srv/git/widgets.git", None),
        ("../some:where/widgets", None),
        ("C:/git/widgets.git", None),
        ("https://example.com/", None),
    ] {
        assert_eq!(host_and_path(address).as_deref(), expected, "{address}");
    }
}
