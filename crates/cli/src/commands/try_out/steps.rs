//! Making what a try consists of, one thing after another, starting it again, and taking it away.

use std::fs;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use rand::RngExt as _;
use tokio::time::{Instant, sleep};

use yw_client::checkout::CheckoutConfig;
use yw_client::client::is_serving;
use yw_client::credentials::CredentialKey;
use yw_client::server_url::ServerUrl;
use yw_client::state::StateDir;
use yw_client::token::Token;
use yw_domain::handle::Handle;
use yw_domain::project::ProjectSlug;
use yw_domain::settings::{AreaDocument, SettingsDocument};

use super::engine::{Container, Engine};
use super::place::Place;
use super::record::{Record, Records};
use crate::context::Context;
use crate::failure::{Failure, sentence};
use crate::release::VERSION;

/// The ports a try's server is given one of. No system hands these out by itself, so the port is most
/// likely still free when the server is started again.
const PORTS: std::ops::Range<u16> = 20_000..30_000;

/// How many ports are tried when somebody else takes them first.
const PORTS_TRIED: usize = 5;

/// How long the server may take until it answers.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// The time between two looks whether it does.
const BETWEEN_LOOKS: Duration = Duration::from_millis(500);

/// The server's image, whose tags are the versions of yw.
const IMAGE: &str = "ghcr.io/hryvinskyi/yw";

/// The area of the whole repository.
const AREA: &str = "all";

/// What every step works with.
pub struct Steps<'a> {
    pub engine: &'a Engine,
    pub place: &'a Place,
    pub records: &'a Records,
    pub ctx: &'a Context,
}

