//! The Cross-check's only IPC entry point. Lives with the module so deleting
//! `crosscheck/` (plus its `lib.rs` registration) removes it cleanly.

use super::{run, CrossCheckError, CrossCheckReport};
use crate::somporn::client::HttpSompornClient;
use crate::state::AppState;
use tauri::State;

/// Compare a สมพร Batch with the same week's Sheet tab, using the saved Sheet
/// credentials and feed settings. Writes nothing.
#[tauri::command]
pub async fn run_cross_check(
    state: State<'_, AppState>,
    batch_id: String,
) -> Result<CrossCheckReport, CrossCheckError> {
    let cfg = state.config().await;
    if cfg.spreadsheet_id.is_empty() {
        return Err(CrossCheckError::Other(
            "Configure Spreadsheet ID and service account in Settings".into(),
        ));
    }
    let sheets = state
        .ensure_sheets_client(&cfg)
        .await
        .map_err(|e| CrossCheckError::Other(format!("Auth error: {e}")))?;
    let feed = HttpSompornClient::new(&cfg.somporn_feed_url, &cfg.somporn_feed_token);
    run(&state.db, sheets.as_ref(), &cfg.spreadsheet_id, &feed, &batch_id).await
}
