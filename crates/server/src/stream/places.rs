//! How many streams a member may have open at once.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use yw_domain::ids::{MemberId, ProjectId};

/// How many streams each member holds open. A member with none has no entry, so the map holds one
/// entry per member with an open stream at most.
#[derive(Debug, Default)]
pub struct OpenPerMember {
    counts: Mutex<HashMap<(ProjectId, MemberId), usize>>,
}

/// One member's place among the open streams, given back when it is dropped.
#[derive(Debug)]
pub struct MemberSlot {
    owner: Arc<OpenPerMember>,
    key: (ProjectId, MemberId),
}

impl OpenPerMember {
    /// A place for one more stream of the member, unless they hold `max` already.
    pub fn take(
        self: &Arc<Self>,
        project: ProjectId,
        member: MemberId,
        max: usize,
    ) -> Option<MemberSlot> {
        let key = (project, member);
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = counts.entry(key).or_insert(0);
        if *count >= max {
            if *count == 0 {
                counts.remove(&key);
            }
            return None;
        }
        *count += 1;
        Some(MemberSlot {
            owner: self.clone(),
            key,
        })
    }

    /// How many streams the member holds open.
    pub fn count(&self, project: ProjectId, member: MemberId) -> usize {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(project, member))
            .copied()
            .unwrap_or(0)
    }

    /// How many members hold a stream open.
    pub fn members(&self) -> usize {
        self.counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

impl Drop for MemberSlot {
    fn drop(&mut self) {
        let mut counts = self
            .owner
            .counts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = counts.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                counts.remove(&self.key);
            }
        }
    }
}
