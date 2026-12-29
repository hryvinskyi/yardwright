//! Whom a token signs in as: GitHub's user of the token, and the scopes a classic token reports
//! in the `X-OAuth-Scopes` header. A token GitHub refuses is told apart from a GitHub that could
//! not be asked; a limit or a fault is the second.

use async_trait::async_trait;

use yw_app::ports::{RefusedReason, TokenVerifier, TrackerError, Verified, VerifyError};
use yw_app::tracker_token::TrackerToken;
use yw_domain::member::ExternalLogin;

use crate::GitHubTracker;
use crate::transport::{Call, decode, unexpected};
use crate::wire::WireUser;

/// The scopes the header names, `None` without it; an empty header names none.
fn scopes(header: Option<&str>) -> Option<Vec<String>> {
    header.map(|text| {
        text.split(',')
            .map(str::trim)
            .filter(|scope| !scope.is_empty())
            .map(str::to_owned)
            .collect()
    })
}

#[async_trait]
impl TokenVerifier for GitHubTracker {
    async fn whoami(&self, token: &TrackerToken) -> Result<Verified, VerifyError> {
        let call = Call::read(self.transport.url("/user", &[]));
        let answer = self
            .transport
            .rest(token, call)
            .await
            .map_err(|failure| match failure {
                TrackerError::TokenRefused(RefusedReason::Refused) => VerifyError::Refused,
                other @ (TrackerError::Refused { .. }
                | TrackerError::TokenRefused(_)
                | TrackerError::RateLimited { .. }
                | TrackerError::Transient { .. }
                | TrackerError::TimedOut) => VerifyError::Unreachable(Box::new(other)),
            })?;
        let user: WireUser = decode(&answer.body, "the signed-in user")
            .map_err(|failure| VerifyError::Unreachable(Box::new(failure)))?;
        let login = ExternalLogin::parse(&user.login)
            .map_err(|_| VerifyError::Unreachable(Box::new(unexpected("a login"))))?;
        Ok(Verified {
            login,
            scopes: scopes(answer.oauth_scopes.as_deref()),
        })
    }
}
