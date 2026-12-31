//! A project, and why one takes no changes any more.

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::ProjectId;
use yw_domain::project::{Ends, ProjectLook, ProjectSlug};

use crate::public_url::PublicUrl;

/// A record found without knowing its project beforehand, together with the project it belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InProject<T> {
    /// The project the record belongs to.
    pub project: ProjectId,
    /// The record.
    pub record: T,
}

/// A project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRecord {
    /// Its id.
    pub id: ProjectId,
    /// The slug people address it by; unique among projects.
    pub slug: ProjectSlug,
    /// How it looks to a reader.
    pub look: ProjectLook,
    /// When it was created.
    pub created_at: OffsetDateTime,
    /// That it moved to another server; `None` while it is served here.
    pub moved: Option<Moved>,
    /// That it is to be deleted; `None` while nobody asked for it.
    pub ends: Option<Ends>,
}

impl ProjectRecord {
    /// A project served here, which nobody gave a look of its own.
    pub fn new(id: ProjectId, slug: ProjectSlug, created_at: OffsetDateTime) -> Self {
        Self {
            id,
            slug,
            look: ProjectLook::default(),
            created_at,
            moved: None,
            ends: None,
        }
    }

    /// Why the project takes no changes; `None` while it takes them. That it moved is told first: a
    /// reader finds the project that goes on there.
    pub fn closed(&self) -> Option<Closed<'_>> {
        let moved = self.moved.as_ref().map(Closed::Moved);
        moved.or_else(|| self.ends.as_ref().map(Closed::Ends))
    }
}

/// Why a project takes no changes. It is still read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed<'a> {
    /// It moved to another server.
    Moved(&'a Moved),
    /// It is to be deleted.
    Ends(&'a Ends),
}

/// Why a project takes no changes, as its members are told it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToldClosed {
    /// It moved to another server.
    Moved(Moved),
    /// It is to be deleted.
    Ends {
        /// When its time runs out.
        at: OffsetDateTime,
        /// The admin who asked for it; `None` for the service's operator.
        by: Option<Handle>,
    },
}

/// That a project moved to another server: what is kept here is the state it left with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// When it was last exported. Each export of a project is marked later than the one before it,
    /// so the time tells whose mark this is.
    pub at: OffsetDateTime,
    /// The address of the server it moved to, when the operator gave it.
    pub to: Option<PublicUrl>,
}

#[cfg(test)]
mod tests {
    use yw_domain::ids::ProjectId;

    use super::*;

    #[test]
    fn a_project_that_moved_and_ends_is_closed_because_it_moved() {
        let slug = ProjectSlug::parse("widgets").unwrap();
        let open = ProjectRecord::new(ProjectId(1), slug, OffsetDateTime::UNIX_EPOCH);
        let ends = Ends::begun(OffsetDateTime::UNIX_EPOCH, None);
        let moved = Moved {
            at: OffsetDateTime::UNIX_EPOCH,
            to: None,
        };
        let ending = ProjectRecord {
            ends: Some(ends),
            ..open.clone()
        };
        let both = ProjectRecord {
            moved: Some(moved.clone()),
            ..ending.clone()
        };
        assert_eq!(open.closed(), None);
        assert_eq!(ending.closed(), Some(Closed::Ends(&ends)));
        assert_eq!(both.closed(), Some(Closed::Moved(&moved)));
    }
}
