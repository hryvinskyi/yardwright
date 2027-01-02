//! Where the client keeps its files on this machine: the configuration directory, holding the
//! credentials file, and the state directory, holding sessions and caches.
//!
//! Every lookup of the environment goes through an injected function, so the rules are a pure
//! function of what it answers: the binary passes the process environment, tests pass a map.

use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::paths::own_dir;

/// A lookup of an environment variable: its value, or `None` when it is not set.
pub type Lookup<'a> = &'a (dyn Fn(&str) -> Option<String> + Sync);

/// The variable that moves the configuration directory.
pub const CONFIG_DIR_VAR: &str = "YW_CONFIG_DIR";

/// The variable that moves the state directory.
pub const STATE_DIR_VAR: &str = "YW_STATE_DIR";

/// The client's directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Locations {
    /// The configuration directory.
    pub config_dir: PathBuf,
    /// The state directory.
    pub state_dir: PathBuf,
}

/// The machine gives no directory to put the client's files in.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("no home directory is known on this machine; set {var} to a directory yw may write to")]
pub struct NoDirectory {
    /// The variable that would name one.
    pub var: &'static str,
}

impl Locations {
    /// The directories, from the environment and the platform's conventions:
    ///
    /// - configuration: `YW_CONFIG_DIR`; else on Windows `%APPDATA%\yw`; else
    ///   `$XDG_CONFIG_HOME/yw`, else `~/.config/yw` (macOS included);
    /// - state: `YW_STATE_DIR`; else `$XDG_STATE_HOME/yw` or `~/.local/state/yw` on Linux,
    ///   `~/Library/Application Support/yw` on macOS, `%LOCALAPPDATA%\yw` on Windows.
    ///
    /// Where a platform's directory does not exist and the one beside it under the program's older
    /// name `dibs` does, that one is used instead ([`own_dir`]); nothing is created or moved here.
    /// An empty variable counts as not set.
    ///
    /// # Errors
    /// [`NoDirectory`] when neither a variable nor the platform names a directory.
    pub fn from_env(lookup: Lookup<'_>) -> Result<Self, NoDirectory> {
        let get = |var: &str| lookup(var).filter(|value| !value.trim().is_empty());
        let home = || get("HOME").map(PathBuf::from).or_else(dirs::home_dir);
        let config_dir = match get(CONFIG_DIR_VAR) {
            Some(dir) => PathBuf::from(dir),
            None => platform_config_dir(&get, &home).ok_or(NoDirectory {
                var: CONFIG_DIR_VAR,
            })?,
        };
        let state_dir = match get(STATE_DIR_VAR) {
            Some(dir) => PathBuf::from(dir),
            None => platform_state_dir(&get, &home).ok_or(NoDirectory { var: STATE_DIR_VAR })?,
        };
        Ok(Self {
            config_dir,
            state_dir,
        })
    }

    /// The credentials file.
    pub fn credentials_file(&self) -> PathBuf {
        self.config_dir.join("credentials.toml")
    }

    /// The state directory.
    pub fn state_dir(&self) -> &Path {
        &self.state_dir
    }
}

#[cfg(windows)]
fn platform_config_dir(
    _get: &dyn Fn(&str) -> Option<String>,
    _home: &dyn Fn() -> Option<PathBuf>,
) -> Option<PathBuf> {
    dirs::config_dir().map(|dir| own_dir(&dir))
}

#[cfg(not(windows))]
fn platform_config_dir(
    get: &dyn Fn(&str) -> Option<String>,
    home: &dyn Fn() -> Option<PathBuf>,
) -> Option<PathBuf> {
    get("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(".config")))
        .map(|dir| own_dir(&dir))
}

#[cfg(windows)]
fn platform_state_dir(
    _get: &dyn Fn(&str) -> Option<String>,
    _home: &dyn Fn() -> Option<PathBuf>,
) -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| own_dir(&dir))
}

