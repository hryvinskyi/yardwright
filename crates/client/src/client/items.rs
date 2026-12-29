//! Work items: finding, creating and changing them, what holds them, and how they relate to each
//! other.

use reqwest::Method;

use yw_domain::ids::{HoldId, ItemId};
use yw_domain::item::{ExternalRef, ItemKey};

use super::{Client, Repeat};
use crate::api::{
    AddDependency, CreatedItem, DependencyChange, Dropped, EditRequest, Edited, History,
    HoldRecorded, HoldRequest, Item, ItemDetail, ItemFilter, Items, ItemsPage, ItemsQuery, Lifted,
    LinkRequest, Linked, ListedItem, MoveRequest, Moved, NewItem, NoteRequest, Noted, PageRequest,
    Published, QaRecorded, QaRequest, ReadyList, ReasonRequest, SearchFound, SearchRequest,
    StageRequest, Staged, UnlinkRequest, Unlinked,
};
use crate::error::ClientError;

impl Client {
    /// `GET /v1/items`: the items every given filter matches, ordered by id.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn items(&self, filter: &ItemFilter) -> Result<Vec<Item>, ClientError> {
        let answer: Items = self
            .send(self.request(Method::GET, "/v1/items").query(filter))
            .await?;
        Ok(answer.items)
    }

    /// `GET /v1/items` page by page: a page of the items every given filter matches, in queue
    /// order.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that does not know what an item is part of, or
    /// that has no labels, when the query asks for either: it answers every item; [`ClientError`].
    pub async fn items_page(&self, query: &ItemsQuery) -> Result<ItemsPage, ClientError> {
        let page: ItemsPage = self
            .send(self.request(Method::GET, "/v1/items").query(query))
            .await?;
        let asked = |listed: &ListedItem| {
            (query.parent.is_none() || listed.parent == query.parent)
                && (query.labels.as_ref()).is_none_or(|labels| labels.matches(&listed.labels))
        };
        if !page.items.iter().all(asked) {
            return Err(self.too_old());
        }
        Ok(page)
    }

    /// The item carrying this reference, if one does.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn find_item(&self, reference: &ExternalRef) -> Result<Option<Item>, ClientError> {
        let filter = ItemFilter {
            external_ref: Some(reference.clone()),
            ..ItemFilter::default()
        };
        Ok(self.items(&filter).await?.into_iter().next())
    }

    /// The local id of the item a key names: a local id as it is, a reference looked up.
    ///
    /// # Errors
    /// A `not_found` [`ClientError::Refused`] when no item carries the reference; [`ClientError`].
    pub async fn resolve(&self, key: &ItemKey) -> Result<ItemId, ClientError> {
        match key {
            ItemKey::Local(id) => Ok(*id),
            ItemKey::External(reference) => match self.find_item(reference).await? {
                Some(item) => Ok(item.id),
                None => Err(ClientError::not_found(format!(
                    "There is no work item {reference}; create it with yw new {reference}."
                ))),
            },
        }
    }

    /// `GET /v1/items/{id}`: an item and its claim.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn item(&self, id: ItemId) -> Result<ItemDetail, ClientError> {
        self.send(self.request(Method::GET, &format!("/v1/items/{id}")))
            .await
    }

    /// `POST /v1/items`: creates an item, or answers the one its reference already names. One without a
    /// reference is created once however often it is sent.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no parent, or no labels, when the item
    /// names one; [`ClientError`].
    pub async fn create_item(&self, item: &NewItem) -> Result<CreatedItem, ClientError> {
        let answer = if item.external_ref.is_some() {
            self.send_repeatable(self.request(Method::POST, "/v1/items").json(item))
                .await
        } else {
            let made = self.make("/v1/items", item).await;
            made.map(CreatedItem::by_this_call)
        };
        self.newer_field(item.parent.is_some() || !item.labels.is_empty(), answer)
    }

    /// `PATCH /v1/items/{id}`: changes the item's fields, for a reason.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no parent, or no labels, when the edit
    /// names one; [`ClientError`].
    pub async fn edit_item(&self, id: ItemId, edit: &EditRequest) -> Result<Edited, ClientError> {
        let answer = self
            .send(
                self.request(Method::PATCH, &format!("/v1/items/{id}"))
                    .json(edit),
            )
            .await;
        let is_newer =
            edit.parent.is_some() || !edit.add_labels.is_empty() || !edit.remove_labels.is_empty();
        self.newer_field(is_newer, answer)
    }

    /// `POST /v1/items/{id}/move`: moves the item in the queue, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn move_item(&self, id: ItemId, to: &MoveRequest) -> Result<Moved, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/move"))
                .json(to),
        )
        .await
    }

    /// `POST /v1/items/{id}/holds`: holds the item, once however often it is sent, or records the
    /// dependency waiting until another item is done means.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn hold(&self, id: ItemId, hold: &HoldRequest) -> Result<HoldRecorded, ClientError> {
        let path = format!("/v1/items/{id}/holds");
        if hold.is_dependency() {
            let request = self.request(Method::POST, &path).json(hold);
            return self.send_repeatable(request).await;
        }
        if hold.key.is_some() {
            let request = self.request(Method::POST, &path).json(hold);
            return self.exchange(request, Repeat::Made).await;
        }
        let made = self.make(&path, hold).await;
        made.map(HoldRecorded::by_this_call)
    }

    /// `DELETE /v1/items/{id}/holds/{hold}`: lifts one of the item's holds, for a reason.
    ///
    /// # Errors
    /// [`ClientError`]; `hold_not_found` for a hold the item does not hold.
    pub async fn lift(
        &self,
        id: ItemId,
        hold: HoldId,
        reason: &ReasonRequest,
    ) -> Result<Lifted, ClientError> {
        self.send(
            self.request(Method::DELETE, &format!("/v1/items/{id}/holds/{hold}"))
                .query(reason),
        )
        .await
    }

    /// `POST /v1/items/{id}/notes`: adds a note to the item, once however often it is sent. One that
    /// comes with a key is answered by the note made under it before.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no files when the note shows some or
    /// has a key; `file_gone` for files that no longer wait for a note; [`ClientError`].
    pub async fn note(&self, id: ItemId, note: &NoteRequest) -> Result<Noted, ClientError> {
        let path = format!("/v1/items/{id}/notes");
        if note.key.is_some() {
            let request = self.request(Method::POST, &path).json(note);
            return self.newer_field(true, self.exchange(request, Repeat::Keyed).await);
        }
        let made: Result<Noted, _> = self.make(&path, note).await;
        let made = made.map(|noted| Noted {
            existing: false,
            ..noted
        });
        self.newer_field(!note.files.is_empty(), made)
    }

    /// `POST /v1/items/{id}/stage`: moves a claimed item's work to another stage, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn set_stage(&self, id: ItemId, stage: &StageRequest) -> Result<Staged, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/stage"))
                .json(stage),
        )
        .await
    }

    /// `POST /v1/items/{id}/qa`: records what a check of the item's work came to.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that records no checks; `qa_not_accepted` for an
    /// open or dropped item; [`ClientError`].
    pub async fn tell_qa(&self, id: ItemId, qa: &QaRequest) -> Result<QaRecorded, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::POST, &format!("/v1/items/{id}/qa"))
                    .json(qa),
            )
            .await;
        self.newer_route(answer)
    }

    /// `POST /v1/items/{id}/drop`: drops an open item, for a reason.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn drop_item(
        &self,
        id: ItemId,
        reason: &ReasonRequest,
    ) -> Result<Dropped, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/items/{id}/drop"))
                .json(reason),
        )
        .await
    }

    /// `POST /v1/items/{id}/publish`: opens the item's issue in the project's tracker.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn publish(&self, id: ItemId) -> Result<Published, ClientError> {
        self.send(self.request(Method::POST, &format!("/v1/items/{id}/publish")))
            .await
    }

    /// `POST /v1/items/{id}/links`: links the item to another.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn link(&self, id: ItemId, link: &LinkRequest) -> Result<Linked, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/links"))
                .json(link),
        )
        .await
    }

    /// `DELETE /v1/items/{id}/links`: takes back how the item relates to another, for a reason.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that takes no link back; `link_stays` for a
    /// `same` link; [`ClientError`].
    pub async fn unlink(&self, id: ItemId, link: &UnlinkRequest) -> Result<Unlinked, ClientError> {
        let answer = self
            .send_repeatable(
                self.request(Method::DELETE, &format!("/v1/items/{id}/links"))
                    .query(link),
            )
            .await;
        self.newer_route(answer)
    }

    /// `GET /v1/items/{id}/history`: a page of the item's history, newest first.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn history(&self, id: ItemId, page: &PageRequest) -> Result<History, ClientError> {
        self.send(
            self.request(Method::GET, &format!("/v1/items/{id}/history"))
                .query(page),
        )
        .await
    }

    /// `GET /v1/search`: the items a phrase finds, best first.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn search(&self, search: &SearchRequest) -> Result<SearchFound, ClientError> {
        self.send(self.request(Method::GET, "/v1/search").query(search))
            .await
    }

    /// `GET /v1/ready`: a page of the caller's ready list and the open items left out of it.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ready(&self, page: &PageRequest) -> Result<ReadyList, ClientError> {
        self.send(self.request(Method::GET, "/v1/ready").query(page))
            .await
    }

    /// `POST /v1/items/{id}/dependencies`: records that the item is blocked by another.
    ///
    /// # Errors
    /// [`ClientError::Conflict`] for an edge that would close a cycle; [`ClientError`].
    pub async fn add_dependency(
        &self,
        id: ItemId,
        blocked_by: ItemId,
    ) -> Result<DependencyChange, ClientError> {
        self.send_repeatable(
            self.request(Method::POST, &format!("/v1/items/{id}/dependencies"))
                .json(&AddDependency { blocked_by }),
        )
        .await
    }

    /// `DELETE /v1/items/{id}/dependencies`: removes that the item is blocked by another.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn remove_dependency(
        &self,
        id: ItemId,
        blocked_by: ItemId,
    ) -> Result<DependencyChange, ClientError> {
        self.send_repeatable(
            self.request(Method::DELETE, &format!("/v1/items/{id}/dependencies"))
                .query(&[("blocked_by", blocked_by.get())]),
        )
        .await
    }
}
