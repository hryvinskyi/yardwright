//! The server's configuration, read once from environment variables through an injected lookup, so
//! the parser is a pure function: the binary passes the process environment, tests pass a map.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::time::Duration;

use axum::http::{HeaderName, Uri};
use thiserror::Error;
use tracing::level_filters::LevelFilter;

use semver::Version;
use yw_app::use_cases::NewProjects;
use yw_domain::config_names::Ignored;
use yw_domain::item::AttachedFile;

use crate::client_ip::{Cidr, ProxyTrust};
use crate::versions::ClientVersions;

mod embed;
mod files;
mod notify;

#[cfg(test)]
mod embed_tests;

#[cfg(test)]
mod files_tests;

#[cfg(test)]
mod github_tests;

#[cfg(test)]
mod token_key_tests;

pub use embed::EmbedConfig;
pub use notify::{DEFAULT_SMTP_PORT, NotifyConfig, SlackConfig, TelegramConfig};

/// The base address of GitHub's API when `YW_GITHUB_API_URL` is not set.
pub const DEFAULT_GITHUB_API: &str = "https://api.github.com";

/// The address the server listens on when `YW_LISTEN` is not set.
pub const DEFAULT_LISTEN: &str = "0.0.0.0:8080";

/// The header a trusted proxy names the client in when `YW_CLIENT_IP_HEADER` is not set.
pub const DEFAULT_CLIENT_IP_HEADER: &str = "X-Forwarded-For";

/// How often a snapshot is taken when `YW_SNAPSHOT_EVERY` is not set.
pub const DEFAULT_SNAPSHOT_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// How many snapshots are kept when `YW_SNAPSHOT_KEEP` is not set.
pub const DEFAULT_SNAPSHOT_KEEP: NonZeroUsize = NonZeroUsize::MIN.saturating_add(27);

/// The shortest interval between snapshots: each one copies the whole database.
pub const MIN_SNAPSHOT_EVERY: Duration = Duration::from_secs(60);

/// The longest interval between snapshots.
pub const MAX_SNAPSHOT_EVERY: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The most snapshots that may be kept.
pub const MAX_SNAPSHOT_KEEP: usize = 10_000;

/// The server's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// The SQLite database file (`YW_DATABASE`).
    pub database: PathBuf,
    /// The SQLite file of the graphs of code that the team shares, when the server keeps them
    /// (`YW_CODE_DATABASE`).
    pub code_database: Option<PathBuf>,
    /// The SQLite file of the index by which notes are found, when the server keeps one
    /// (`YW_KNOWLEDGE_DATABASE`).
    pub knowledge_database: Option<PathBuf>,
    /// The address to listen on (`YW_LISTEN`).
    pub listen: SocketAddr,
    /// The reverse proxies whose word on the client's address is taken, when there are any
    /// (`YW_TRUST_PROXY`, `YW_TRUSTED_PROXIES`, `YW_CLIENT_IP_HEADER`).
    pub proxy: Option<ProxyTrust>,
    /// The most detailed level written to the log (`YW_LOG`).
    pub log: LevelFilter,
    /// Where and how often snapshots are taken, when they are (`YW_SNAPSHOT_DIR`,
    /// `YW_SNAPSHOT_EVERY`, `YW_SNAPSHOT_KEEP`).
    pub snapshots: Option<SnapshotConfig>,
    /// The oldest client served and the client recommended (`YW_MIN_CLIENT`,
    /// `YW_LATEST_CLIENT`).
    pub versions: ClientVersions,
    /// The outside channels members are told through, when any is configured
    /// (`YW_PUBLIC_URL`, `YW_SLACK_*`, `YW_TELEGRAM_*`, `YW_SMTP_*`).
    pub notify: Option<NotifyConfig>,
    /// The local embedding model items are matched by meaning with, when it is configured
    /// (`YW_EMBED_MODEL_DIR`, `YW_EMBED_THREADS`).
    pub embed: Option<EmbedConfig>,
    /// The local embedding model notes are found by meaning with, when it is configured
    /// (`YW_KNOWLEDGE_MODEL_DIR`, `YW_EMBED_THREADS`).
    pub knowledge_model: Option<EmbedConfig>,
    /// The file of the key members' tracker tokens are encrypted under, when the server keeps
    /// them (`YW_TOKEN_KEY_FILE`).
    pub token_key: Option<PathBuf>,
    /// The base address of GitHub's API, without a trailing slash (`YW_GITHUB_API_URL`).
    pub github_api: String,
    /// Who makes projects on this server (`YW_NEW_PROJECTS`).
    pub new_projects: NewProjects,
    /// Whether members may sign in by a link sent to their address (`YW_MAIL_SIGN_IN`).
    pub mail_sign_in: bool,
    /// The most bytes the files attached in one project hold together (`YW_FILES_LIMIT`); `0` takes
    /// no files.
    pub files_limit: u64,
    /// Where the operator takes reports of problems with yw, when they take them themselves
    /// (`YW_SUPPORT_URL`).
    pub support_url: Option<String>,
    /// Whether projects may turn a knowledge base on, which is not finished (`YW_TRIAL_KNOWLEDGE`).
    pub trial_knowledge: bool,
}

