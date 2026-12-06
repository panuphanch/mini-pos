use crate::somporn::client::{HttpSompornClient, SompornClient, SompornError};
use crate::somporn::types::FeedBatch;
use crate::state::AppState;
use crate::sync::types::{SyncMappings, SyncOptions, SyncPreview, SyncResult};
use crate::sync::{engine, somporn_source};
use sqlx::SqlitePool;
use tauri::State;

/// Check the feed URL + token *as typed* in Settings (not the saved config),
/// mirroring `test_sheets_connection`. On failure the frontend receives the
/// tagged `SompornError` (`{ kind: "unauthorized" }`, …), not a string.
#[tauri::command]
pub async fn test_somporn_connection(
    feed_url: String,
    token: String,
) -> Result<Vec<FeedBatch>, SompornError> {
    check_connection(&HttpSompornClient::new(&feed_url, &token)).await
}

/// A connection works when the list-Batches call succeeds.
async fn check_connection(client: &dyn SompornClient) -> Result<Vec<FeedBatch>, SompornError> {
    client.list_batches().await
}

/// Why a สมพร sync call failed. A feed failure reaches the frontend as the
/// tagged `SompornError` (`{ kind: "unauthorized" }`, …) so the Sync page can
/// say what to fix; anything after the fetch (reconcile, apply) is plain text.
#[derive(Debug, serde::Serialize)]
#[serde(untagged)]
pub enum SompornSyncError {
    Feed(SompornError),
    Sync(String),
}

impl From<SompornError> for SompornSyncError {
    fn from(e: SompornError) -> Self {
        Self::Feed(e)
    }
}

/// The client for the saved feed URL + token.
async fn saved_client(state: &AppState) -> HttpSompornClient {
    let cfg = state.config().await;
    HttpSompornClient::new(&cfg.somporn_feed_url, &cfg.somporn_feed_token)
}

/// The Batch picker's list, from the saved feed settings. Newest first.
#[tauri::command]
pub async fn list_somporn_batches(state: State<'_, AppState>) -> Result<Vec<FeedBatch>, SompornError> {
    saved_client(&state).await.list_batches().await
}

#[tauri::command]
pub async fn preview_somporn_sync(
    state: State<'_, AppState>,
    batch_id: String,
) -> Result<SyncPreview, SompornSyncError> {
    preview_batch(&state.db, &saved_client(&state).await, &batch_id).await
}

#[tauri::command]
pub async fn apply_somporn_sync(
    state: State<'_, AppState>,
    batch_id: String,
    mappings: SyncMappings,
) -> Result<SyncResult, SompornSyncError> {
    apply_batch(&state.db, &saved_client(&state).await, &batch_id, mappings).await
}

async fn preview_batch(
    pool: &SqlitePool,
    client: &dyn SompornClient,
    batch_id: &str,
) -> Result<SyncPreview, SompornSyncError> {
    let snapshot = somporn_source::fetch_snapshot(client, batch_id).await?;
    engine::preview_sync(pool, snapshot, SyncOptions::somporn())
        .await
        .map_err(|e| SompornSyncError::Sync(format!("Sync preview failed: {e}")))
}