impl Steps<'_> {
    /// Makes the try that `record` tells of, whose admin is shown as `shown`. The record is kept before
    /// each thing is made, and after a failure it leads to all that was made until then.
    ///
    /// # Errors
    /// The [`Failure`] of the step that failed.
    pub async fn make(&self, record: &mut Record, shown: &str) -> Result<(), Failure> {
        self.keep(record)?;
        self.engine.fetch(&record.image).await?;
        self.ctx.printer.note("The server starts.");
        self.engine.make_volume(record.tag()).await?;
        self.start_first(record).await?;
        self.wait_for(record).await?;
        let token = self.first_token(record, shown).await?;
        let credentials = self.ctx.credentials()?;
        credentials.save_in_file(&record.key, &token)?;
        self.write_settings(record)?;
        self.give_an_area().await?;
        record.is_whole = true;
        self.keep(record)
    }

    /// Starts the server at the record's port, or at another where somebody took that one meanwhile.
    async fn start_first(&self, record: &mut Record) -> Result<(), Failure> {
        for _ in 0..PORTS_TRIED {
            let started = self
                .engine
                .start_server(record.tag(), &record.image, record.port)
                .await;
            let Err(failure) = started else {
                return Ok(());
            };
            if let Some(container) = self.engine.container(record.tag()).await? {
                container.remove().await?;
            }
            if is_free(record.port) {
                return Err(failure);
            }
            record.lead_to(free_port()?)?;
            self.keep(record)?;
        }
        Err(no_port())
    }

    /// Starts the server of a try that was made earlier, with its data and at its port, and writes the
    /// settings file again where it is gone.
    ///
    /// # Errors
    /// `try_lost` when its data is gone, `port_taken`, and the [`Failure`] of a step.
    pub async fn start_again(&self, record: &mut Record) -> Result<(), Failure> {
        self.serve_again(record).await?;
        if self.settings()?.is_none() {
            self.write_settings(record)?;
        }
        self.keep(record)
    }

    /// Has the server answer again; one that runs stays as it is.
    async fn serve_again(&self, record: &Record) -> Result<(), Failure> {
        let container = self.engine.container(record.tag()).await?;
        if let Some(container) = &container
            && container.is_running().await?
        {
            return self.wait_for(record).await;
        }
        if self.engine.volume(record.tag()).await?.is_none() {
            return Err(Failure::refused(
                "try_lost",
                format!(
                    "The data of this try is no longer in {}; run yw try --remove, then yw try makes a new one.",
                    self.engine.title()
                ),
            ));
        }
        if !is_free(record.port) {
            return Err(Failure::refused(
                "port_taken",
                format!(
                    "Another program uses port {}, where the server of this try is reached; stop that program and run yw try again.",
                    record.port
                ),
            ));
        }
        match container {
            Some(container) => container.start().await?,
            None => {
                self.engine.fetch(&record.image).await?;
                self.engine
                    .start_server(record.tag(), &record.image, record.port)
                    .await?;
            }
        }
        self.wait_for(record).await
    }

    /// Waits until the server answers.
    async fn wait_for(&self, record: &Record) -> Result<(), Failure> {
        let since = Instant::now();
        while since.elapsed() < ANSWERS_WITHIN {
            if is_serving(&record.key.server).await {
                return Ok(());
            }
            let container = self.server_of(record).await?;
            if !container.is_running().await? {
                let log = container.end_of_log().await;
                return Err(silent(&format!("stopped by itself. {log}")));
            }
            sleep(BETWEEN_LOOKS).await;
        }
        let log = self.server_of(record).await?.end_of_log().await;
        let seconds = ANSWERS_WITHIN.as_secs();
        Err(silent(&format!(
            "did not answer within {seconds} seconds. {log}"
        )))
    }

    async fn server_of<'a>(&'a self, record: &'a Record) -> Result<Container<'a>, Failure> {
        let container = self.engine.container(record.tag()).await?;
        container.ok_or_else(|| silent("is gone, and somebody else removed its container."))
    }

    /// Makes the project, and answers its admin's token.
    async fn first_token(&self, record: &Record, shown: &str) -> Result<Token, Failure> {
        let container = self.server_of(record).await?;
        let project = format!("--project={}", record.key.project);
        let admin = format!("--admin={}", record.admin);
        let name = format!("--name={shown}");
        let args = ["admin", "init", &project, &admin, &name];
        let printed = container.server_prints("make the project", &args).await?;
        Token::parse(&printed).map_err(|_| {
            Failure::refused(
                "engine_failed",
                "The server made the project and printed no token of its admin.",
            )
        })
    }

    fn settings(&self) -> Result<Option<String>, Failure> {
        self.place.settings().map_err(|error| {
            Failure::config(
                "unreadable_settings",
                sentence(&format!("the settings file of this repository: {error}")),
            )
        })
    }

    fn write_settings(&self, record: &mut Record) -> Result<(), Failure> {
        let failed = |error: io::Error| {
            let file = self.place.settings_file();
            Failure::config(
                "unwritable_settings",
                sentence(&format!("{} could not be written: {error}", file.display())),
            )
        };
        if !self.place.is_hidden().map_err(failed)? {
            record.is_hidden_here = true;
            self.keep(record)?;
            self.place.hide().map_err(failed)?;
        }
        self.place.write_settings(&record.settings).map_err(failed)
    }

    /// Gives the project one area, so that work in the repository can be claimed at once.
    async fn give_an_area(&self) -> Result<(), Failure> {
        let connection = self.ctx.connect().await?;
        let document = SettingsDocument {
            areas: vec![AreaDocument {
                name: AREA.to_owned(),
                paths: vec!["**".to_owned()],
            }],
            ..SettingsDocument::default()
        };
        let applied = connection.client.apply_settings(&document).await;
        applied.map(drop).map_err(|error| connection.failed(error))
    }

    fn keep(&self, record: &Record) -> Result<(), Failure> {
        keep(record, self.records)
    }
}

/// Keeps the record as it is now.
///
/// # Errors
/// `unwritable_state`.
pub fn keep(record: &Record, records: &Records) -> Result<(), Failure> {
    records.keep(record).map_err(|error| {
        Failure::config(
            "unwritable_state",
            sentence(&format!(
                "yw could not note what becomes of the try: {error}"
            )),
        )
    })
}

/// What became of the things of a try that was to be taken away.
#[derive(Debug, Default)]
pub struct Cleared {
    /// What is still there because it could not be taken away, each with the reason.
    pub left: Vec<String>,
    /// Whether the settings file stays because it is no longer as yw wrote it.
    pub keeps_settings: bool,
}

