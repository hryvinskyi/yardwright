use super::*;

fn tools(tools: &[(&str, &str)]) -> BTreeMap<String, String> {
    let owned = |(name, version): &(&str, &str)| ((*name).to_owned(), (*version).to_owned());
    tools.iter().map(owned).collect()
}

fn services(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn needs() -> Needs {
    Needs {
        isolation: Some(Isolation::Container),
        network: Some(Network::None),
        tools: tools(&[("php", "8.3")]),
        services: services(&["database"]),
        memory_mib: Some(512),
    }
}

fn offers() -> Offers {
    Offers {
        isolation: Some(Isolation::Container),
        network: Some(Network::None),
        tools: tools(&[("php", "8.3.12"), ("node", "24.1.0")]),
        services: services(&["database", "search"]),
        memory_mib: Some(512),
    }
}

#[test]
fn a_place_that_has_all_that_is_needed_and_more_will_do() {
    assert_eq!(needs().unmet_by(&offers()), []);
    let apart = Offers {
        isolation: Some(Isolation::Machine),
        memory_mib: Some(1024),
        ..offers()
    };
    assert_eq!(needs().unmet_by(&apart), []);
    assert_eq!(Needs::default().unmet_by(&Offers::default()), []);
}

#[test]
fn what_a_place_lacks_is_named_with_what_it_has_instead() {
    let lacking = Offers {
        isolation: Some(Isolation::None),
        network: Some(Network::Open),
        tools: tools(&[("php", "8.4.1")]),
        services: services(&["search"]),
        memory_mib: Some(511),
    };
    let unmet = needs().unmet_by(&lacking);
    let said: Vec<String> = unmet.iter().map(ToString::to_string).collect();
    assert_eq!(
        said,
        [
            "isolation 'container' is needed, and it has none",
            "network 'none' is needed, and it has open",
            "php 8.3 is needed, and it has 8.4.1",
            "the service 'database' is needed, and it is not there",
            "512 MiB of memory are needed, and it has 511",
        ]
    );
}

#[test]
fn what_is_not_said_of_a_place_counts_as_not_there() {
    assert_eq!(needs().unmet_by(&Offers::default()).len(), 5);
}

#[test]
fn a_version_stands_for_those_that_go_on_from_it() {
    for (version, fits) in [
        ("8.3", true),
        ("8.3.0", true),
        ("8.3-rc1", true),
        ("8.30", false),
        ("8", false),
    ] {
        let offers = Offers {
            tools: tools(&[("php", version)]),
            ..offers()
        };
        assert_eq!(needs().unmet_by(&offers).is_empty(), fits, "{version}");
    }
}
