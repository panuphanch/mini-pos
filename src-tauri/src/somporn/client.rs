use super::types::{BatchList, FeedBatch, FeedBatchSnapshot};
use async_trait::async_trait;
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::time::Duration;

/// Why a feed call failed, typed so the UI can say what to fix. Serialized to
/// the frontend as `{ "kind": "unauthorized" }`, `{ "kind": "server", "status": 503 }`, …
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SompornError {
    /// No feed URL set.
    #[error("สมพร feed URL is not set")]
    NotConfigured,
    /// 401: missing or wrong feed token.
    #[error("สมพร rejected the feed token (401)")]
    Unauthorized,
    /// 404: wrong URL, or the Batch is gone / belongs to another Baker.
    #[error("สมพร feed not found (404)")]
    NotFound,
    /// Couldn't reach สมพร at all (DNS, refused, timeout, bad URL).
    #[error("สมพร is unreachable: {message}")]
    Network { message: String },
    /// 5xx from สมพร.
    #[error("สมพร server error ({status})")]
    Server { status: u16 },
    /// Any other status, or a body that doesn't match the feed contract.
    #[error("unexpected response from สมพร: {message}")]
    BadResponse { message: String },
}

/// The สมพร feed, behind a trait so sync code and tests can use a stub
/// (mirrors `sheets::client::SheetsClient`). The client is bound to one feed
/// URL + token at construction.
#[async_trait]
pub trait SompornClient: Send + Sync {
    /// `GET /batches`: every Batch (Weekly Menu), newest first.
    async fn list_batches(&self) -> Result<Vec<FeedBatch>, SompornError>;
    /// `GET /batches/:id`: one Batch with a full snapshot of its orders.
    async fn get_batch(&self, batch_id: &str) -> Result<FeedBatchSnapshot, SompornError>;
}

pub struct HttpSompornClient {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl HttpSompornClient {
    /// `feed_url` is the feed root (`https://…/api/feed`). A bare origin
    /// (`https://…`) gets `/api/feed` appended; a trailing slash is ignored.
    pub fn new(feed_url: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { base: normalize_feed_url(feed_url), token: token.trim().to_string(), http }
    }

    async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, SompornError> {
        if self.base.is_empty() {
            return Err(SompornError::NotConfigured);
        }
        let url = format!("{}{}", self.base, path);
        let res = self
            .http
            .get(&url)
            .bearer_auth(&self.token)
            .send()
            .await
            .map_err(|e| SompornError::Network { message: e.to_string() })?;
        let status = res.status().as_u16();
        match status {
            200..=299 => {}
            401 => return Err(SompornError::Unauthorized),
            404 => return Err(SompornError::NotFound),
            500..=599 => return Err(SompornError::Server { status }),
            _ => {
                let body = res.text().await.unwrap_or_default();
                return Err(SompornError::BadResponse { message: format!("HTTP {status}: {body}") });
            }
        }
        let body = res
            .text()
            .await
            .map_err(|e| SompornError::Network { message: e.to_string() })?;
        serde_json::from_str(&body).map_err(|e| SompornError::BadResponse { message: e.to_string() })
    }
}

fn normalize_feed_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.ends_with("/api/feed") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/api/feed")
    }
}

#[async_trait]
impl SompornClient for HttpSompornClient {
    async fn list_batches(&self) -> Result<Vec<FeedBatch>, SompornError> {
        let list: BatchList = self.get_json("/batches").await?;
        Ok(list.batches)
    }

    async fn get_batch(&self, batch_id: &str) -> Result<FeedBatchSnapshot, SompornError> {
        self.get_json(&format!("/batches/{}", urlencoding::encode(batch_id))).await
    }
}

/// Stub for tests: canned batches and snapshots. A missing snapshot is a 404,
/// like the real feed; set `list_error` to make `list_batches` fail.
#[cfg(test)]
#[derive(Default)]
pub struct StubSompornClient {
    pub batches: Vec<FeedBatch>,
    pub snapshots: std::collections::HashMap<String, FeedBatchSnapshot>,
    pub list_error: Option<SompornError>,
}

