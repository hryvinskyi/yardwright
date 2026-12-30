//! Where a container program is connected, and whether that is this computer.

use std::fmt;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};
use url::{Host, Url};

/// Where a container program does its work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Address {
    /// In the program itself, with no service behind it.
    Itself,
    /// In the service at `url`.
    Service {
        url: String,
        /// The file of the key that signs in there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        identity: Option<String>,
    },
    /// In the service of the connection the program keeps under `name`, which leads to `url`.
    Kept { name: String, url: String },
}

impl Address {
    /// The address of the service; none where the program needs none.
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Itself => None,
            Self::Service { url, .. } | Self::Kept { url, .. } => Some(url),
        }
    }
}

impl fmt::Display for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.url().unwrap_or("this computer"))
    }
}

/// Whether `url` is a socket or a named pipe of this computer. A pipe is one only under `//./`: with a
/// name in place of the dot it is a pipe of the computer of that name.
pub fn is_socket_here(url: &str) -> bool {
    let is_socket = url
        .strip_prefix("unix://")
        .is_some_and(|path| path.starts_with('/'));
    is_socket || url.starts_with("npipe:////./pipe/")
}

/// Whether `url` leads over ssh to a loopback address.
pub fn is_ssh_here(url: &str) -> bool {
    let Ok(url) = Url::parse(url) else {
        return false;
    };
    url.scheme() == "ssh"
        && url.host().is_some_and(|host| match host {
            // A scheme the parser does not know keeps an IPv4 address as a name.
            Host::Domain(name) => {
                name == "localhost" || name.parse().is_ok_and(|ip: IpAddr| ip.is_loopback())
            }
            Host::Ipv4(ip) => ip.is_loopback(),
            Host::Ipv6(ip) => ip.is_loopback(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_or_a_pipe_is_of_this_computer_only_where_no_other_is_named() {
        for (url, is_here) in [
            ("unix:///var/run/docker.sock", true),
            ("npipe:////./pipe/docker_engine", true),
            ("npipe:////build-server/pipe/docker_engine", false),
            ("unix://build-server/docker.sock", false),
            ("tcp://127.0.0.1:2375", false),
            ("ssh://alice@192.0.2.7", false),
            ("", false),
        ] {
            assert_eq!(is_socket_here(url), is_here, "{url}");
        }
    }

    #[test]
    fn ssh_leads_here_only_to_a_loopback_address() {
        for (url, is_here) in [
            ("ssh://core@127.0.0.1:52001/run/user/501/podman.sock", true),
            ("ssh://core@localhost:52001/run/podman.sock", true),
            ("ssh://core@[::1]:52001/run/podman.sock", true),
            ("ssh://core@192.0.2.7:22/run/podman.sock", false),
            ("ssh://127.0.0.1@build.example.com/run/podman.sock", false),
            ("ssh://127.0.0.1.example.com/run/podman.sock", false),
            ("http://127.0.0.1:52001", false),
        ] {
            assert_eq!(is_ssh_here(url), is_here, "{url}");
        }
    }
}
