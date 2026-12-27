//! How many files travel at once. What a file holds is kept in memory while it is on its way in or
//! out, so the service lets a bounded number through, and of one member fewer still; the others wait
//! a little and are then refused.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;

use yw_app::Actor;
use yw_domain::ids::{MemberId, ProjectId};

/// How many files may travel in one direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lanes {
    /// How many at once.
    pub all: usize,
    /// How many of them one member may have.
    pub per_member: usize,
}

/// How files travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileTrafficOptions {
    /// Files on their way in.
    pub uploads: Lanes,
    /// Files on their way out.
    pub downloads: Lanes,
    /// How long a file waits for its turn before it is refused.
    pub patience: Duration,
    /// How long one file may be on its way.
    pub timeout: Duration,
}

impl Default for FileTrafficOptions {
    fn default() -> Self {
        Self {
            uploads: Lanes {
                all: 4,
                per_member: 2,
            },
            downloads: Lanes {
                all: 16,
                per_member: 4,
            },
            patience: Duration::from_secs(10),
            timeout: Duration::from_secs(120),
        }
    }
}

/// The files on their way, in and out.
#[derive(Debug)]
pub struct FileTraffic {
    /// Those on their way in.
    pub uploads: Places,
    /// Those on their way out.
    pub downloads: Places,
    /// How long one may be on its way.
    pub timeout: Duration,
}

impl FileTraffic {
    /// No file on its way yet.
    pub fn new(options: FileTrafficOptions) -> Self {
        Self {
            uploads: Places::new(options.uploads, options.patience),
            downloads: Places::new(options.downloads, options.patience),
            timeout: options.timeout,
        }
    }
}

/// The places of one direction.
#[derive(Debug)]
pub struct Places {
    all: Arc<Semaphore>,
    per_member: usize,
    patience: Duration,
    members: Mutex<HashMap<(ProjectId, MemberId), Arc<Semaphore>>>,
}

/// A file's place, given back when it is dropped.
#[derive(Debug)]
pub struct Place {
    _own: OwnedSemaphorePermit,
    _all: OwnedSemaphorePermit,
}

impl Places {
    fn new(lanes: Lanes, patience: Duration) -> Self {
        Self {
            all: Arc::new(Semaphore::new(lanes.all)),
            per_member: lanes.per_member,
            patience,
            members: Mutex::default(),
        }
    }

    /// A place for one file of the member, waited for; `None` when none came free in time. A member
    /// waits for a place of their own first, so nobody's waiting files keep the others out.
    pub async fn take(&self, actor: &Actor) -> Option<Place> {
        let own = self.of_member((actor.project, actor.member));
        let both = async {
            let own = own.acquire_owned().await.ok()?;
            let all = self.all.clone().acquire_owned().await.ok()?;
            Some(Place {
                _own: own,
                _all: all,
            })
        };
        timeout(self.patience, both).await.ok().flatten()
    }

    /// The member's own places. Those of members with no file on its way are forgotten.
    fn of_member(&self, key: (ProjectId, MemberId)) -> Arc<Semaphore> {
        let mut members = self.members.lock().unwrap_or_else(PoisonError::into_inner);
        members.retain(|_, places| Arc::strong_count(places) > 1);
        let places = members
            .entry(key)
            .or_insert_with(|| Arc::new(Semaphore::new(self.per_member)));
        places.clone()
    }
}

#[cfg(test)]
mod tests {
    use yw_app::token::TokenHash;
    use yw_domain::member::Role;

    use super::*;

    fn member(id: u64) -> Actor {
        Actor {
            member: MemberId(id),
            project: ProjectId(1),
            role: Role::Member,
            token: TokenHash::new(format!("hash:{id}")),
        }
    }

    const LANES: Lanes = Lanes {
        all: 3,
        per_member: 2,
    };

    #[tokio::test]
    async fn a_member_has_a_few_of_the_places_and_everybody_together_no_more_than_there_are() {
        let places = Places::new(LANES, Duration::ZERO);
        let (alice, bob, carol) = (member(1), member(2), member(3));
        let _first = places.take(&alice).await.unwrap();
        let second = places.take(&alice).await.unwrap();
        assert!(places.take(&alice).await.is_none(), "two of her own travel");
        let _third = places.take(&bob).await.unwrap();
        assert!(places.take(&carol).await.is_none(), "every place is taken");
        drop(second);
        assert!(places.take(&carol).await.is_some());
    }

    #[tokio::test]
    async fn a_place_given_back_goes_to_who_waits_for_it() {
        let places = Places::new(LANES, Duration::from_secs(60));
        let alice = member(1);
        let first = places.take(&alice).await.unwrap();
        let _second = places.take(&alice).await.unwrap();
        let (waited, ()) = tokio::join!(places.take(&alice), async {
            tokio::task::yield_now().await;
            drop(first);
        });
        assert!(waited.is_some());
    }
}
