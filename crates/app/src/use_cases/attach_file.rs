//! A member attaching a file to an item, or sending one ahead of the note it will stand on.

use std::sync::Arc;

use yw_domain::ids::{FileId, ItemId, MemberId};
use yw_domain::item::{
    AttachedFile, FileKind, FileName, FilePlace, FileRefused, FileRoom, SendingKey,
};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{NamedFile, Names};
use crate::ports::{Clock, EventNotifier, IdGen, Store};
use crate::records::FollowedBy;
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// The file a member sends, without what it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachFileInput {
    /// The item.
    pub item: ItemId,
    /// What the file is called.
    pub name: FileName,
    /// The key of this sending: the same file sent again under it is the file already stored.
    pub key: SendingKey,
    /// Whether the file waits for a note that is not written yet, and does not stand on the item
    /// itself.
    pub draft: bool,
}

/// The file stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMade {
    /// The file.
    pub file: NamedFile,
    /// Whether it was already stored.
    pub existing: bool,
}

/// Attaches a file to an item for a person, who follows the item from then on; or keeps it as a
/// draft of theirs until they write the note it is for. What the file is, is told from what it
/// holds.
pub struct AttachFile {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    notifier: Arc<dyn EventNotifier>,
    limit: u64,
}

impl AttachFile {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            notifier: deps.notifier.clone(),
            limit: deps.files_limit,
        }
    }

    /// Decides whether the file may be attached before anybody reads what it holds, `size` bytes as
    /// its sender says, if they do. Answers the file when this sending is stored already: then there
    /// is nothing left to read.
    ///
    /// # Errors
    /// As [`AttachFile::execute`].
    pub async fn announce(
        &self,
        actor: &Actor,
        input: &AttachFileInput,
        size: Option<u64>,
    ) -> Result<Option<NamedFile>, AppError> {
        actor.require_person()?;
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        work.require_here().await?;
        match self.stored(&mut work, actor.member, input, size).await? {
            Some(file) => Ok(Some(Names::load(&mut work).await?.file(file)?)),
            None => Ok(None),
        }
    }

    /// Attaches the file.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an item the project
    /// does not have; [`AppError::File`] for an empty file, one that is too large, one there is no
    /// room for, or a key given to another file; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: AttachFileInput,
        content: Vec<u8>,
    ) -> Result<FileMade, AppError> {
        actor.require_person()?;
        let kind = FileKind::of(&content);
        let size = u64::try_from(content.len()).unwrap_or(u64::MAX);
        let project = actor.project;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let names = Names::load(&mut work).await?;
        let stored = self.stored(&mut work, actor.member, &input, Some(size));
        if let Some(file) = stored.await? {
            return Ok(FileMade {
                file: names.file(file)?,
                existing: true,
            });
        }
        let file = AttachedFile {
            id: FileId(self.ids.next()),
            item: input.item,
            place: if input.draft {
                FilePlace::Draft
            } else {
                FilePlace::Item
            },
            name: input.name,
            kind,
            size,
            by: actor.member,
            at: now,
        };
        work.insert_file(project, &file, &input.key, content)
            .await?;
        if let Some(attached) = file.attached() {
            work.record(now, attached).await?;
            work.follow(project, file.item, actor.member, FollowedBy::Deed)
                .await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(FileMade {
            file: names.file(file)?,
            existing: false,
        })
    }

    /// The file this sending stored before; `None` once there is room for it.
    async fn stored(
        &self,
        work: &mut Work,
        member: MemberId,
        input: &AttachFileInput,
        size: Option<u64>,
    ) -> Result<Option<AttachedFile>, AppError> {
        let project = work.project_id();
        existing_item(work, input.item).await?;
        if let Some(file) = work.file_by_key(project, member, &input.key).await? {
            let same = file.item == input.item
                && file.name == input.name
                && input.draft == (file.place != FilePlace::Item)
                && size.is_none_or(|size| size == file.size);
            return if same {
                Ok(Some(file))
            } else {
                Err(FileRefused::KeyTaken.into())
            };
        }
        let beside = if input.draft {
            work.drafts_of(project, input.item, member).await?.len()
        } else {
            let files = work.files_of(project, input.item).await?;
            let own = files.iter().filter(|file| file.place == FilePlace::Item);
            own.count()
        };
        let room = FileRoom {
            beside,
            used: work.files_size(project).await?,
            limit: self.limit,
        };
        // A sender who does not say how much is coming sends one byte at least.
        room.admit(input.draft, size.unwrap_or(1))?;
        Ok(None)
    }
}
