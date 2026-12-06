//! The Order source enum, shared by the order table (`order.source`) and the
//! install's config (`AppConfig::order_source`) without either depending on
//! the other.

use serde::{Deserialize, Serialize};

/// Where an order came from. Each install syncs from exactly one Order source,
/// but history from the other stays in the table. Also the install's
/// configured source, where สมพร is the default.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Default, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "TEXT", rename_all = "lowercase")]
pub enum OrderSource {
    Sheet,
    #[default]
    Somporn,
}