async fn apply_batch(
    pool: &SqlitePool,
    client: &dyn SompornClient,
    batch_id: &str,
    mappings: SyncMappings,
) -> Result<SyncResult, SompornSyncError> {
    // Fetch fresh, as Sheet apply does: the engine re-reconciles against it.
    let snapshot = somporn_source::fetch_snapshot(client, batch_id).await?;
    engine::apply_sync(pool, snapshot, SyncOptions::somporn(), mappings)
        .await
        .map_err(|e| SompornSyncError::Sync(format!("Apply sync failed: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::somporn::client::StubSompornClient;

    fn batch(id: &str, name: &str) -> FeedBatch {
        FeedBatch {
            id: id.into(),
            name: name.into(),
            delivery_start_date: "2026-11-27".into(),
            delivery_end_date: "2026-11-29".into(),
        }
    }

    #[tokio::test]
    async fn connection_check_returns_the_batches() {
        let stub = StubSompornClient { batches: vec![batch("b2", "2026-W48"), batch("b1", "2026-W47")], ..Default::default() };
        let got = check_connection(&stub).await.unwrap();
        assert_eq!(got.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["2026-W48", "2026-W47"]);
    }

    #[tokio::test]
    async fn connection_check_passes_typed_errors_through() {
        let stub = StubSompornClient { list_error: Some(SompornError::Unauthorized), ..Default::default() };
        assert_eq!(check_connection(&stub).await.unwrap_err(), SompornError::Unauthorized);
    }

    #[test]
    fn errors_serialize_with_a_kind_tag_for_the_frontend() {
        let j = |e: SompornError| serde_json::to_value(e).unwrap();
        assert_eq!(j(SompornError::Unauthorized), serde_json::json!({ "kind": "unauthorized" }));
        assert_eq!(j(SompornError::NotFound), serde_json::json!({ "kind": "notFound" }));
        assert_eq!(j(SompornError::NotConfigured), serde_json::json!({ "kind": "notConfigured" }));
        assert_eq!(j(SompornError::Server { status: 502 }), serde_json::json!({ "kind": "server", "status": 502 }));
        assert_eq!(
            j(SompornError::Network { message: "refused".into() }),
            serde_json::json!({ "kind": "network", "message": "refused" })
        );
        assert_eq!(
            j(SompornError::BadResponse { message: "x".into() }),
            serde_json::json!({ "kind": "badResponse", "message": "x" })
        );
    }

    fn stub_with(b: crate::somporn::types::FeedBatchSnapshot) -> StubSompornClient {
        StubSompornClient {
            snapshots: std::collections::HashMap::from([(b.batch.id.clone(), b)]),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn previews_then_applies_a_batch_from_the_feed() {
        use crate::sync::somporn_source::fixtures::*;
        use crate::sync::types::{CustomerMappingChoice, MenuMappingChoice, SyncMappings};
        let pool = crate::db::pool::init_memory_pool().await.unwrap();
        let stub = stub_with(batch("2026-W47", vec![order(1, "C1", vec![item("A", 2, "50.00")])]));

        let p = preview_batch(&pool, &stub, "id-2026-W47").await.unwrap();
        assert_eq!(p.tab, "somporn:2026-W47");
        assert!(p.drifted_menus.is_empty());

        let mappings = SyncMappings {
            menu: vec![("A".into(), MenuMappingChoice::Create { name_th: "A".into(), name_en: None, selling_price: 50 })],
            customer: vec![("C1".into(), CustomerMappingChoice::Create { name: "C1".into() })],
        };
        let res = apply_batch(&pool, &stub, "id-2026-W47", mappings).await.unwrap();
        assert_eq!((res.tab.as_str(), res.rows_added), ("somporn:2026-W47", 1));
    }

    #[tokio::test]
    async fn a_feed_failure_reaches_the_frontend_typed() {
        let pool = crate::db::pool::init_memory_pool().await.unwrap();
        let err = preview_batch(&pool, &StubSompornClient::default(), "gone").await.unwrap_err();
        assert_eq!(serde_json::to_value(err).unwrap(), serde_json::json!({ "kind": "notFound" }));
    }

    #[tokio::test]
    async fn an_engine_failure_reaches_the_frontend_as_text() {
        use crate::sync::somporn_source::fixtures::*;
        use crate::sync::types::SyncMappings;
        let pool = crate::db::pool::init_memory_pool().await.unwrap();
        let stub = stub_with(batch("2026-W47", vec![order(1, "C1", vec![item("A", 1, "50.00")])]));
        // Nothing mapped: apply refuses the unknown menu.
        let err = apply_batch(&pool, &stub, "id-2026-W47", SyncMappings { menu: vec![], customer: vec![] })
            .await.unwrap_err();
        let json = serde_json::to_value(err).unwrap();
        assert!(json.as_str().is_some_and(|s| s.contains("unresolved")), "{json}");
    }

    #[test]
    fn batches_serialize_camel_case_for_the_frontend() {
        assert_eq!(
            serde_json::to_value(batch("b1", "2026-W47")).unwrap(),
            serde_json::json!({
                "id": "b1", "name": "2026-W47",
                "deliveryStartDate": "2026-11-27", "deliveryEndDate": "2026-11-29"
            })
        );
    }
}
