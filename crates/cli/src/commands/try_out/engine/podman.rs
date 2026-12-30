//! Podman.

use serde::Deserialize;

use super::{Lookup, Machine, Program};
use crate::commands::try_out::address::{Address, is_socket_here, is_ssh_here};

pub(super) struct Podman;

/// A connection the program keeps, as it lists them.
#[derive(Deserialize)]
struct Connection {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "URI")]
    url: String,
    #[serde(rename = "Default", default)]
    is_default: bool,
}

/// The first connection of the list that `is_it`.
fn kept(answer: &str, is_it: impl Fn(&Connection) -> bool) -> Option<Address> {
    let listed: Vec<Connection> = serde_json::from_str(answer).ok()?;
    let found = listed.into_iter().find(is_it)?;
    Some(Address::Kept {
        name: found.name,
        url: found.url,
    })
}

impl Program for Podman {
    fn name(&self) -> &'static str {
        "podman"
    }

    fn title(&self) -> &'static str {
        "Podman"
    }

    fn answers_as_itself(&self, version: &str) -> bool {
        version.contains(" version ")
    }

    fn led_by(&self) -> &'static [&'static str] {
        &["CONTAINER_CONNECTION", "CONTAINER_HOST", "CONTAINER_SSHKEY"]
    }

    fn asks_address(&self) -> &'static [&'static str] {
        &["system", "connection", "list", "--format", "json"]
    }

    /// A connection of the environment goes first. Without one the program works by itself on Linux, and
    /// on another system in the machine its default connection leads to.
    fn address(&self, answer: &str, var: Lookup<'_>) -> Option<Address> {
        let set = |name| var(name).filter(|value| !value.is_empty());
        if let Some(name) = set("CONTAINER_CONNECTION") {
            return kept(answer, |listed| listed.name == name);
        }
        if let Some(url) = set("CONTAINER_HOST") {
            return Some(Address::Service {
                url,
                identity: set("CONTAINER_SSHKEY"),
            });
        }
        if cfg!(target_os = "linux") {
            return Some(Address::Itself);
        }
        kept(answer, |listed| listed.is_default)
    }

    /// A connection may lead elsewhere since, or to another port of the same machine.
    fn address_again(&self, used: &Address, answer: &str) -> Option<Address> {
        match used {
            Address::Kept { name, .. } => kept(answer, |listed| listed.name == *name),
            Address::Itself | Address::Service { .. } => Some(used.clone()),
        }
    }

    fn without_address(&self) -> &'static str {
        "It names no connection; outside Linux it needs a machine: podman machine init, then podman machine start."
    }

    fn is_here(&self, address: &Address) -> bool {
        address
            .url()
            .is_none_or(|url| is_socket_here(url) || is_ssh_here(url))
    }

    fn towards(&self, address: &Address) -> Vec<String> {
        let args: &[&str] = match address {
            Address::Itself => &["--remote=false"],
            Address::Kept { name, .. } => &["--connection", name],
            Address::Service {
                url,
                identity: None,
            } => &["--url", url],
            Address::Service {
                url,
                identity: Some(file),
            } => &["--url", url, "--identity", file],
        };
        args.iter().map(|&arg| arg.to_owned()).collect()
    }

    fn asks_machine(&self) -> &'static [&'static str] {
        &[
            "info",
            "--format",
            "{{.Host.ServiceIsRemote}} {{.Host.OS}} {{.Host.Arch}}",
        ]
    }

    fn machine(&self, answer: &str) -> Option<Machine> {
        let mut words = answer.split_whitespace();
        Some(Machine {
            is_a_service: words.next()? == "true",
            os: words.next()?.to_owned(),
            arch: words.next()?.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LISTED: &str = r#"[
        {"Name": "far", "URI": "ssh://root@192.0.2.7:22/run/podman/podman.sock", "Default": false},
        {"Name": "machine", "URI": "ssh://core@127.0.0.1:52001/run/podman.sock", "Default": true}
    ]"#;

    /// Where the environment `set` and the list lead.
    fn led(set: &[(&str, &str)], listed: &str) -> Option<Address> {
        let var = |name: &str| {
            let found = set.iter().find(|(known, _)| *known == name);
            found.map(|(_, value)| (*value).to_owned())
        };
        Podman.address(listed, &var)
    }

    #[test]
    fn a_connection_of_the_environment_goes_before_the_programs_own() {
        let far = Address::Kept {
            name: "far".to_owned(),
            url: "ssh://root@192.0.2.7:22/run/podman/podman.sock".to_owned(),
        };
        let both = [
            ("CONTAINER_CONNECTION", "far"),
            ("CONTAINER_HOST", "unix:///run/podman.sock"),
        ];
        assert_eq!(led(&both, LISTED), Some(far));
        let host = [
            ("CONTAINER_HOST", "ssh://core@127.0.0.1:52001/run/p.sock"),
            ("CONTAINER_SSHKEY", "/home/alice/.ssh/machine"),
        ];
        let service = led(&host, LISTED).unwrap();
        assert_eq!(
            Podman.towards(&service),
            [
                "--url",
                "ssh://core@127.0.0.1:52001/run/p.sock",
                "--identity",
                "/home/alice/.ssh/machine"
            ]
        );
        assert_eq!(led(&[("CONTAINER_CONNECTION", "gone")], LISTED), None);
    }

    #[test]
    fn with_no_connection_named_it_works_by_itself_on_linux_and_in_its_machine_elsewhere() {
        let expected = if cfg!(target_os = "linux") {
            &["--remote=false"][..]
        } else {
            &["--connection", "machine"]
        };
        let own = led(&[("CONTAINER_HOST", "")], LISTED).unwrap();
        assert_eq!(Podman.towards(&own), expected);
        assert!(Podman.is_here(&own));
    }

    #[test]
    fn a_connection_that_leads_elsewhere_since_is_no_longer_here() {
        let used = Address::Kept {
            name: "machine".to_owned(),
            url: "ssh://core@127.0.0.1:52001/run/podman.sock".to_owned(),
        };
        let moved = LISTED.replace("127.0.0.1", "192.0.2.9");
        let now = Podman.address_again(&used, &moved).unwrap();
        assert!(Podman.is_here(&used) && !Podman.is_here(&now));
    }
}
