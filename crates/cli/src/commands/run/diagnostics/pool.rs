//! The worktree pool of a checkout, as the files on this disk show it.

use std::fs::{File, TryLockError};

use serde::Serialize;
use time::OffsetDateTime;
use yw_client::checkout::Checkout;
use yw_client::git_dirs::GitDirs;
use yw_client::locations::Locations;
use yw_client::worktree_pool::{read_settings, settings_file};

use crate::commands::worktree::pool::Pool;

/// How the pool of a checkout stands by the files that this machine keeps of it.
#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum PoolLocal {
    Absent,
    Invalid,
    Unprepared,
    Exhausted,
    Stale,
    Ready,
}

/// How the pool stands at `now`. The heartbeats of its worktrees are read and not refreshed.
pub(super) fn observe_pool(
    dirs: Option<&GitDirs>,
    checkout: Option<&Checkout>,
    locations: Option<&Locations>,
    now: OffsetDateTime,
) -> PoolLocal {
    let Some(dirs) = dirs else {
        return PoolLocal::Absent;
    };
    let Some(main) = dirs.main_work_tree() else {
        return if settings_file(dirs).exists() {
            PoolLocal::Invalid
        } else {
            PoolLocal::Absent
        };
    };
    match read_settings(dirs, &main) {
        Ok(Some(_)) => {}
        Ok(None) => return PoolLocal::Absent,
        Err(_) => return PoolLocal::Invalid,
    }
    let Some((checkout, locations)) = checkout.zip(locations) else {
        return PoolLocal::Invalid;
    };
    let Ok(Some((pool, _))) = Pool::find(checkout, locations.state_dir()) else {
        return PoolLocal::Invalid;
    };
    let states = pool.names().into_iter().map(|name| {
        let files = pool.files();
        let lock = pool
            .state()
            .file(&format!("worktree-{}-{name}.lock", pool.id()));
        let locked = match File::open(lock) {
            Ok(file) => matches!(
                file.try_lock_shared(),
                Err(TryLockError::WouldBlock | TryLockError::Error(_))
            ),
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        };
        if locked || pool.in_use(&name, now) {
            return PoolLocal::Exhausted;
        }
        let free = files.free_since(&name);
        let old_beat = files
            .beat_at(&name)
            .is_some_and(|at| free.is_none_or(|free| at > free));
        if old_beat
            || files
                .hold(&name)
                .is_some_and(|hold| free.is_none_or(|free| hold.taken_at > free))
        {
            return PoolLocal::Stale;
        }
        if pool.is_prepared(&name) && files.broken(&name).is_none() {
            PoolLocal::Ready
        } else {
            PoolLocal::Unprepared
        }
    });
    pool_readiness(states)
}

fn pool_readiness(states: impl Iterator<Item = PoolLocal>) -> PoolLocal {
    let states: Vec<PoolLocal> = states.collect();
    [PoolLocal::Ready, PoolLocal::Stale, PoolLocal::Unprepared]
        .into_iter()
        .find(|state| states.contains(state))
        .unwrap_or(PoolLocal::Exhausted)
}