/// Takes away what `record` tells of: only what carries the id of the try in its label, and the settings
/// file only as yw wrote it. A settings file that stays is listed by git again. What is gone already is
/// passed over, and what cannot be removed is said and stays in the record. Without an `engine` the
/// container and its data are passed over too.
pub async fn clear(
    record: &Record,
    engine: Option<&Engine>,
    place: &Place,
    records: &Records,
    ctx: &Context,
) -> Cleared {
    let mut cleared = Cleared::default();
    let mut try_to = |what: &str, done: Result<(), String>| {
        if let Err(reason) = done {
            cleared.left.push(format!("{what} ({reason})"));
        }
    };
    if let Some(engine) = engine {
        let name = &record.name;
        let container = remove_container(record, engine).await;
        try_to(
            &format!("the container {name}"),
            container.map_err(|failure| failure.message),
        );
        let volume = remove_volume(record, engine).await;
        try_to(
            &format!("the volume {name}"),
            volume.map_err(|failure| failure.message),
        );
    }
    let sign_in = ctx.credentials().and_then(|credentials| {
        credentials.forget(&record.key)?;
        Ok(())
    });
    try_to(
        "the stored sign-in",
        sign_in.map_err(|failure| failure.message),
    );
    let state = ctx.locations().map_err(|failure| failure.message);
    let state = state.and_then(|locations| {
        let state = StateDir::new(locations.state_dir(), &record.key);
        state.erase().map_err(|error| error.to_string())
    });
    try_to("what yw remembered of the server", state);
    let settings = remove_settings(record, place);
    let keeps_settings = matches!(settings, Ok(true));
    try_to(
        &format!(
            "{}, or the line that keeps git from listing it",
            place.settings_file().display()
        ),
        settings.map(drop).map_err(|error| error.to_string()),
    );
    cleared.keeps_settings = keeps_settings;
    if cleared.left.is_empty()
        && let Err(error) = records.forget(record)
    {
        tracing::debug!(%error, "the record of a try could not be removed");
    }
    cleared
}

async fn remove_container(record: &Record, engine: &Engine) -> Result<(), Failure> {
    match engine.container(record.tag()).await? {
        Some(container) => container.remove().await,
        None => Ok(()),
    }
}

async fn remove_volume(record: &Record, engine: &Engine) -> Result<(), Failure> {
    match engine.volume(record.tag()).await? {
        Some(volume) => volume.remove().await,
        None => Ok(()),
    }
}

/// Removes the settings file as yw wrote it, and in any case the line by which git did not list it.
/// Answers whether a file stays there, because it is another by now.
fn remove_settings(record: &Record, place: &Place) -> io::Result<bool> {
    let settings = place.settings()?;
    let is_another = settings
        .as_ref()
        .is_some_and(|text| *text != record.settings);
    if settings.is_some() && !is_another {
        fs::remove_file(place.settings_file())?;
    }
    if record.is_hidden_here {
        place.unhide()?;
    }
    Ok(is_another)
}

fn silent(what: &str) -> Failure {
    Failure::refused("server_silent", format!("The server {what}"))
}

impl Record {
    /// A try in the work tree at `root` that nothing is made for yet.
    ///
    /// # Errors
    /// `no_port` when this computer has no free one.
    pub fn new(
        root: &Path,
        engine: &Engine,
        project: ProjectSlug,
        admin: Handle,
    ) -> Result<Self, Failure> {
        let id = format!("{:016x}", rand::rng().random::<u64>());
        let port = free_port()?;
        let key = CredentialKey {
            server: server_at(port)?,
            project,
        };
        Ok(Self {
            name: format!("yw-try-{id}"),
            id,
            root: root.to_owned(),
            used: engine.used(),
            image: format!("{IMAGE}:{VERSION}"),
            port,
            settings: settings_text(&key),
            key,
            admin,
            is_hidden_here: false,
            is_whole: false,
        })
    }

    /// Has the try's server reached at `port`, in the record and in the settings file it writes.
    fn lead_to(&mut self, port: u16) -> Result<(), Failure> {
        let server = server_at(port)?;
        self.port = port;
        self.settings = settings_text(&CredentialKey {
            server: server.clone(),
            project: self.key.project.clone(),
        });
        self.key.server = server;
        Ok(())
    }
}

/// The server published at `port` of this computer.
fn server_at(port: u16) -> Result<ServerUrl, Failure> {
    ServerUrl::parse(&format!("http://127.0.0.1:{port}"))
        .map_err(|error| Failure::config("invalid_server", sentence(&error.to_string())))
}

/// The settings file that leads a checkout to the project of `key`.
fn settings_text(key: &CredentialKey) -> String {
    let config = CheckoutConfig {
        server: key.server.clone(),
        project: key.project.clone(),
        repo: None,
        ignored: Vec::new(),
    };
    let head =
        "# Written by yw try: a server on this computer alone. yw try --remove takes it away.\n";
    format!("{head}{}", config.text())
}

/// A port of the range that nothing listens on now.
fn free_port() -> Result<u16, Failure> {
    let mut random = rand::rng();
    (0..100)
        .map(|_| random.random_range(PORTS))
        .find(|&port| is_free(port))
        .ok_or_else(no_port)
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn no_port() -> Failure {
    Failure::refused(
        "no_port",
        "yw found no free port of this computer for the server.",
    )
}
