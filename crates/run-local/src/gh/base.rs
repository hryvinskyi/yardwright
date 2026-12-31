use serde::Deserialize;
use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;
use yw_run::{ForgeError, PublicationTarget};

use super::GhForge;
use super::transport::Response;

/// Who GitHub names as the committer of a commit it makes and signs itself.
const OWN_COMMITTER: &str = "noreply@github.com";

#[derive(Deserialize)]
struct Object {
    sha: CommitSha,
}

impl GhForge {
    /// The newest commit of the publication's base, unless the published commit holds it already.
    ///
    /// # Errors
    /// A forge error when either commit cannot be read.
    pub fn newer_base(&self, target: &PublicationTarget) -> Result<Option<CommitSha>, ForgeError> {
        let base = self.base_head(target)?.ok_or_else(|| self.no_access(404))?;
        let held = self.contains(&target.repository, &base, target.head.as_str())?;
        Ok((!held).then_some(base))
    }

    /// The commit the branch `target.base` is at; none where there is no such branch any more. Its name alone
    /// can also be a tag's.
    fn base_head(&self, target: &PublicationTarget) -> Result<Option<CommitSha>, ForgeError> {
        #[derive(Deserialize)]
        struct Reference {
            object: Object,
        }
        let endpoint = format!("repos/{}/git/ref/heads/{}", target.repository, target.base);
        let base: Option<(Reference, _)> = self.get_known(self.budget(), &endpoint)?;
        Ok(base.map(|(base, _)| base.object.sha))
    }

    /// Asks GitHub to merge the base into the pull request's branch while that is at the published
    /// commit; whether GitHub takes the request, which it does not where the branch is at another
    /// commit or the two conflict. The merge appears on the branch a moment later.
    ///
    /// # Errors
    /// A forge error when it stays unknown whether GitHub took the request.
    pub fn bring_in_base(
        &self,
        target: &PublicationTarget,
        pull: &PrRef,
    ) -> Result<bool, ForgeError> {
        let endpoint = format!(
            "repos/{}/pulls/{}/update-branch",
            target.repository,
            pull.number()
        );
        let body = serde_json::json!({ "expected_head_sha": target.head.as_str() }).to_string();
        let output = self.answer(self.budget(), "PUT", &endpoint, &[], Some(body.as_bytes()))?;
        let reply = Response::parse(&output.stdout);
        match reply {
            Some(reply) if output.success && reply.status == 202 => Ok(true),
            Some(reply) if (400..500).contains(&reply.status) => Ok(false),
            reply => Err(self.failed(reply.as_ref())),
        }
    }

    /// The commit of the base that `head` brings into the published one, when `head` is a merge of
    /// the two that GitHub made and signed, and the base is still there. GitHub signs what a person
    /// types into its editor the same way, so this says nothing of what the merge holds:
    /// `Trees::is_plain_merge` does.
    ///
    /// # Errors
    /// A forge error when the commit cannot be read.
    pub fn base_merged_by(
        &self,
        target: &PublicationTarget,
        head: &CommitSha,
    ) -> Result<Option<CommitSha>, ForgeError> {
        #[derive(Deserialize)]
        struct Commit {
            parents: Vec<Object>,
            committer: Committer,
            verification: Verification,
        }
        #[derive(Deserialize)]
        struct Committer {
            email: String,
        }
        #[derive(Deserialize)]
        struct Verification {
            verified: bool,
        }
        let endpoint = format!("repos/{}/git/commits/{head}", target.repository);
        let (commit, _): (Commit, _) = self.get(self.budget(), &endpoint)?;
        if !commit.verification.verified || commit.committer.email != OWN_COMMITTER {
            return Ok(None);
        }
        let [own, brought] = commit.parents.as_slice() else {
            return Ok(None);
        };
        if own.sha != target.head {
            return Ok(None);
        }
        let Some(base) = self.base_head(target)? else {
            return Ok(None);
        };
        let is_of_it = self.contains(&target.repository, &brought.sha, base.as_str())?;
        Ok(is_of_it.then(|| brought.sha.clone()))
    }
}
