//! The listening checkouts and the orders placed for them, of the in-memory store.

use std::collections::BTreeMap;

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, ProjectId, RunOrderId};
use yw_domain::retention::RunOrdersPast;
use yw_domain::run::RunKey;
use yw_domain::run::listener::RunListener;
use yw_domain::run::order::{OrderState, RunOrder, Wanted};
use yw_domain::session::CheckoutToken;

use super::MemoryTx;
use crate::ports::{RunOrderRows, StoreError, StoreResult};

/// Every project's listeners and orders.
#[derive(Debug, Clone, Default)]
pub(super) struct RunOrdersState {
    listeners: BTreeMap<(ProjectId, MemberId, CheckoutToken), RunListener>,
    orders: BTreeMap<(ProjectId, RunOrderId), RunOrder>,
}

impl RunOrdersState {
    /// The member of every listener and of every order.
    pub(super) fn members(&self) -> impl Iterator<Item = (ProjectId, MemberId)> + '_ {
        let listeners = self.listeners.keys().map(|(p, member, _)| (*p, *member));
        listeners.chain(self.orders.iter().map(|((p, _), order)| (*p, order.member)))
    }

    /// Every item a run is asked for.
    pub(super) fn items(&self) -> impl Iterator<Item = (ProjectId, ItemId)> + '_ {
        self.orders
            .iter()
            .filter_map(|((p, _), order)| match &order.wanted {
                Wanted::Start { item, .. } => Some((*p, *item)),
                Wanted::Stop { .. }
                | Wanted::Resume { .. }
                | Wanted::BringInBase { .. }
                | Wanted::Publish { .. }
                | Wanted::Retarget { .. }
                | Wanted::GoOnFrom { .. } => None,
            })
    }

    /// Every run something is asked of.
    pub(super) fn runs(&self) -> impl Iterator<Item = (ProjectId, &RunKey)> + '_ {
        self.orders
            .iter()
            .filter_map(|((p, _), order)| Some((*p, order.wanted.run()?)))
    }
}

/// Whether two orders ask the same of the same item or run.
fn same_target(one: &Wanted, other: &Wanted) -> bool {
    match (one, other) {
        (Wanted::Start { item: one, .. }, Wanted::Start { item: other, .. }) => one == other,
        (Wanted::Stop { run: one }, Wanted::Stop { run: other })
        | (Wanted::Resume { run: one }, Wanted::Resume { run: other })
        | (Wanted::BringInBase { run: one }, Wanted::BringInBase { run: other })
        | (Wanted::Publish { run: one }, Wanted::Publish { run: other })
        | (Wanted::Retarget { run: one, .. }, Wanted::Retarget { run: other, .. })
        | (Wanted::GoOnFrom { run: one, .. }, Wanted::GoOnFrom { run: other, .. }) => one == other,
        (
            Wanted::Start { .. }
            | Wanted::Stop { .. }
            | Wanted::Resume { .. }
            | Wanted::BringInBase { .. }
            | Wanted::Publish { .. }
            | Wanted::Retarget { .. }
            | Wanted::GoOnFrom { .. },
            _,
        ) => false,
    }
}

#[async_trait]
impl RunOrderRows for MemoryTx {
    async fn run_listeners_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunListener>> {
        let listeners = self.work.run_orders.listeners.iter();
        Ok(listeners
            .filter(|((p, m, _), _)| (*p, *m) == (project, member))
            .map(|(_, listener)| listener.clone())
            .collect())
    }

    async fn save_run_listener(
        &mut self,
        project: ProjectId,
        listener: &RunListener,
    ) -> StoreResult<()> {
        let key = (project, listener.member, listener.checkout.clone());
        let listeners = &mut self.work.run_orders.listeners;
        listeners.insert(key, listener.clone());
        Ok(())
    }

    async fn delete_run_listener(
        &mut self,
        project: ProjectId,
        member: MemberId,
        checkout: &CheckoutToken,
    ) -> StoreResult<()> {
        let key = (project, member, checkout.clone());
        self.work.run_orders.listeners.remove(&key);
        Ok(())
    }

    async fn run_order(
        &mut self,
        project: ProjectId,
        id: RunOrderId,
    ) -> StoreResult<Option<RunOrder>> {
        Ok(self.work.run_orders.orders.get(&(project, id)).cloned())
    }

    async fn run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<RunOrder>> {
        let orders = self.work.run_orders.orders.iter();
        let mut found: Vec<RunOrder> = orders
            .filter(|((p, _), order)| *p == project && order.member == member)
            .map(|(_, order)| order.clone())
            .collect();
        found.sort_by_key(|order| (order.placed_at, order.id));
        Ok(found)
    }

    async fn save_run_order(&mut self, project: ProjectId, order: &RunOrder) -> StoreResult<()> {
        let orders = &mut self.work.run_orders.orders;
        let twin = orders.iter().any(|((p, id), kept)| {
            *p == project
                && *id != order.id
                && kept.member == order.member
                && same_target(&kept.wanted, &order.wanted)
        });
        if twin {
            return Err(StoreError::Duplicate);
        }
        orders.insert((project, order.id), order.clone());
        Ok(())
    }

    async fn delete_run_order(&mut self, project: ProjectId, id: RunOrderId) -> StoreResult<()> {
        self.work.run_orders.orders.remove(&(project, id));
        Ok(())
    }

    async fn delete_old_run_orders(
        &mut self,
        project: ProjectId,
        past: &RunOrdersPast,
    ) -> StoreResult<()> {
        let RunOrdersState { listeners, orders } = &mut self.work.run_orders;
        listeners.retain(|(p, _, _), listener| *p != project || listener.seen_at >= past.heard);
        orders.retain(|(p, _), order| {
            let kept = match &order.state {
                OrderState::Waiting => order.placed_at >= past.placed,
                OrderState::Taken { at, .. } => *at >= past.taken,
                OrderState::Refused { at, .. } => *at >= past.refused,
            };
            *p != project || kept
        });
        Ok(())
    }

    async fn delete_run_orders_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let RunOrdersState { listeners, orders } = &mut self.work.run_orders;
        listeners.retain(|(p, m, _), _| (*p, *m) != (project, member));
        orders.retain(|(p, _), order| (*p, order.member) != (project, member));
        Ok(())
    }
}
