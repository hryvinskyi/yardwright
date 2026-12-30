//! Whether a server is up, asked by somebody who has no token yet.

use std::time::Duration;

use serde::Deserialize;

use super::connecting_to;
use crate::server_url::ServerUrl;

/// How long one question waits.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
struct Health {
    ok: bool,
}

/// Whether a yw server answers at `server`: `GET /health`, asked once.
pub async fn is_serving(server: &ServerUrl) -> bool {
    match health(server).await {
        Ok(health) => health.ok,
        Err(error) => {
            tracing::debug!(%error, "no server answers yet");
            false
        }
    }
}

async fn health(server: &ServerUrl) -> reqwest::Result<Health> {
    let http = connecting_to(server).timeout(PATIENCE).build()?;
    let answer = http.get(server.route("/health")).send().await?;
    answer.error_for_status()?.json().await
}
