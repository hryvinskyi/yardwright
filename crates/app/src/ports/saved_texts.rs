//! The rows the store keeps of the texts members saved for themselves.

use async_trait::async_trait;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::saved_text::{SavedText, TextName};

use super::store::StoreResult;

/// The texts each member of a project keeps to put into what they write, one of a name for each
/// member.
#[async_trait]
pub trait SavedTextRows: Send {
    /// The texts of the member, by name.
    async fn saved_texts(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<SavedText>>;
    /// Keeps a text of the member, in place of the one of that name.
    async fn save_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        text: &SavedText,
    ) -> StoreResult<()>;
    /// Deletes the text of that name of the member, if there is one.
    async fn delete_saved_text(
        &mut self,
        project: ProjectId,
        member: MemberId,
        name: &TextName,
    ) -> StoreResult<()>;
    /// Deletes every text of the member.
    async fn delete_saved_texts_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
