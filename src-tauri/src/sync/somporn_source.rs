//! The สมพร Order source: fetch one Batch from the feed and turn it into a
//! source-neutral `SyncSnapshot` for the engine. Pure apart from the fetch, so
//! the Cross-check can reuse it read-only.

use crate::somporn::client::{SompornClient, SompornError};
use crate::order_source::OrderSource;
use crate::sheets::parser::{MenuRow, OrderMoney, ParsedOrder, ParsedOrderItem};
use crate::somporn::types::{FeedBatchSnapshot, FeedOrder};
use crate::sync::types::SyncSnapshot;

pub async fn fetch_snapshot(
    client: &dyn SompornClient,
    batch_id: &str,
) -> Result<SyncSnapshot, SompornError> {
    let batch = client.get_batch(batch_id).await?;
    Ok(snapshot_from_batch(&batch))
}

/// The `order.source_tab` a Batch's orders are stored under. The `somporn:`
/// prefix keeps it clear of the Sheet tab for the same week (`Order_47`).
pub fn source_tab_for(batch_name: &str) -> String {
    format!("somporn:{batch_name}")
}

/// Map a fetched Batch onto the engine's snapshot. An order whose money can't
/// be read as whole baht fails alone: it lands in `parse_errors` and
/// `held_rows`, and the rest still sync.
pub fn snapshot_from_batch(fetched: &FeedBatchSnapshot) -> SyncSnapshot {
    let start = &fetched.batch.delivery_start_date;
    let mut orders = Vec::new();
    let mut parse_errors = Vec::new();
    let mut held_rows = Vec::new();
    for o in &fetched.orders {
        match map_order(o, start) {
            Ok(p) => orders.push(p),
            Err(e) => {
                parse_errors.push(format!("Order {} ({}): {}", o.source_row, o.customer_name, e));
                held_rows.push(o.source_row);
            }
        }
    }

    // The feed has no menu table: each distinct item name is both a menu row
    // and an order column, so index N pairs with itself and unknown-menu
    // detection suggests the feed's own price.
    let mut menu: Vec<MenuRow> = Vec::new();
    for it in orders.iter().flat_map(|o| &o.items) {
        if !menu.iter().any(|m| m.menu_name == it.menu_name) {
            menu.push(MenuRow { menu_name: it.menu_name.clone(), price: it.unit_price.unwrap_or(0) });
        }
    }
    let order_columns = menu.iter().map(|m| m.menu_name.clone()).collect();

    SyncSnapshot {
        source: OrderSource::Somporn,
        source_tab: source_tab_for(&fetched.batch.name),
        week_start_date: start.clone(),
        menu,
        order_columns,
        orders,
        parse_errors,
        held_rows,
    }
}