#[cfg(test)]
#[async_trait]
impl SompornClient for StubSompornClient {
    async fn list_batches(&self) -> Result<Vec<FeedBatch>, SompornError> {
        match &self.list_error {
            Some(e) => Err(e.clone()),
            None => Ok(self.batches.clone()),
        }
    }
    async fn get_batch(&self, batch_id: &str) -> Result<FeedBatchSnapshot, SompornError> {
        self.snapshots.get(batch_id).cloned().ok_or(SompornError::NotFound)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    /// One-shot HTTP server: answers a single request with `status` + `body`
    /// and hands back the raw request head it received.
    async fn serve_once(status: u16, body: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 8192];
            let mut head = Vec::new();
            loop {
                let n = sock.read(&mut buf).await.unwrap();
                head.extend_from_slice(&buf[..n]);
                if n == 0 || head.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            let resp = format!(
                "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(resp.as_bytes()).await.unwrap();
            sock.shutdown().await.ok();
            String::from_utf8_lossy(&head).to_string()
        });
        (format!("http://{addr}"), handle)
    }

    const BATCHES: &str = r#"{"batches":[{"id":"b1","name":"2026-W48","deliveryStartDate":"2026-11-27","deliveryEndDate":"2026-11-29"}]}"#;
    const SNAPSHOT: &str = r#"{"id":"b1","name":"2026-W48","deliveryStartDate":"2026-11-27","deliveryEndDate":"2026-11-29","orders":[]}"#;

    #[tokio::test]
    async fn list_batches_sends_bearer_token_to_batches_endpoint() {
        let (origin, server) = serve_once(200, BATCHES).await;
        let client = HttpSompornClient::new(&format!("{origin}/api/feed"), "tok-123");
        let batches = client.list_batches().await.unwrap();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].name, "2026-W48");

        let req = server.await.unwrap().to_lowercase();
        assert!(req.starts_with("get /api/feed/batches http/1.1"), "{req}");
        assert!(req.contains("authorization: bearer tok-123"), "{req}");
    }

    #[tokio::test]
    async fn get_batch_hits_the_batch_endpoint() {
        let (origin, server) = serve_once(200, SNAPSHOT).await;
        let client = HttpSompornClient::new(&format!("{origin}/api/feed/"), "t");
        let snap = client.get_batch("b1").await.unwrap();
        assert_eq!(snap.batch.id, "b1");
        assert!(snap.orders.is_empty());
        let req = server.await.unwrap().to_lowercase();
        assert!(req.starts_with("get /api/feed/batches/b1 http/1.1"), "{req}");
    }

    #[tokio::test]
    async fn bare_origin_gets_the_feed_path_appended() {
        let (origin, server) = serve_once(200, BATCHES).await;
        let client = HttpSompornClient::new(&format!("{origin}/"), "t");
        client.list_batches().await.unwrap();
        let req = server.await.unwrap().to_lowercase();
        assert!(req.starts_with("get /api/feed/batches http/1.1"), "{req}");
    }

    #[tokio::test]
    async fn status_401_is_unauthorized() {
        let (origin, _s) = serve_once(401, r#"{"error":"Unauthorized"}"#).await;
        let err = HttpSompornClient::new(&origin, "bad").list_batches().await.unwrap_err();
        assert_eq!(err, SompornError::Unauthorized);
    }

    #[tokio::test]
    async fn status_404_is_not_found() {
        let (origin, _s) = serve_once(404, r#"{"error":"Batch not found"}"#).await;
        let err = HttpSompornClient::new(&origin, "t").get_batch("gone").await.unwrap_err();
        assert_eq!(err, SompornError::NotFound);
    }

    #[tokio::test]
    async fn status_5xx_is_server_error() {
        let (origin, _s) = serve_once(503, "").await;
        let err = HttpSompornClient::new(&origin, "t").list_batches().await.unwrap_err();
        assert_eq!(err, SompornError::Server { status: 503 });
    }

    #[tokio::test]
    async fn malformed_body_is_bad_response() {
        let (origin, _s) = serve_once(200, r#"{"nope":true}"#).await;
        let err = HttpSompornClient::new(&origin, "t").list_batches().await.unwrap_err();
        assert!(matches!(err, SompornError::BadResponse { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn refused_connection_is_network_error() {
        // Bind then drop to get a port nothing listens on.
        let port = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        let err = HttpSompornClient::new(&format!("http://127.0.0.1:{port}"), "t")
            .list_batches()
            .await
            .unwrap_err();
        assert!(matches!(err, SompornError::Network { .. }), "{err:?}");
    }

    #[tokio::test]
    async fn empty_url_is_not_configured() {
        let err = HttpSompornClient::new("  ", "t").list_batches().await.unwrap_err();
        assert_eq!(err, SompornError::NotConfigured);
    }
}
