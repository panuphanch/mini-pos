//! The Google Sheet Order source: fetch a weekly tab and parse it into a
//! source-neutral `SyncSnapshot` for the engine.

use crate::sheets::client::{SheetsClient, ValueRange};
use crate::sheets::parser::parse_tab;
use crate::sheets::week::parse_tab_week_start;
use crate::sync::types::SyncSnapshot;
use anyhow::{anyhow, Result};
use chrono::Datelike;

pub async fn fetch_snapshot(
    sheets: &dyn SheetsClient,
    spreadsheet_id: &str,
    tab: &str,
) -> Result<SyncSnapshot> {
    let range = format!("{}!A1:Z200", tab);
    let vr = sheets.get_values(spreadsheet_id, &range).await?;
    snapshot_from_values(tab, &vr)
}

pub fn snapshot_from_values(tab: &str, vr: &ValueRange) -> Result<SyncSnapshot> {
    let parsed = parse_tab(vr).map_err(|e| anyhow!(e.to_string()))?;
    let week_start_date = parse_tab_week_start(tab, chrono::Utc::now().year())
        .map(|d| d.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| chrono::Utc::now().date_naive().format("%Y-%m-%d").to_string());
    Ok(SyncSnapshot {
        source: crate::order_source::OrderSource::Sheet,
        source_tab: tab.to_string(),
        week_start_date,
        menu: parsed.menu,
        order_columns: parsed.order_columns,
        orders: parsed.orders,
        parse_errors: parsed.parse_errors,
        held_rows: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheets::client::FakeSheetsClient;
    use crate::order_source::OrderSource;
    use std::collections::HashMap;

    #[tokio::test]
    async fn fetches_the_tab_and_keys_the_snapshot_by_tab_and_week() {
        let vr = ValueRange {
            values: vec![
                vec!["Menu", "", "Total", "Left", "Price"],
                vec!["A", "", "10", "5", "100"],
                vec![""],
                vec!["ช่องทาง", "ลูกค้า", "A", "สถานที่ส่ง", "Note"],
                vec!["Page", "Cust1", "2", "Home", ""],
            ].into_iter().map(|r| r.into_iter().map(String::from).collect()).collect(),
        };
        let fake = FakeSheetsClient {
            tabs: vec!["Order_30".into()],
            values: HashMap::from([("Order_30!A1:Z200".to_string(), vr)]),
        };

        let s = fetch_snapshot(&fake, "ss", "Order_30").await.unwrap();

        assert_eq!(s.source_tab, "Order_30");
        assert_eq!(s.source, OrderSource::Sheet);
        assert!(s.orders.iter().all(|o| o.date.is_none() && o.discount.is_none()
            && o.delivery_fee.is_none() && o.open_amount.is_none()
            && o.items.iter().all(|i| i.unit_price.is_none())));
        let week = chrono::NaiveDate::parse_from_str(&s.week_start_date, "%Y-%m-%d").unwrap();
        assert_eq!(week.iso_week().week(), 30);
        assert_eq!(week.weekday(), chrono::Weekday::Mon);
        assert_eq!(s.order_columns, vec!["A".to_string()]);
        assert_eq!(s.menu[0].price, 100);
        assert_eq!(s.orders.len(), 1);
        assert_eq!(s.orders[0].customer, "Cust1");
    }
}
