//! Docker.

use super::{Lookup, Machine, Program};
use crate::commands::try_out::address::{Address, is_socket_here};

pub(super) struct Docker;

impl Program for Docker {
    fn name(&self) -> &'static str {
        "docker"
    }

    fn title(&self) -> &'static str {
        "Docker"
    }

    /// Another program that is installed under this name says so in another way.
    fn answers_as_itself(&self, version: &str) -> bool {
        version.starts_with("Docker version")
    }

    fn led_by(&self) -> &'static [&'static str] {
        &["DOCKER_HOST", "DOCKER_CONTEXT"]
    }

    /// The context in force, `DOCKER_HOST` counted in.
    fn asks_address(&self) -> &'static [&'static str] {
        &[
            "context",
            "inspect",
            "--format",
            "{{.Endpoints.docker.Host}}",
        ]
    }

    fn address(&self, answer: &str, _var: Lookup<'_>) -> Option<Address> {
        let url = answer.trim();
        (!url.is_empty()).then(|| Address::Service {
            url: url.to_owned(),
            identity: None,
        })
    }

    fn address_again(&self, used: &Address, _answer: &str) -> Option<Address> {
        Some(used.clone())
    }

    fn without_address(&self) -> &'static str {
        "docker context inspect names no address."
    }

    /// Not over ssh even to this computer: `ssh` may lead any name elsewhere, by its own configuration.
    fn is_here(&self, address: &Address) -> bool {
        address.url().is_some_and(is_socket_here)
    }

    fn towards(&self, address: &Address) -> Vec<String> {
        address
            .url()
            .map(|url| vec!["--host".to_owned(), url.to_owned()])
            .unwrap_or_default()
    }

    fn asks_machine(&self) -> &'static [&'static str] {
        &["version", "--format", "{{.Server.Os}} {{.Server.Arch}}"]
    }

    fn machine(&self, answer: &str) -> Option<Machine> {
        let (os, arch) = answer.trim().split_once(' ')?;
        Some(Machine {
            is_a_service: true,
            os: os.to_owned(),
            arch: arch.to_owned(),
        })
    }
}