/// Where snapshots of the database are written, how often, and how many are kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnapshotConfig {
    /// The directory the snapshots are written into. It must exist.
    pub dir: PathBuf,
    /// The time between two scheduled snapshots.
    pub every: Duration,
    /// How many of the newest snapshots are kept.
    pub keep: NonZeroUsize,
}

/// Why the configuration is refused. Each message names the variable at fault.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigError {
    /// A required variable is not set.
    #[error("{var} is not set; {hint}")]
    Missing {
        /// The variable.
        var: &'static str,
        /// What to set it to.
        hint: &'static str,
    },
    /// A variable holds a value its rules refuse.
    #[error("{var} is not valid: {reason}")]
    Invalid {
        /// The variable.
        var: &'static str,
        /// The rule broken.
        reason: String,
    },
    /// A variable naming where the data lives is set under its older name too, to another value.
    #[error(
        "{new} and {old} are set to different values, and only {new} would be read; unset {old}, or set it to the value of {new}"
    )]
    Conflicting {
        /// The variable's name (`YW_X`).
        new: String,
        /// Its older name (`DIBS_X`).
        old: String,
    },
}

/// The variables that name where the data lives. Set under both spellings to different values,
/// the older one is refused rather than ignored: the image sets the new names itself, so an
/// operator's own older one would otherwise lose without a word, and the server would serve an
/// empty database beside the operator's file.
const DATA_LOCATIONS: [&str; 2] = ["YW_DATABASE", "YW_SNAPSHOT_DIR"];

/// Sorts the variables set under both spellings with different values into those the server
/// refuses and those it only warns about, which it answers.
///
/// # Errors
/// [`ConfigError::Conflicting`] for the first variable naming where the data lives.
pub fn ignored_names(ignored: &[Ignored]) -> Result<Vec<Ignored>, ConfigError> {
    if let Some(pair) = ignored
        .iter()
        .find(|pair| DATA_LOCATIONS.contains(&pair.new_name()))
    {
        return Err(ConfigError::Conflicting {
            new: pair.new_name().to_owned(),
            old: pair.old_name().to_owned(),
        });
    }
    Ok(ignored.to_vec())
}

