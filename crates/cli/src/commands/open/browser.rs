//! The browser of the person at this machine, started by the program the system has for that.

use std::io;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::guard::upkeep::detach;

/// A program and the arguments that come before the address.
type Opener = &'static [&'static str];

/// How long a program that opens an address is watched for a failure. One that is the browser itself runs
/// on, and is left to.
const WATCHED: Duration = Duration::from_secs(3);

/// The time between two looks at such a program.
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

/// Where a person looks at pages.
pub trait Browser {
    /// Whether whoever runs the command sees a browser that is opened here.
    fn is_in_sight(&self) -> bool;

    /// Opens `address` in it.
    ///
    /// # Errors
    /// When there is no program for that, or it failed.
    fn open(&self, address: &str) -> io::Result<()>;
}

/// The browser this system opens addresses in.
pub struct SystemBrowser {
    openers: &'static [Opener],
}

impl SystemBrowser {
    /// The browser as the environment behind `var` has it.
    pub fn new(var: &dyn Fn(&str) -> Option<String>) -> Self {
        let openers: &'static [Opener] = if cfg!(target_os = "macos") {
            &[&["open"]]
        } else if cfg!(windows) {
            // Not `start` of cmd: that reads a `&` or a `%` of the address as its own.
            &[&["rundll32", "url.dll,FileProtocolHandler"]]
        } else {
            on_a_display(var)
        };
        Self {
            openers: at_this_machine(var, openers),
        }
    }
}

/// `openers`, unless the person is at another machine, where they do not see what opens here.
fn at_this_machine(
    var: &dyn Fn(&str) -> Option<String>,
    openers: &'static [Opener],
) -> &'static [Opener] {
    if is_set(var, "SSH_CONNECTION") {
        &[]
    } else {
        openers
    }
}

/// The programs of a system whose windows are on a display: none without one, where `xdg-open` would start
/// a browser inside the terminal.
fn on_a_display(var: &dyn Fn(&str) -> Option<String>) -> &'static [Opener] {
    if is_set(var, "WSL_DISTRO_NAME") {
        &[&["wslview"], &["xdg-open"]]
    } else if is_set(var, "DISPLAY") || is_set(var, "WAYLAND_DISPLAY") {
        &[&["xdg-open"]]
    } else {
        &[]
    }
}

fn is_set(var: &dyn Fn(&str) -> Option<String>, name: &str) -> bool {
    var(name).is_some_and(|value| !value.is_empty())
}

impl Browser for SystemBrowser {
    fn is_in_sight(&self) -> bool {
        !self.openers.is_empty()
    }

    fn open(&self, address: &str) -> io::Result<()> {
        let mut failure = io::Error::from(io::ErrorKind::NotFound);
        for opener in self.openers {
            match started(opener, address) {
                Ok(()) => return Ok(()),
                Err(error) => failure = error,
            }
        }
        Err(failure)
    }
}

/// Has one program open `address`. What it prints is dropped: some name the address they open.
fn started(opener: Opener, address: &str) -> io::Result<()> {
    let [program, before @ ..] = opener else {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    };
    let mut command = Command::new(program);
    command
        .args(before)
        .arg(address)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    detach(&mut command);
    let mut child = command.spawn()?;
    let watched = Instant::now();
    while watched.elapsed() < WATCHED {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!("{program} ended with {status}")))
            };
        }
        thread::sleep(BETWEEN_LOOKS);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An environment with these variables set.
    fn with<'a>(set: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        |name| {
            set.iter()
                .find(|(known, _)| *known == name)
                .map(|(_, value)| (*value).to_owned())
        }
    }

    #[test]
    fn a_display_is_needed_and_the_system_around_a_linux_guest_goes_first() {
        for (set, expected) in [
            (&[][..], &[][..]),
            (&[("DISPLAY", "")], &[]),
            (&[("DISPLAY", ":0")], &["xdg-open"]),
            (&[("WAYLAND_DISPLAY", "wayland-0")], &["xdg-open"]),
            (&[("WSL_DISTRO_NAME", "Ubuntu")], &["wslview", "xdg-open"]),
        ] {
            let programs: Vec<_> = on_a_display(&with(set))
                .iter()
                .map(|opener| opener[0])
                .collect();
            assert_eq!(programs, expected, "{set:?}");
        }
    }

    #[test]
    fn nothing_opens_on_the_screen_of_a_machine_the_person_is_not_at() {
        let openers: &[Opener] = &[&["open"]];
        assert_eq!(at_this_machine(&with(&[]), openers), openers);
        let far = [("SSH_CONNECTION", "192.0.2.7 50022 192.0.2.8 22")];
        assert!(at_this_machine(&with(&far), openers).is_empty());
    }
}