fn map_order(o: &FeedOrder, delivery_start: &str) -> Result<ParsedOrder, String> {
    let items = o
        .items
        .iter()
        .map(|it| {
            if it.qty <= 0 {
                return Err(format!("{}: quantity {} must be at least 1", it.name, it.qty));
            }
            Ok(ParsedOrderItem {
                menu_name: it.name.clone(),
                quantity: it.qty,
                unit_price: Some(whole_baht(&it.unit_price).map_err(|e| format!("{}: {e}", it.name))?),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let discount = whole_baht(&o.discount).map_err(|e| format!("discount: {e}"))?;
    let delivery_fee = match &o.delivery_fee {
        Some(fee) => Some(whole_baht(fee).map_err(|e| format!("delivery fee: {e}"))?),
        None => None,
    };
    let delivery_location = o
        .location
        .as_ref()
        .and_then(|l| non_blank(&l.address).or_else(|| non_blank(&l.url)));
    Ok(ParsedOrder {
        source_row: o.source_row,
        channel: o.channel.clone(),
        customer: o.customer_name.clone(),
        delivery_location,
        notes: o.notes.clone(),
        items,
        date: Some(o.date.clone().unwrap_or_else(|| delivery_start.to_string())),
        // Null fee = Open amount: no fee yet, the QR carries no figure.
        money: Some(OrderMoney { discount, delivery_fee }),
    })
}

fn non_blank(s: &Option<String>) -> Option<String> {
    s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// `"85.00"` / `"85"` → 85. Satang are refused, never rounded: a receipt that
/// disagrees with สมพร by a few satang is still wrong. Negative amounts are
/// refused too: a negative discount would raise the total.
pub fn whole_baht(raw: &str) -> Result<i64, String> {
    let s = raw.trim();
    let (int, frac) = s.split_once('.').unwrap_or((s, ""));
    let digits = |d: &str| d.chars().all(|c| c.is_ascii_digit());
    let int_ok = !int.is_empty() && digits(int);
    if !int_ok || !digits(frac) {
        return Err(format!("'{raw}' is not a money amount"));
    }
    if frac.chars().any(|c| c != '0') {
        return Err(format!("'{raw}' has satang; only whole baht can be synced"));
    }
    int.parse::<i64>().map_err(|_| format!("'{raw}' is not a money amount"))
}

#[cfg(test)]
pub(crate) mod fixtures {
    use crate::somporn::types::*;

    pub fn batch(name: &str, orders: Vec<FeedOrder>) -> FeedBatchSnapshot {
        FeedBatchSnapshot {
            batch: FeedBatch {
                id: format!("id-{name}"),
                name: name.into(),
                delivery_start_date: "2026-11-20".into(),
                delivery_end_date: "2026-11-22".into(),
            },
            orders,
        }
    }

    pub fn item(name: &str, qty: i64, unit_price: &str) -> FeedItem {
        FeedItem { name: name.into(), qty, unit_price: unit_price.into() }
    }

    pub fn order(source_row: i64, customer: &str, items: Vec<FeedItem>) -> FeedOrder {
        FeedOrder {
            source_row,
            date: Some("2026-11-21".into()),
            customer_name: customer.into(),
            channel: Some("line".into()),
            location: Some(FeedLocation {
                address: Some("123 ถนนสุขุมวิท".into()),
                lat: Some("13.7".into()),
                lng: Some("100.5".into()),
                url: Some("https://maps.example/x".into()),
            }),
            notes: Some("ส่งเย็น".into()),
            items,
            discount: "0.00".into(),
            delivery_fee: Some("0.00".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::*;
    use super::*;
    use crate::order_source::OrderSource;

    #[test]
    fn maps_a_feed_order_onto_the_engine_snapshot() {
        let mut o = order(12, "ป้าแดง", vec![item("ขนมปังกล้วย", 2, "85.00"), item("บราวนี่", 1, "60")]);
        o.discount = "10.00".into();
        o.delivery_fee = Some("40.00".into());
        let s = snapshot_from_batch(&batch("2026-W47", vec![o]));

        assert_eq!(s.source, OrderSource::Somporn);
        assert_eq!(s.source_tab, "somporn:2026-W47");
        assert_eq!(s.week_start_date, "2026-11-20");
        assert!(s.parse_errors.is_empty());
        assert!(s.held_rows.is_empty());

        let p = &s.orders[0];
        assert_eq!(p.source_row, 12);
        assert_eq!(p.customer, "ป้าแดง");
        assert_eq!(p.channel.as_deref(), Some("line"));
        assert_eq!(p.delivery_location.as_deref(), Some("123 ถนนสุขุมวิท"));
        assert_eq!(p.notes.as_deref(), Some("ส่งเย็น"));
        assert_eq!(p.date.as_deref(), Some("2026-11-21"));
        assert_eq!(p.money, Some(OrderMoney { discount: 10, delivery_fee: Some(40) }));
        let items: Vec<_> = p.items.iter().map(|i| (i.menu_name.as_str(), i.quantity, i.unit_price)).collect();
        assert_eq!(items, [("ขนมปังกล้วย", 2, Some(85)), ("บราวนี่", 1, Some(60))]);
    }

    #[test]
    fn null_date_channel_and_location_map_as_specified() {
        let mut walk_in = order(1, "Walk-in", vec![item("A", 1, "50.00")]);
        walk_in.date = None;
        walk_in.channel = None;
        walk_in.location = None;
        walk_in.notes = None;
        let mut url_only = order(2, "ลูกค้า", vec![item("A", 1, "50.00")]);
        url_only.location = Some(crate::somporn::types::FeedLocation {
            address: Some("  ".into()),
            lat: Some("13.7".into()),
            lng: Some("100.5".into()),
            url: Some("https://maps.example/pin".into()),
        });
        let s = snapshot_from_batch(&batch("2026-W47", vec![walk_in, url_only]));

        let w = &s.orders[0];
        assert_eq!(w.date.as_deref(), Some("2026-11-20"), "null date → the Batch's delivery start");
        assert_eq!(w.channel, None);
        assert_eq!(w.delivery_location, None);
        assert_eq!(w.notes, None);
        assert_eq!(
            s.orders[1].delivery_location.as_deref(),
            Some("https://maps.example/pin"),
            "a blank address falls back to the url; lat/lng are dropped",
        );
    }

    #[test]
    fn a_null_delivery_fee_is_an_open_amount_with_no_fee() {
        let mut o = order(1, "C", vec![item("A", 1, "50.00")]);
        o.delivery_fee = None;
        let p = &snapshot_from_batch(&batch("2026-W47", vec![o])).orders[0];
        assert_eq!(p.money, Some(OrderMoney { discount: 0, delivery_fee: None }));
        assert!(p.money.unwrap().is_open_amount());
    }

    #[test]
    fn a_satang_amount_fails_only_that_order() {
        let ok = order(1, "Good", vec![item("A", 1, "50.00")]);
        let bad_price = order(2, "BadPrice", vec![item("A", 1, "50.50")]);
        let mut bad_fee = order(3, "BadFee", vec![item("A", 1, "50.00")]);
        bad_fee.delivery_fee = Some("40.25".into());
        let mut bad_discount = order(4, "BadDiscount", vec![item("A", 1, "50.00")]);
        bad_discount.discount = "0.01".into();
        let s = snapshot_from_batch(&batch("2026-W47", vec![ok, bad_price, bad_fee, bad_discount]));

        assert_eq!(s.orders.iter().map(|o| o.source_row).collect::<Vec<_>>(), [1]);
        assert_eq!(s.held_rows, [2, 3, 4]);
        assert_eq!(s.parse_errors.len(), 3);
        assert!(s.parse_errors[0].contains("BadPrice") && s.parse_errors[0].contains("50.50"), "{:?}", s.parse_errors);
        assert!(s.parse_errors[1].contains("40.25"));
        assert!(s.parse_errors[2].contains("0.01"));
    }

    #[test]
    fn money_is_whole_baht_or_an_error() {
        assert_eq!(whole_baht("85.00"), Ok(85));
        assert_eq!(whole_baht("85"), Ok(85));
        assert_eq!(whole_baht("0.00"), Ok(0));
        assert_eq!(whole_baht("1200.0"), Ok(1200));
        assert!(whole_baht("85.50").is_err());
        assert!(whole_baht("85.05").is_err());
        assert!(whole_baht("").is_err());
        assert!(whole_baht("abc").is_err());
        assert!(whole_baht("1,200.00").is_err());
        assert!(whole_baht("-5").is_err());
        assert!(whole_baht("-5.00").is_err());
    }

    #[test]
    fn a_non_positive_quantity_or_negative_amount_fails_only_that_order() {
        let ok = order(1, "Good", vec![item("A", 1, "50.00")]);
        let zero_qty = order(2, "ZeroQty", vec![item("A", 0, "50.00")]);
        let negative_qty = order(3, "NegQty", vec![item("A", -2, "50.00")]);
        let mut negative_discount = order(4, "NegDiscount", vec![item("A", 1, "50.00")]);
        negative_discount.discount = "-20".into();
        let mut negative_fee = order(5, "NegFee", vec![item("A", 1, "50.00")]);
        negative_fee.delivery_fee = Some("-40.00".into());
        let negative_price = order(6, "NegPrice", vec![item("A", 1, "-50.00")]);
        let s = snapshot_from_batch(&batch(
            "2026-W47",
            vec![ok, zero_qty, negative_qty, negative_discount, negative_fee, negative_price],
        ));

        assert_eq!(s.orders.iter().map(|o| o.source_row).collect::<Vec<_>>(), [1]);
        assert_eq!(s.held_rows, [2, 3, 4, 5, 6]);
        assert!(s.parse_errors[0].contains("ZeroQty") && s.parse_errors[0].contains("quantity"), "{:?}", s.parse_errors);
        assert!(s.parse_errors[1].contains("-2"));
        assert!(s.parse_errors[2].contains("-20"));
        assert!(s.parse_errors[3].contains("-40.00"));
        assert!(s.parse_errors[4].contains("-50.00"));
    }

    #[test]
    fn menu_and_order_columns_are_the_distinct_item_names() {
        let a = order(1, "C1", vec![item("A", 1, "50.00"), item("B", 2, "70.00")]);
        let b = order(2, "C2", vec![item("B", 1, "70.00"), item("C", 1, "30.00")]);
        let s = snapshot_from_batch(&batch("2026-W47", vec![a, b]));
        assert_eq!(s.order_columns, ["A", "B", "C"]);
        let menu: Vec<_> = s.menu.iter().map(|m| (m.menu_name.as_str(), m.price)).collect();
        assert_eq!(menu, [("A", 50), ("B", 70), ("C", 30)]);
    }

    #[tokio::test]
    async fn fetches_the_batch_through_the_client() {
        use crate::somporn::client::StubSompornClient;
        let b = batch("2026-W47", vec![order(1, "C", vec![item("A", 1, "50.00")])]);
        let stub = StubSompornClient {
            snapshots: std::collections::HashMap::from([(b.batch.id.clone(), b.clone())]),
            ..Default::default()
        };
        let s = fetch_snapshot(&stub, "id-2026-W47").await.unwrap();
        assert_eq!(s.source_tab, "somporn:2026-W47");
        assert_eq!(fetch_snapshot(&stub, "gone").await.unwrap_err(), SompornError::NotFound);
    }
}