impl Config {
    /// Reads the configuration through `lookup`, which answers a variable's value or `None` when it
    /// is not set. An empty value counts as not set.
    ///
    /// # Errors
    /// [`ConfigError`] naming the first variable at fault.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let get = |var: &str| lookup(var).filter(|value| !value.trim().is_empty());
        let database = get("YW_DATABASE")
            .map(PathBuf::from)
            .ok_or(ConfigError::Missing {
                var: "YW_DATABASE",
                hint: "set it to the path of the database file",
            })?;
        let listen_text = get("YW_LISTEN").unwrap_or_else(|| DEFAULT_LISTEN.to_owned());
        let listen =
            listen_text
                .trim()
                .parse::<SocketAddr>()
                .map_err(|_| ConfigError::Invalid {
                    var: "YW_LISTEN",
                    reason: "it is an address and a port, such as 0.0.0.0:8080".to_owned(),
                })?;
        let trust = match get("YW_TRUST_PROXY").as_deref().map(str::trim) {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    var: "YW_TRUST_PROXY",
                    reason: "it is 0 or 1".to_owned(),
                });
            }
        };
        let trusted = get("YW_TRUSTED_PROXIES")
            .map(|text| parse_cidrs(&text))
            .transpose()?;
        let header = parse_header(get("YW_CLIENT_IP_HEADER"))?;
        let proxy = if trust {
            let trusted = trusted.ok_or(ConfigError::Missing {
                var: "YW_TRUSTED_PROXIES",
                hint: "with YW_TRUST_PROXY=1 it lists the proxies' addresses as CIDRs, such as 172.18.0.0/16",
            })?;
            Some(ProxyTrust::new(trusted, header))
        } else {
            None
        };
        let log = match get("YW_LOG") {
            None => LevelFilter::INFO,
            Some(text) => text
                .trim()
                .to_ascii_lowercase()
                .parse::<LevelFilter>()
                .map_err(|_| ConfigError::Invalid {
                    var: "YW_LOG",
                    reason: "it is one of error, warn, info, debug, trace or off".to_owned(),
                })?,
        };
        let snapshots = parse_snapshots(&get)?;
        let snapshot_dir = snapshots.as_ref().map(|snapshots| &*snapshots.dir);
        let files = files::parse_files(&get, &database, snapshot_dir)?;
        let versions = parse_versions(&get)?;
        let notify = notify::parse_notify(&get)?;
        let models = embed::parse_models(&get)?;
        let token_key = get("YW_TOKEN_KEY_FILE").map(|text| PathBuf::from(text.trim()));
        let github_api = parse_github_api(get("YW_GITHUB_API_URL"))?;
        let new_projects = match get("YW_NEW_PROJECTS").as_deref().map(str::trim) {
            None | Some("operator") => NewProjects::Operator,
            Some("admins") => NewProjects::Admins,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    var: "YW_NEW_PROJECTS",
                    reason:
                        "it is operator, or admins to let the admin of any project here make one"
                            .to_owned(),
                });
            }
        };
        let mail_sign_in = match get("YW_MAIL_SIGN_IN").as_deref().map(str::trim) {
            None | Some("on") => true,
            Some("off") => false,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    var: "YW_MAIL_SIGN_IN",
                    reason: "it is on, or off to let nobody sign in by a link sent by mail"
                        .to_owned(),
                });
            }
        };
        let files_limit = match get("YW_FILES_LIMIT") {
            Some(text) => parse_files_limit(&text)?,
            None => AttachedFile::MOST_IN_PROJECT,
        };
        let support_url = get("YW_SUPPORT_URL")
            .map(|text| parse_support_url(&text))
            .transpose()?;
        let trial_knowledge = match get("YW_TRIAL_KNOWLEDGE").as_deref().map(str::trim) {
            None | Some("0") => false,
            Some("1") => true,
            Some(_) => {
                return Err(ConfigError::Invalid {
                    var: "YW_TRIAL_KNOWLEDGE",
                    reason: "it is 1 to try what is not finished, or 0".to_owned(),
                });
            }
        };
        Ok(Self {
            database,
            code_database: files.code,
            knowledge_database: files.knowledge,
            listen,
            proxy,
            log,
            snapshots,
            versions,
            notify,
            embed: models.items,
            knowledge_model: models.notes,
            token_key,
            github_api,
            new_projects,
            mail_sign_in,
            files_limit,
            support_url,
            trial_knowledge,
        })
    }
}

