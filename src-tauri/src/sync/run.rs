//! The shape every sync command shares, whatever the Order source: fetch a
//! fresh snapshot, then run the engine's preview or apply over it, failing
//! with the same "Sync preview failed: …" / "Apply sync failed: …" text.
//!
//! A source's fetch error stays its own type `E` (the สมพร feed's is typed for
//! the frontend); an engine failure becomes `E` via `From<String>`.

use crate::sync::engine;
use crate::sync::types::{SyncMappings, SyncOptions, SyncPreview, SyncResult, SyncSnapshot};
use sqlx::SqlitePool;
use std::fmt::Display;
use std::future::Future;

/// Which half of the two-phase sync a failure happened in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Preview,
    Apply,
}

impl Step {
    /// The error text a sync command reports for a failure in this step.
    pub fn failed(self, e: impl Display) -> String {
        match self {
            Step::Preview => format!("Sync preview failed: {e}"),
            Step::Apply => format!("Apply sync failed: {e}"),
        }
    }
}

pub async fn preview<E: From<String>>(
    pool: &SqlitePool,
    fetch: impl Future<Output = Result<SyncSnapshot, E>>,
    opts: SyncOptions,
) -> Result<SyncPreview, E> {
    let snapshot = fetch.await?;
    engine::preview_sync(pool, snapshot, opts)
        .await
        .map_err(|e| E::from(Step::Preview.failed(e)))
}

/// Fetch fresh, as preview does: the engine re-reconciles against it.
pub async fn apply<E: From<String>>(
    pool: &SqlitePool,
    fetch: impl Future<Output = Result<SyncSnapshot, E>>,
    opts: SyncOptions,
    mappings: SyncMappings,
) -> Result<SyncResult, E> {
    let snapshot = fetch.await?;
    engine::apply_sync(pool, snapshot, opts, mappings)
        .await
        .map_err(|e| E::from(Step::Apply.failed(e)))
}
