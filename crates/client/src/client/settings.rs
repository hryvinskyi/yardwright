//! The project's settings.

use reqwest::Method;

use yw_domain::settings::SettingsDocument;

use super::Client;
use crate::api::SettingsApplied;
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/admin/settings`: makes a settings document the project's settings.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn apply_settings(
        &self,
        settings: &SettingsDocument,
    ) -> Result<SettingsApplied, ClientError> {
        self.send_repeatable(
            self.request(Method::PUT, "/v1/admin/settings")
                .json(settings),
        )
        .await
    }
}