/// A whole number followed by `MB` or `GB`, such as `500MB` or `2GB`; or `0`.
fn parse_files_limit(text: &str) -> Result<u64, ConfigError> {
    let text = text.trim().to_ascii_uppercase();
    let (number, unit) = match (text.strip_suffix("MB"), text.strip_suffix("GB")) {
        (Some(number), _) => (number, 1024 * 1024),
        (_, Some(number)) => (number, 1024 * 1024 * 1024),
        _ if text == "0" => ("0", 1),
        _ => ("", 1),
    };
    let number = number.trim_end();
    let digits = number.bytes().all(|byte| byte.is_ascii_digit());
    let bytes = number.parse::<u64>().ok().filter(|_| digits);
    bytes
        .and_then(|number| number.checked_mul(unit))
        .ok_or_else(|| ConfigError::Invalid {
            var: "YW_FILES_LIMIT",
            reason:
                "it is a whole number and MB or GB, such as 500MB or 2GB, or 0 to take no files"
                    .to_owned(),
        })
}

/// The base address of GitHub's API: `text` without the blanks around it and its trailing
/// slash, or GitHub's public API when it is not set.
fn parse_github_api(text: Option<String>) -> Result<String, ConfigError> {
    let Some(text) = text else {
        return Ok(DEFAULT_GITHUB_API.to_owned());
    };
    let api = text.trim().trim_end_matches('/');
    if web_address(api, &["http", "https"]).is_some() {
        Ok(api.to_owned())
    } else {
        Err(ConfigError::Invalid {
            var: "YW_GITHUB_API_URL",
            reason: "it is the http:// or https:// address of GitHub's API, such as https://api.github.com"
                .to_owned(),
        })
    }
}

/// The address of the page where the operator takes reports. Every member's browser is sent there, so
/// it holds no user name or password.
fn parse_support_url(text: &str) -> Result<String, ConfigError> {
    let address = text.trim();
    let names_nobody = |uri: &Uri| {
        uri.authority()
            .is_some_and(|authority| !authority.as_str().contains('@'))
    };
    if web_address(address, &["https"]).is_some_and(|uri| names_nobody(&uri)) {
        Ok(address.to_owned())
    } else {
        Err(ConfigError::Invalid {
            var: "YW_SUPPORT_URL",
            reason: "it is the https:// address of a page, without a user name or a password, such as https://support.example.com/yw"
                .to_owned(),
        })
    }
}

/// The whole web address `text` is, with one of these schemes; `None` for any other text.
fn web_address(text: &str, schemes: &[&str]) -> Option<Uri> {
    let uri = text.parse::<Uri>().ok()?;
    let named = uri
        .scheme_str()
        .is_some_and(|scheme| schemes.contains(&scheme));
    (named && uri.authority().is_some()).then_some(uri)
}

fn parse_versions(get: &impl Fn(&str) -> Option<String>) -> Result<ClientVersions, ConfigError> {
    let min = get("YW_MIN_CLIENT")
        .map(|text| parse_version("YW_MIN_CLIENT", &text))
        .transpose()?;
    let latest = get("YW_LATEST_CLIENT")
        .map(|text| parse_version("YW_LATEST_CLIENT", &text))
        .transpose()?;
    ClientVersions::new(min, latest).map_err(|error| ConfigError::Invalid {
        var: "YW_LATEST_CLIENT",
        reason: format!("{error}; raise it to YW_MIN_CLIENT or above"),
    })
}

/// A release version such as `1.4.0`, written with or without a leading `v`.
fn parse_version(var: &'static str, text: &str) -> Result<Version, ConfigError> {
    let text = text.trim();
    Version::parse(text.strip_prefix('v').unwrap_or(text)).map_err(|_| ConfigError::Invalid {
        var,
        reason: "it is a release version, such as 1.4.0".to_owned(),
    })
}

fn parse_snapshots(
    get: &impl Fn(&str) -> Option<String>,
) -> Result<Option<SnapshotConfig>, ConfigError> {
    let every = get("YW_SNAPSHOT_EVERY")
        .map(|text| parse_every(&text))
        .transpose()?;
    let keep = get("YW_SNAPSHOT_KEEP")
        .map(|text| parse_keep(&text))
        .transpose()?;
    let Some(dir) = get("YW_SNAPSHOT_DIR") else {
        if every.is_some() || keep.is_some() {
            return Err(ConfigError::Missing {
                var: "YW_SNAPSHOT_DIR",
                hint: "YW_SNAPSHOT_EVERY and YW_SNAPSHOT_KEEP need the directory the snapshots are written into",
            });
        }
        return Ok(None);
    };
    Ok(Some(SnapshotConfig {
        dir: PathBuf::from(dir.trim()),
        every: every.unwrap_or(DEFAULT_SNAPSHOT_EVERY),
        keep: keep.unwrap_or(DEFAULT_SNAPSHOT_KEEP),
    }))
}

