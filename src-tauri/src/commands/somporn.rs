use crate::somporn::client::{HttpSompornClient, SompornClient, SompornError};
use crate::somporn::types::FeedBatch;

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