#[cfg(target_os = "macos")]
fn platform_state_dir(
    _get: &dyn Fn(&str) -> Option<String>,
    home: &dyn Fn() -> Option<PathBuf>,
) -> Option<PathBuf> {
    home().map(|home| own_dir(&home.join("Library/Application Support")))
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn platform_state_dir(
    get: &dyn Fn(&str) -> Option<String>,
    home: &dyn Fn() -> Option<PathBuf>,
) -> Option<PathBuf> {
    get("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| home().map(|home| home.join(".local/state")))
        .map(|dir| own_dir(&dir))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        move |var| map.get(var).cloned()
    }

    #[test]
    fn the_variables_win_over_the_platform() {
        let lookup = env(&[(CONFIG_DIR_VAR, "/tmp/c"), (STATE_DIR_VAR, "/tmp/s")]);
        let locations = Locations::from_env(&lookup).unwrap();
        assert_eq!(locations.config_dir, PathBuf::from("/tmp/c"));
        assert_eq!(locations.state_dir, PathBuf::from("/tmp/s"));
        assert_eq!(
            locations.credentials_file(),
            PathBuf::from("/tmp/c/credentials.toml")
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn the_configuration_lives_under_dot_config_on_unix() {
        let lookup = env(&[("HOME", "/home/alice"), (CONFIG_DIR_VAR, "  ")]);
        let locations = Locations::from_env(&lookup).unwrap();
        assert_eq!(
            locations.credentials_file(),
            PathBuf::from("/home/alice/.config/yw/credentials.toml")
        );
        let xdg = env(&[("HOME", "/home/alice"), ("XDG_CONFIG_HOME", "/xdg")]);
        assert_eq!(
            Locations::from_env(&xdg).unwrap().config_dir,
            PathBuf::from("/xdg/yw")
        );
    }

    /// The state directory's parent under `home`, where the platform puts it.
    #[cfg(not(windows))]
    fn state_parent(home: &Path) -> PathBuf {
        if cfg!(target_os = "macos") {
            home.join("Library/Application Support")
        } else {
            home.join(".local/state")
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn an_older_directory_is_used_when_the_new_one_does_not_exist() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let home_text = home.to_string_lossy().into_owned();
        let lookup = env(&[("HOME", &home_text)]);
        let config = home.join(".config");
        let state = state_parent(home);

        std::fs::create_dir_all(config.join("dibs")).unwrap();
        std::fs::create_dir_all(state.join("dibs")).unwrap();
        let older = Locations::from_env(&lookup).unwrap();
        assert_eq!(older.config_dir, config.join("dibs"));
        assert_eq!(older.state_dir, state.join("dibs"));
        assert!(!config.join("yw").exists(), "nothing is created by looking");

        let explicit = env(&[("HOME", &home_text), (CONFIG_DIR_VAR, "/tmp/c")]);
        assert_eq!(
            Locations::from_env(&explicit).unwrap().config_dir,
            PathBuf::from("/tmp/c"),
            "a variable still wins over both"
        );

        std::fs::create_dir_all(config.join("yw")).unwrap();
        std::fs::create_dir_all(state.join("yw")).unwrap();
        let both = Locations::from_env(&lookup).unwrap();
        assert_eq!(both.config_dir, config.join("yw"));
        assert_eq!(both.state_dir, state.join("yw"));

        std::fs::remove_dir(config.join("yw")).unwrap();
        std::fs::remove_dir(config.join("dibs")).unwrap();
        std::fs::write(config.join("dibs"), "").unwrap();
        assert_eq!(
            Locations::from_env(&lookup).unwrap().config_dir,
            config.join("yw"),
            "a file under the older name is no directory to use"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn state_lives_in_application_support_on_macos() {
        let lookup = env(&[("HOME", "/Users/alice")]);
        assert_eq!(
            Locations::from_env(&lookup).unwrap().state_dir,
            PathBuf::from("/Users/alice/Library/Application Support/yw")
        );
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    #[test]
    fn state_lives_under_the_xdg_state_directory_on_linux() {
        let lookup = env(&[("HOME", "/home/alice")]);
        assert_eq!(
            Locations::from_env(&lookup).unwrap().state_dir,
            PathBuf::from("/home/alice/.local/state/yw")
        );
        let xdg = env(&[("HOME", "/home/alice"), ("XDG_STATE_HOME", "/xdg-state")]);
        assert_eq!(
            Locations::from_env(&xdg).unwrap().state_dir,
            PathBuf::from("/xdg-state/yw")
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_configuration_lives_under_appdata_on_windows() {
        let locations = Locations::from_env(&env(&[])).unwrap();
        let appdata = dirs::config_dir().unwrap();
        assert_eq!(locations.config_dir, appdata.join("yw"));
        assert_eq!(
            locations.state_dir,
            dirs::data_local_dir().unwrap().join("yw")
        );
    }
}