/// A whole number followed by `s`, `m`, `h` or `d`, such as `6h`, between
/// [`MIN_SNAPSHOT_EVERY`] and [`MAX_SNAPSHOT_EVERY`].
fn parse_every(text: &str) -> Result<Duration, ConfigError> {
    let invalid = |reason: &str| ConfigError::Invalid {
        var: "YW_SNAPSHOT_EVERY",
        reason: reason.to_owned(),
    };
    let text = text.trim();
    let split = text
        .find(|c: char| !c.is_ascii_digit())
        .ok_or_else(|| invalid("it is a number and a unit, such as 6h, 30m or 1d"))?;
    let (number, unit) = text.split_at(split);
    let number: u64 = number
        .parse()
        .map_err(|_| invalid("it is a number and a unit, such as 6h, 30m or 1d"))?;
    let unit_seconds: u64 = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 60 * 60,
        "d" => 24 * 60 * 60,
        _ => return Err(invalid("its unit is one of s, m, h or d, such as 6h")),
    };
    let every = number
        .checked_mul(unit_seconds)
        .map(Duration::from_secs)
        .ok_or_else(|| invalid("it is at most 30d"))?;
    if every < MIN_SNAPSHOT_EVERY {
        return Err(invalid(
            "it is at least 1m; every snapshot copies the whole database",
        ));
    }
    if every > MAX_SNAPSHOT_EVERY {
        return Err(invalid("it is at most 30d"));
    }
    Ok(every)
}

/// A whole number from 1 to [`MAX_SNAPSHOT_KEEP`].
fn parse_keep(text: &str) -> Result<NonZeroUsize, ConfigError> {
    text.trim()
        .parse::<usize>()
        .ok()
        .filter(|keep| *keep <= MAX_SNAPSHOT_KEEP)
        .and_then(NonZeroUsize::new)
        .ok_or_else(|| ConfigError::Invalid {
            var: "YW_SNAPSHOT_KEEP",
            reason: "it is a whole number from 1 to 10000; the newest snapshot is always kept"
                .to_owned(),
        })
}

fn parse_cidrs(text: &str) -> Result<Vec<Cidr>, ConfigError> {
    let cidrs: Vec<Cidr> = text
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            Cidr::parse(part).map_err(|reason| ConfigError::Invalid {
                var: "YW_TRUSTED_PROXIES",
                reason: format!("'{part}': {reason}"),
            })
        })
        .collect::<Result<_, _>>()?;
    if cidrs.is_empty() {
        return Err(ConfigError::Invalid {
            var: "YW_TRUSTED_PROXIES",
            reason: "it names no address".to_owned(),
        });
    }
    Ok(cidrs)
}

