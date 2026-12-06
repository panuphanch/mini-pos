//! Wire types for the two feed endpoints. Money stays a decimal string here
//! ("85.00"); turning it into whole baht (and rejecting satang) is the sync
//! adapter's job, so a bad value fails that order rather than the whole fetch.
use serde::{Deserialize, Serialize};

/// One Weekly Menu. `name` is the ISO week of its delivery start
/// (`2026-W47`); dates are `YYYY-MM-DD`. Serialized back to the frontend in
/// the same camelCase shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedBatch {
    pub id: String,
    pub name: String,
    pub delivery_start_date: String,
    pub delivery_end_date: String,
}

/// `GET /api/feed/batches` body. Newest first.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct BatchList {
    pub batches: Vec<FeedBatch>,
}

/// `GET /api/feed/batches/:id` body: the Batch's own fields, flattened, plus
/// a full snapshot of its non-cancelled confirmed Orders.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeedBatchSnapshot {
    #[serde(flatten)]
    pub batch: FeedBatch,
    pub orders: Vec<FeedOrder>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeedOrder {
    /// สมพร's Order number; unique within the Batch.
    pub source_row: i64,
    /// `YYYY-MM-DD`; null → fall back to the Batch's delivery start date.
    pub date: Option<String>,
    pub customer_name: String,
    /// The source Conversation's channel; null for walk-in / phone Orders.
    pub channel: Option<String>,
    pub location: Option<FeedLocation>,
    pub notes: Option<String>,
    pub items: Vec<FeedItem>,
    /// Decimal string, deposit already folded in.
    pub discount: String,
    /// Decimal string; `None` (JSON null) means Open amount.
    pub delivery_fee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeedLocation {
    pub address: Option<String>,
    pub lat: Option<String>,
    pub lng: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FeedItem {
    pub name: String,
    pub qty: i64,
    /// Decimal string, e.g. "85.00".
    pub unit_price: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_batches_response_deserializes() {
        let raw = r#"{ "batches": [
            { "id": "clx1", "name": "2026-W48", "deliveryStartDate": "2026-11-27", "deliveryEndDate": "2026-11-29" },
            { "id": "clx0", "name": "2026-W47", "deliveryStartDate": "2026-11-20", "deliveryEndDate": "2026-11-22" }
        ] }"#;
        let res: BatchList = serde_json::from_str(raw).unwrap();
        assert_eq!(res.batches.len(), 2);
        assert_eq!(
            res.batches[0],
            FeedBatch {
                id: "clx1".into(),
                name: "2026-W48".into(),
                delivery_start_date: "2026-11-27".into(),
                delivery_end_date: "2026-11-29".into(),
            }
        );
    }

    #[test]
    fn batch_snapshot_deserializes_flattened_batch_and_orders() {
        let raw = r#"{
            "id": "clx1", "name": "2026-W48",
            "deliveryStartDate": "2026-11-27", "deliveryEndDate": "2026-11-29",
            "orders": [
                {
                    "source_row": 12, "date": "2026-11-28", "customer_name": "ป้าแดง",
                    "channel": "line",
                    "location": { "address": "123 ถนนสุขุมวิท", "lat": "13.7", "lng": "100.5", "url": null },
                    "notes": "ส่งเย็น",
                    "items": [ { "name": "ขนมปังกล้วย", "qty": 2, "unit_price": "85.00" } ],
                    "discount": "10.00",
                    "delivery_fee": null
                },
                {
                    "source_row": 13, "date": null, "customer_name": "Walk-in",
                    "channel": null, "location": null, "notes": null,
                    "items": [], "discount": "0.00", "delivery_fee": "0.00"
                }
            ]
        }"#;
        let snap: FeedBatchSnapshot = serde_json::from_str(raw).unwrap();
        assert_eq!(snap.batch.id, "clx1");
        assert_eq!(snap.batch.delivery_start_date, "2026-11-27");
        assert_eq!(snap.orders.len(), 2);

        let o = &snap.orders[0];
        assert_eq!(o.source_row, 12);
        assert_eq!(o.date.as_deref(), Some("2026-11-28"));
        assert_eq!(o.customer_name, "ป้าแดง");
        assert_eq!(o.channel.as_deref(), Some("line"));
        let loc = o.location.as_ref().unwrap();
        assert_eq!(loc.address.as_deref(), Some("123 ถนนสุขุมวิท"));
        assert_eq!(loc.lat.as_deref(), Some("13.7"));
        assert_eq!(loc.url, None);
        assert_eq!(o.notes.as_deref(), Some("ส่งเย็น"));
        assert_eq!(
            o.items,
            vec![FeedItem { name: "ขนมปังกล้วย".into(), qty: 2, unit_price: "85.00".into() }]
        );
        assert_eq!(o.discount, "10.00");
        assert_eq!(o.delivery_fee, None, "null fee = Open amount");

        let w = &snap.orders[1];
        assert_eq!(w.date, None);
        assert_eq!(w.channel, None);
        assert_eq!(w.location, None);
        assert_eq!(w.notes, None);
        assert_eq!(w.delivery_fee.as_deref(), Some("0.00"));
    }
}
