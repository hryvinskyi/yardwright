//! The project's settings, replaced whole.

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::StatusCode;
use axum::response::Response;
use serde::Serialize;

use yw_domain::settings::{ProjectSettings, SettingsDocument};

use crate::auth::Authed;
use crate::error::ApiError;
use crate::http::AppState;
use crate::views::reply;

#[derive(Serialize)]
pub(super) struct SettingsAnswer {
    /// The settings in force, in their normal form.
    settings: SettingsDocument,
    /// Whether they differ from the ones before.
    changed: bool,
    /// What in them works otherwise than the admin may expect, one sentence each.
    warnings: Vec<String>,
}

/// The warnings the settings in force call for: a repository that protects branches but not
/// `main`, into which a merge then completes no claim.
pub(super) fn settings_warnings(settings: &ProjectSettings) -> Vec<String> {
    settings
        .repos()
        .iter()
        .filter(|repo| repo.leaves_main_unprotected())
        .map(|repo| {
            let which = if settings.lists_repositories() {
                format!("Repository '{}'", repo.id)
            } else {
                "The repository".to_owned()
            };
            format!(
                "{which} protects branches but not main, so a pull request merged into main completes no claim; protect refs/heads/main too, or the repository's default branch if it is another."
            )
        })
        .collect()
}

/// Makes the body, a settings document, the project's settings, and answers them in their normal
/// form with the warnings they call for. Applying the settings in force again changes nothing.
///
/// # Errors
/// `forbidden` unless the caller is an admin; `invalid_settings` naming the first setting at fault;
/// `invalid_json` for a body that is no settings document, or that names the knowledge base on a server that
/// does not try it.
pub async fn apply_settings(
    State(state): State<AppState>,
    Authed(actor): Authed,
    body: Result<Json<SettingsDocument>, JsonRejection>,
) -> Result<Response, ApiError> {
    actor.require_admin()?;
    let Json(document) = body?;
    if document.knowledge.is_some() && !state.trial_knowledge {
        return Err(ApiError::wrong_shape());
    }
    let applied = state.app.apply_settings.execute(&actor, document).await?;
    Ok(reply(
        StatusCode::OK,
        &SettingsAnswer {
            settings: applied.settings.to_document(),
            changed: applied.changed,
            warnings: settings_warnings(&applied.settings),
        },
    ))
}
