//! `yw admin settings`.

use std::path::Path;

use yw_domain::settings::SettingsDocument;

use crate::context::{Connection, Context};
use crate::failure::{Failure, sentence};

/// Makes the settings file at `path` the project's settings.
///
/// # Errors
/// A [`Failure`] for a file that cannot be read or holds no settings, and that of the call.
pub(super) async fn apply(
    path: &Path,
    connection: &Connection,
    ctx: &Context,
) -> Result<(), Failure> {
    let document = read(path)?;
    let applied = connection.client.apply_settings(&document).await;
    let applied = applied.map_err(|error| connection.failed(error))?;
    ctx.printer.show(&applied, || {
        if applied.changed {
            "The settings are applied.".to_owned()
        } else {
            "The settings were already in force; nothing changed.".to_owned()
        }
    });
    for warning in &applied.warnings {
        ctx.printer.warn(warning);
    }
    Ok(())
}

fn read(path: &Path) -> Result<SettingsDocument, Failure> {
    let text = std::fs::read_to_string(path).map_err(|_| {
        Failure::config(
            "unreadable_settings",
            format!("{} cannot be read.", path.display()),
        )
    })?;
    toml::from_str(&text).map_err(|error| {
        Failure::config(
            "invalid_settings",
            sentence(&format!(
                "{} is not a settings file: {}",
                path.display(),
                error.message()
            )),
        )
    })
}
