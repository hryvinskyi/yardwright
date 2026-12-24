//! The rows the store keeps of the checkouts that listen for their member, and of what the member
//! asked of them.

use async_trait::async_trait;

use yw_domain::ids::{MemberId, ProjectId, RunOrderId};
use yw_domain::retention::RunOrdersPast;
use yw_domain::run::listener::RunListener;
use yw_domain::run::order::RunOrder;
use yw_domain::session::CheckoutToken;

use super::store::StoreResult;

/// The listening checkouts of the project's members and the orders placed for them.
#[async_trait]
pub trait RunOrderRows: Send {
    /// Every checkout of a member that was heard and is kept, by its token, whether it still
    /// listens or not.
    async fn run_listeners_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunListener>>;
    /// Stores what a checkout said of itself, in place of what was kept of it. One of a missing
    /// member fails the commit.
    async fn save_run_listener(
        &mut self,
        project: ProjectId,
        listener: &RunListener,
    ) -> StoreResult<()>;
    /// Forgets a checkout of a member, if it is kept.
    async fn delete_run_listener(
        &mut self,
        project: ProjectId,
        member: MemberId,
        checkout: &CheckoutToken,
    ) -> StoreResult<()>;
    /// The order of that id, whoever placed it.
    async fn run_order(
        &mut self,
        project: ProjectId,
        id: RunOrderId,
    ) -> StoreResult<Option<RunOrder>>;
    /// Every order of a member that is kept, the one placed first first.
    async fn run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunOrder>>;
    /// Stores the order whole, in place of what was kept under its id. A member has one start of an
    /// item, one stop of a run and one resume of a run: another one is
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate). One that names a missing member,
    /// item or run fails the commit; the key of the run a start begins names none yet.
    async fn save_run_order(&mut self, project: ProjectId, order: &RunOrder) -> StoreResult<()>;
    /// Forgets the order, if it is kept.
    async fn delete_run_order(&mut self, project: ProjectId, id: RunOrderId) -> StoreResult<()>;
    /// Deletes every order and every listener of the project past its date.
    async fn delete_old_run_orders(
        &mut self,
        project: ProjectId,
        past: &RunOrdersPast,
    ) -> StoreResult<()>;
    /// Deletes every order and every listener of a member.
    async fn delete_run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
