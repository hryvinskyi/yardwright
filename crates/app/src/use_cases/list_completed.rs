//! The completed items: those completed since a moment, and those whose last check waits for a person.

use std::collections::BTreeMap;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ref_scheme::RefSchemeRegistry;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::named::{ItemName, NamedItem, Names};
use crate::ports::{Store, StoreError};
use crate::records::CompletionRecord;
use crate::work::Work;

/// The most completions [`ListCompleted::execute`] answers.
pub const MAX_COMPLETED: usize = 200;

/// An item completed, with the handle of the member whose claim completed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedItem {
    /// The item, with its creator's handle.
    pub item: NamedItem,
    /// The handle of the member who completed it.
    pub member: Handle,
    /// When.
    pub at: OffsetDateTime,
    /// The tracker's page for the item, when its reference has one.
    pub link: Option<String>,
}

/// Lists the completed items of the caller's project, newest first: those completed at or after a
/// moment, at most [`MAX_COMPLETED`] of them, or every one whose last check waits for a person. Items
/// and handles are read in the same transaction as the log.
pub struct ListCompleted {
    store: Arc<dyn Store>,
    ref_schemes: Arc<RefSchemeRegistry>,
}

impl ListCompleted {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            ref_schemes: deps.ref_schemes.clone(),
        }
    }

    /// The items completed since `since`, the newest [`MAX_COMPLETED`] of them.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails, or when the log names an item or a member the
    /// project does not have.
    pub async fn execute(
        &self,
        actor: &Actor,
        since: OffsetDateTime,
    ) -> Result<Vec<CompletedItem>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let completions = work
            .completions_since(actor.project, since, MAX_COMPLETED)
            .await?;
        self.named(&mut work, completions).await
    }

    /// The items completed at any time whose last check left something that a person has yet to
    /// decide, newest first. All of them, as each waits until somebody decides.
    ///
    /// # Errors
    /// As [`execute`](Self::execute).
    pub async fn left_to_a_person(&self, actor: &Actor) -> Result<Vec<CompletedItem>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let completions = work.completions_left_to_a_person(actor.project).await?;
        self.named(&mut work, completions).await
    }

    /// The completions with their items and the handles they name, in their order.
    async fn named(
        &self,
        work: &mut Work,
        completions: Vec<CompletionRecord>,
    ) -> Result<Vec<CompletedItem>, AppError> {
        let project = work.project_id();
        let names = Names::load(work).await?;
        let ids = completions.iter().map(|done| done.item).collect();
        let items: BTreeMap<_, _> = (work.items_of(project, &ids).await?)
            .into_iter()
            .map(|item| (item.id, item))
            .collect();
        completions
            .into_iter()
            .map(|completion| {
                let item = items
                    .get(&completion.item)
                    .ok_or_else(|| StoreError::Corrupt {
                        what: format!(
                            "a completion of item {} that does not exist",
                            completion.item
                        ),
                    })?;
                Ok(CompletedItem {
                    item: names.item(item.clone())?,
                    member: names.handle(completion.member)?,
                    at: completion.at,
                    link: ItemName::of(item, &self.ref_schemes).link,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use time::Duration;

    use super::*;
    use crate::use_cases::testing::{Env, Person, START};
    use crate::use_cases::{ClaimItem, ClaimItemInput, Complete};

    async fn complete(env: &Env, who: &Person, reference: &str) -> yw_domain::ids::ItemId {
        let item = env.item(reference).await;
        ClaimItem::new(&env.deps)
            .execute(
                &who.actor,
                ClaimItemInput {
                    branches: Default::default(),
                    wide: None,
                    item,
                    session: who.session,
                    areas: Vec::new(),
                    kind: None,
                },
            )
            .await
            .unwrap();
        Complete::new(&env.deps)
            .execute(&who.actor, item)
            .await
            .unwrap();
        item
    }

    #[tokio::test]
    async fn completions_since_a_moment_come_newest_first_with_their_names() {
        let env = Env::new().await;
        let early = complete(&env, &env.alice, "gh:acme/widgets#1").await;
        env.advance(Duration::hours(2));
        let first = complete(&env, &env.bob, "gh:acme/widgets#2").await;
        env.advance(Duration::minutes(5));
        let second = complete(&env, &env.alice, "gh:acme/widgets#3").await;
        let list = ListCompleted::new(&env.deps);
        let since = START + Duration::hours(1);
        let found = list.execute(&env.bob.actor, since).await.unwrap();
        let seen: Vec<_> = found
            .iter()
            .map(|done| (done.item.item.id, done.member.as_str(), done.at))
            .collect();
        assert_eq!(
            seen,
            [
                (second, "alice", START + Duration::minutes(125)),
                (first, "bob", START + Duration::hours(2)),
            ]
        );
        assert_eq!(found[0].item.created_by.as_str(), "alice");
        assert_eq!(
            found[0].link.as_deref(),
            Some("https://github.com/acme/widgets/issues/3"),
            "a completion links to its tracker's page"
        );
        let all = list.execute(&env.bob.actor, START).await.unwrap();
        assert_eq!(all.last().map(|done| done.item.item.id), Some(early));
        assert!(
            list.execute(&env.bob.actor, START + Duration::days(1))
                .await
                .unwrap()
                .is_empty()
        );
    }
}