fn parse_header(text: Option<String>) -> Result<HeaderName, ConfigError> {
    let text = text.unwrap_or_else(|| DEFAULT_CLIENT_IP_HEADER.to_owned());
    HeaderName::from_bytes(text.trim().as_bytes()).map_err(|_| ConfigError::Invalid {
        var: "YW_CLIENT_IP_HEADER",
        reason: "it is an HTTP header name, such as X-Forwarded-For".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use yw_domain::config_names::resolve;

    use super::*;

    fn parse(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(|var| map.get(var).cloned())
    }

    #[test]
    fn only_the_database_is_required() {
        let config = parse(&[("YW_DATABASE", "/var/lib/yw/yw.db")]).unwrap();
        assert_eq!(config.database, PathBuf::from("/var/lib/yw/yw.db"));
        assert_eq!(config.listen, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(config.proxy, None);
        assert_eq!(config.log, LevelFilter::INFO);
        assert_eq!(config.snapshots, None);
        assert_eq!(config.versions, ClientVersions::default());
        assert_eq!(config.files_limit, 1024 * 1024 * 1024);
    }

    #[test]
    fn the_files_of_a_project_are_limited_in_megabytes_or_gigabytes() {
        let limit = |text| {
            let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_FILES_LIMIT", text)]);
            config.map(|config| config.files_limit)
        };
        assert_eq!(limit("500MB"), Ok(500 * 1024 * 1024));
        assert_eq!(limit(" 2 gb "), Ok(2 * 1024 * 1024 * 1024));
        assert_eq!(limit("0"), Ok(0));
        for text in [
            "500",
            "1.5GB",
            "-1GB",
            "+1GB",
            "MB",
            "2TB",
            "18446744073709551615GB",
        ] {
            let refused = limit(text).unwrap_err().to_string();
            assert!(refused.contains("YW_FILES_LIMIT"), "{text}: {refused}");
        }
    }

    #[test]
    fn the_operator_makes_the_projects_unless_admins_are_let_to() {
        let allowed = |text| {
            let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_NEW_PROJECTS", text)]);
            config.map(|config| config.new_projects)
        };
        for (text, who) in [
            ("", NewProjects::Operator),
            ("operator", NewProjects::Operator),
            (" admins ", NewProjects::Admins),
        ] {
            assert_eq!(allowed(text), Ok(who), "{text}");
        }
        let refused = allowed("everybody").unwrap_err().to_string();
        for named in ["YW_NEW_PROJECTS", "operator", "admins"] {
            assert!(refused.contains(named), "{named}: {refused}");
        }
    }

    #[test]
    fn a_knowledge_base_is_tried_only_where_the_operator_says_so() {
        let tried = |text| {
            let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_TRIAL_KNOWLEDGE", text)]);
            config.map(|config| config.trial_knowledge)
        };
        for (text, is_tried) in [("", false), ("0", false), (" 1 ", true)] {
            assert_eq!(tried(text), Ok(is_tried), "{text}");
        }
        let refused = tried("yes").unwrap_err().to_string();
        assert!(refused.contains("YW_TRIAL_KNOWLEDGE"), "{refused}");
    }

    #[test]
    fn members_may_sign_in_by_mail_unless_the_operator_turns_it_off() {
        let allowed = |text| {
            let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_MAIL_SIGN_IN", text)]);
            config.map(|config| config.mail_sign_in)
        };
        for (text, may) in [("", true), ("on", true), (" off ", false)] {
            assert_eq!(allowed(text), Ok(may), "{text}");
        }
        let refused = allowed("no").unwrap_err().to_string();
        for named in ["YW_MAIL_SIGN_IN", "on", "off"] {
            assert!(refused.contains(named), "{named}: {refused}");
        }
    }

    #[test]
    fn reports_go_to_the_operator_only_at_an_https_address_without_a_password() {
        let taken = |text: &str| {
            let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_SUPPORT_URL", text)]);
            config.map(|config| config.support_url)
        };
        assert_eq!(taken(""), Ok(None));
        let page = "https://support.example.com/new?about=yw";
        assert_eq!(taken(&format!(" {page} ")), Ok(Some(page.to_owned())));
        for refused in [
            "http://support.example.com",
            "javascript:alert(1)",
            "support.example.com",
            "https://alice:secret@support.example.com",
        ] {
            let why = taken(refused).unwrap_err().to_string();
            assert!(why.contains("YW_SUPPORT_URL"), "{refused}: {why}");
            assert!(!why.contains("secret"), "{why}");
        }
    }

    #[test]
    fn the_client_versions_are_release_versions_in_order() {
        let config = parse(&[
            ("YW_DATABASE", "yw.db"),
            ("YW_MIN_CLIENT", " v0.4.0 "),
            ("YW_LATEST_CLIENT", "0.5.1"),
        ])
        .unwrap();
        assert_eq!(
            config.versions.min().map(ToString::to_string).as_deref(),
            Some("0.4.0")
        );
        assert_eq!(
            config.versions.latest().map(ToString::to_string).as_deref(),
            Some("0.5.1")
        );
        let cases: &[(&[(&str, &str)], &str)] = &[
            (&[("YW_MIN_CLIENT", "four")], "YW_MIN_CLIENT"),
            (&[("YW_LATEST_CLIENT", "1.2")], "YW_LATEST_CLIENT"),
            (
                &[("YW_MIN_CLIENT", "0.5.0"), ("YW_LATEST_CLIENT", "0.4.9")],
                "YW_LATEST_CLIENT",
            ),
        ];
        for (pairs, var) in cases {
            let mut all = vec![("YW_DATABASE", "yw.db")];
            all.extend_from_slice(pairs);
            let error = parse(&all).unwrap_err();
            assert!(error.to_string().starts_with(var), "{pairs:?}: {error}");
        }
    }

    #[test]
    fn a_snapshot_directory_turns_snapshots_on_with_the_defaults() {
        let config = parse(&[("YW_DATABASE", "yw.db"), ("YW_SNAPSHOT_DIR", "/snapshots")]).unwrap();
        let snapshots = config.snapshots.unwrap();
        assert_eq!(snapshots.dir, PathBuf::from("/snapshots"));
        assert_eq!(snapshots.every, Duration::from_secs(6 * 60 * 60));
        assert_eq!(snapshots.keep.get(), 28);
    }

    #[test]
    fn the_interval_and_retention_are_read_in_their_units() {
        let cases: &[(&str, u64)] = &[("90s", 90), ("30m", 1800), ("6h", 21_600), ("1d", 86_400)];
        for (text, seconds) in cases {
            let config = parse(&[
                ("YW_DATABASE", "yw.db"),
                ("YW_SNAPSHOT_DIR", "/snapshots"),
                ("YW_SNAPSHOT_EVERY", text),
                ("YW_SNAPSHOT_KEEP", " 3 "),
            ])
            .unwrap();
            let snapshots = config.snapshots.unwrap();
            assert_eq!(snapshots.every, Duration::from_secs(*seconds), "{text}");
            assert_eq!(snapshots.keep.get(), 3);
        }
    }

    #[test]
    fn a_nonsensical_interval_or_retention_is_refused() {
        let cases: &[(&str, &str, &str)] = &[
            ("YW_SNAPSHOT_EVERY", "0h", "at least 1m"),
            ("YW_SNAPSHOT_EVERY", "30s", "at least 1m"),
            ("YW_SNAPSHOT_EVERY", "31d", "at most 30d"),
            ("YW_SNAPSHOT_EVERY", "99999999999999999d", "at most 30d"),
            ("YW_SNAPSHOT_EVERY", "6", "a number and a unit"),
            ("YW_SNAPSHOT_EVERY", "h", "a number and a unit"),
            ("YW_SNAPSHOT_EVERY", "-6h", "a number and a unit"),
            ("YW_SNAPSHOT_EVERY", "6 hours", "its unit"),
            ("YW_SNAPSHOT_KEEP", "0", "from 1 to 10000"),
            ("YW_SNAPSHOT_KEEP", "-1", "from 1 to 10000"),
            ("YW_SNAPSHOT_KEEP", "10001", "from 1 to 10000"),
            ("YW_SNAPSHOT_KEEP", "many", "from 1 to 10000"),
        ];
        for (var, value, reason) in cases {
            let error = parse(&[
                ("YW_DATABASE", "yw.db"),
                ("YW_SNAPSHOT_DIR", "/snapshots"),
                (var, value),
            ])
            .unwrap_err();
            let text = error.to_string();
            assert!(text.starts_with(var), "{var}={value}: {text}");
            assert!(text.contains(reason), "{var}={value}: {text}");
        }
    }

    #[test]
    fn snapshot_settings_without_a_directory_are_refused() {
        for var in ["YW_SNAPSHOT_EVERY", "YW_SNAPSHOT_KEEP"] {
            let value = if var == "YW_SNAPSHOT_EVERY" {
                "6h"
            } else {
                "3"
            };
            let error = parse(&[("YW_DATABASE", "yw.db"), (var, value)]).unwrap_err();
            assert!(
                error.to_string().starts_with("YW_SNAPSHOT_DIR is not set"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_missing_database_names_the_variable() {
        let error = parse(&[]).unwrap_err();
        assert!(error.to_string().starts_with("YW_DATABASE is not set"));
        let error = parse(&[("YW_DATABASE", "  ")]).unwrap_err();
        assert!(matches!(
            error,
            ConfigError::Missing {
                var: "YW_DATABASE",
                ..
            }
        ));
    }

    #[test]
    fn every_invalid_value_names_its_variable() {
        let cases: &[(&[(&str, &str)], &str)] = &[
            (&[("YW_LISTEN", "localhost")], "YW_LISTEN"),
            (&[("YW_TRUST_PROXY", "yes")], "YW_TRUST_PROXY"),
            (&[("YW_TRUST_PROXY", "1")], "YW_TRUSTED_PROXIES"),
            (
                &[
                    ("YW_TRUST_PROXY", "1"),
                    ("YW_TRUSTED_PROXIES", "10.0.0.0/33"),
                ],
                "YW_TRUSTED_PROXIES",
            ),
            (&[("YW_TRUSTED_PROXIES", " , ")], "YW_TRUSTED_PROXIES"),
            (
                &[("YW_CLIENT_IP_HEADER", "bad header")],
                "YW_CLIENT_IP_HEADER",
            ),
            (&[("YW_LOG", "loud")], "YW_LOG"),
        ];
        for (pairs, var) in cases {
            let mut all = vec![("YW_DATABASE", "yw.db")];
            all.extend_from_slice(pairs);
            let error = parse(&all).unwrap_err();
            assert!(error.to_string().starts_with(var), "{pairs:?}: {error}");
        }
    }

    #[test]
    fn a_trusted_proxy_comes_with_its_header() {
        let config = parse(&[
            ("YW_DATABASE", "yw.db"),
            ("YW_LISTEN", "127.0.0.1:9000"),
            ("YW_TRUST_PROXY", "1"),
            ("YW_TRUSTED_PROXIES", "172.18.0.0/16, 10.0.0.1"),
            ("YW_CLIENT_IP_HEADER", "CF-Connecting-IP"),
            ("YW_LOG", "DEBUG"),
        ])
        .unwrap();
        assert_eq!(config.listen, "127.0.0.1:9000".parse().unwrap());
        let proxy = config.proxy.unwrap();
        assert_eq!(proxy.header().as_str(), "cf-connecting-ip");
        assert_eq!(proxy.trusted().len(), 2);
        assert_eq!(config.log, LevelFilter::DEBUG);
    }

    #[test]
    fn an_older_name_for_where_the_data_lives_set_to_another_value_is_refused() {
        let refused: &[(&str, &str)] = &[
            ("DIBS_DATABASE", "YW_DATABASE"),
            ("DIBS_SNAPSHOT_DIR", "YW_SNAPSHOT_DIR"),
        ];
        for (old, new) in refused {
            let names = resolve(
                [(*old, "/data/old"), (*new, "/data/new")]
                    .into_iter()
                    .map(|(name, value)| (name.to_owned(), value.to_owned()))
                    .collect(),
            );
            let error = ignored_names(&names.ignored).unwrap_err();
            let text = error.to_string();
            assert!(text.contains(old) && text.contains(new), "{text}");
        }
        let names = resolve(
            [("DIBS_LOG", "debug"), ("YW_LOG", "info")]
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .collect(),
        );
        let warned = ignored_names(&names.ignored).unwrap();
        assert_eq!(warned, names.ignored);
        assert_eq!(warned.len(), 1);
    }

    #[test]
    fn proxies_listed_without_trust_are_checked_but_not_used() {
        let config = parse(&[
            ("YW_DATABASE", "yw.db"),
            ("YW_TRUST_PROXY", "0"),
            ("YW_TRUSTED_PROXIES", "10.0.0.0/8"),
        ])
        .unwrap();
        assert_eq!(config.proxy, None);
    }
}
