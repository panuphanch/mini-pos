//! Transitional Cross-check: compare one สมพร Batch with the Sheet tab for the
//! same ISO week. Read-only and self-contained; delete this module (and its
//! command + panel) once the Owner is off the Sheet.

pub mod command;

use crate::db::{customers, orders::OrderRow, products};
use crate::sheets::client::SheetsClient;
use crate::sheets::week;
use crate::sheets::parser::{OrderMoney, ParsedOrder};
use crate::somporn::client::{SompornClient, SompornError};
use crate::sync::{sheet_source, somporn_source};
use serde::Serialize;
use sqlx::SqlitePool;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CrossCheckReport {
    pub batch_name: String,
    /// The Sheet tab this Batch's week maps to, e.g. `Order_47`.
    pub expected_tab: String,
    /// False when the spreadsheet has no `expected_tab`; everything else is empty.
    pub tab_found: bool,
    pub paired: Vec<PairedOrder>,
    pub sheet_only: Vec<CrossOrder>,
    pub somporn_only: Vec<CrossOrder>,
    /// Names with no alias yet, sorted. Reported only: the Cross-check never
    /// creates an alias. Map them through an ordinary sync.
    pub unknown_customers: Vec<UnknownAlias>,
    pub unknown_menus: Vec<UnknownAlias>,
    /// Rows either side couldn't read, prefixed with the side.
    pub parse_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnknownAlias {
    pub alias: String,
    pub side: Side,
}

/// Which side a name was seen on.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Sheet,
    Somporn,
    Both,
}

impl Side {
    fn and(self, other: Side) -> Side {
        if self == other { self } else { Side::Both }
    }
}

/// One order as one side holds it, with names resolved for display: the
/// customer's / product's name when the alias is known, the raw text if not.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CrossOrder {
    pub source_row: i64,
    pub customer: String,
    /// `YYYY-MM-DD`; `None` on the Sheet, whose tab carries no per-order date.
    pub date: Option<String>,
    pub items: Vec<CrossItem>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CrossItem {
    pub name: String,
    pub qty: i64,
}

/// A Sheet order and a สมพร order judged to be the same order.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairedOrder {
    pub customer: String,
    /// The สมพร order's date (the Sheet has none).
    pub date: Option<String>,
    pub sheet_row: i64,
    pub somporn_row: i64,
    /// Items whose total quantity differs, by name. Empty when they agree.
    pub item_diffs: Vec<ItemDiff>,
    /// The Sheet tab holds no money; the Sheet side's discount and fee are
    /// those of the row as already synced into mini-pos. False when the row
    /// was never synced, and then money is not compared.
    pub sheet_money_known: bool,
    pub discount_diff: Option<MoneyDiff>,
    pub delivery_fee_diff: Option<MoneyDiff>,
}

/// Whole baht on each side. For the delivery fee, `None` = Open amount.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MoneyDiff {
    pub sheet: Option<i64>,
    pub somporn: Option<i64>,
}

/// An item whose quantity differs between the sides; 0 = absent on that side.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ItemDiff {
    pub name: String,
    pub sheet_qty: i64,
    pub somporn_qty: i64,
}

/// An order with its pairing key: the resolved customer and the date.
struct Keyed {
    customer_key: String,
    /// Quantity per resolved item (product id, or the raw name if unknown),
    /// summed over duplicate lines.
    qty_by_item: BTreeMap<String, (String, i64)>,
    /// `None` when the side doesn't know it (an unsynced Sheet row).
    money: Option<OrderMoney>,
    order: CrossOrder,
}

impl Keyed {
    /// How far apart two orders' items are: total quantity that differs.
    fn distance(&self, other: &Keyed) -> i64 {
        self.item_diffs(other).iter().map(|d| (d.sheet_qty - d.somporn_qty).abs()).sum()
    }

    /// Items whose quantity differs, `self` as the Sheet side, sorted by name.
    fn item_diffs(&self, other: &Keyed) -> Vec<ItemDiff> {
        let qty = |k: &Keyed, key: &str| k.qty_by_item.get(key).map_or(0, |(_, q)| *q);
        let keys: std::collections::BTreeSet<&String> =
            self.qty_by_item.keys().chain(other.qty_by_item.keys()).collect();
        let mut diffs: Vec<ItemDiff> = keys
            .into_iter()
            .filter(|key| qty(self, key) != qty(other, key))
            .map(|key| ItemDiff {
                name: self.qty_by_item.get(key).or(other.qty_by_item.get(key)).unwrap().0.clone(),
                sheet_qty: qty(self, key),
                somporn_qty: qty(other, key),
            })
            .collect();
        diffs.sort_by(|a, b| a.name.cmp(&b.name));
        diffs
    }
}

/// Why a Cross-check failed. Feed failures stay typed (`{ kind: … }`) so the
/// panel can reuse the สมพร error text; anything else is plain text.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum CrossCheckError {
    Feed(SompornError),
    Other(String),
}

impl From<SompornError> for CrossCheckError {
    fn from(e: SompornError) -> Self { Self::Feed(e) }
}

pub async fn run(
    pool: &SqlitePool,
    sheets: &dyn SheetsClient,
    spreadsheet_id: &str,
    somporn: &dyn SompornClient,
    batch_id: &str,
) -> Result<CrossCheckReport, CrossCheckError> {
    let fetched = somporn.get_batch(batch_id).await?;
    let batch = &fetched.batch;
    let week = iso_week_of(&batch.delivery_start_date)?;
    let tabs = sheets.list_tabs(spreadsheet_id).await.map_err(other("Sheets API error"))?;
    // Match on the week number as Sheet sync reads it, so "Order_05" counts.
    let found_tab = tabs.into_iter().find(|t| week::parse_tab_week(t) == Some(week));
    let expected_tab = found_tab.clone().unwrap_or_else(|| week::tab_name_for_week(week));
    let mut report = CrossCheckReport {
        batch_name: batch.name.clone(),
        expected_tab: expected_tab.clone(),
        tab_found: false,
        paired: Vec::new(),
        sheet_only: Vec::new(),
        somporn_only: Vec::new(),
        unknown_customers: Vec::new(),
        unknown_menus: Vec::new(),
        parse_errors: Vec::new(),
    };
    if found_tab.is_none() {
        return Ok(report);
    }
    report.tab_found = true;

    let sheet_snap = sheet_source::fetch_snapshot(sheets, spreadsheet_id, &expected_tab)
        .await
        .map_err(other("Sheet tab could not be read"))?;
    let feed_snap = somporn_source::snapshot_from_batch(&fetched);

    let mut names = Resolver::new(pool);
    let mut sheet = names.resolve_all(&sheet_snap.orders, Side::Sheet).await?;
    let feed = names.resolve_all(&feed_snap.orders, Side::Somporn).await?;
    report.unknown_customers = names.unknown(&names.unknown_customers);
    report.unknown_menus = names.unknown(&names.unknown_menus);
    report.parse_errors = sheet_snap.parse_errors.iter().map(|e| format!("Sheet: {e}"))
        .chain(feed_snap.parse_errors.iter().map(|e| format!("สมพร: {e}")))
        .collect();
    for k in &mut sheet {
        k.money = synced_sheet_money(pool, &expected_tab, k.order.source_row).await?;
    }

    let (pairs, sheet_left, feed_left) = pair(&sheet, &feed);
    for (i, j) in pairs {
        let (s, f) = (&sheet[i], &feed[j]);
        let (discount_diff, delivery_fee_diff) = match (s.money, f.money) {
            (Some(sm), Some(fm)) => (
                (sm.discount != fm.discount)
                    .then(|| MoneyDiff { sheet: Some(sm.discount), somporn: Some(fm.discount) }),
                (sm.delivery_fee != fm.delivery_fee)
                    .then(|| MoneyDiff { sheet: sm.delivery_fee, somporn: fm.delivery_fee }),
            ),
            _ => (None, None),
        };
        report.paired.push(PairedOrder {
            customer: f.order.customer.clone(),
            date: f.order.date.clone().or_else(|| s.order.date.clone()),
            sheet_row: s.order.source_row,
            somporn_row: f.order.source_row,
            item_diffs: s.item_diffs(f),
            sheet_money_known: s.money.is_some(),
            discount_diff,
            delivery_fee_diff,
        });
    }
    report.sheet_only = sheet_left.into_iter().map(|i| sheet[i].order.clone()).collect();
    report.somporn_only = feed_left.into_iter().map(|j| feed[j].order.clone()).collect();
    Ok(report)
}

/// The discount and fee of a Sheet row as synced into mini-pos (a merged
/// donor's money lives on its master, so it counts as unknown). Read-only.
async fn synced_sheet_money(pool: &SqlitePool, tab: &str, source_row: i64) -> Result<Option<OrderMoney>, CrossCheckError> {
    let row: Option<OrderRow> = sqlx::query_as(
        r#"SELECT * FROM "order" WHERE source_tab = ? AND source_row = ? AND deleted_at IS NULL"#,
    )
    .bind(tab)
    .bind(source_row)
    .fetch_optional(pool)
    .await
    .map_err(other("Order lookup failed"))?;
    Ok(row.map(|o| OrderMoney {
        discount: o.discount,
        delivery_fee: if o.open_amount() { None } else { Some(o.delivery_fee) },
    }))
}

fn other<E: std::fmt::Display>(context: &'static str) -> impl Fn(E) -> CrossCheckError {
    move |e| CrossCheckError::Other(format!("{context}: {e}"))
}

/// The pairing rule. Orders pair only within one resolved customer. A Sheet
/// order pairs first with a สมพร order on the same date; then, since the Sheet
/// tab carries no per-order date, an undated order pairs with the customer's
/// unpaired order whose items are closest (ties: the earlier one in feed
/// order). Sheet rows are taken top to bottom. Two dated orders on different
/// dates never pair.
///
/// Returns (pairs as (sheet index, สมพร index), unpaired Sheet, unpaired สมพร).
fn pair(sheet: &[Keyed], feed: &[Keyed]) -> (Vec<(usize, usize)>, Vec<usize>, Vec<usize>) {
    let mut sheet_used = vec![false; sheet.len()];
    let mut feed_used = vec![false; feed.len()];
    let mut pairs = Vec::new();
    let same_date = |a: &Keyed, b: &Keyed| a.order.date.is_some() && a.order.date == b.order.date;
    let either_undated = |a: &Keyed, b: &Keyed| a.order.date.is_none() || b.order.date.is_none();
    for matches in [&same_date as &dyn Fn(&Keyed, &Keyed) -> bool, &either_undated] {
        for (i, s) in sheet.iter().enumerate() {
            if sheet_used[i] { continue; }
            let hit = feed
                .iter()
                .enumerate()
                .filter(|(j, f)| !feed_used[*j] && f.customer_key == s.customer_key && matches(s, f))
                .min_by_key(|(j, f)| (s.distance(f), *j))
                .map(|(j, _)| j);
            if let Some(j) = hit {
                sheet_used[i] = true;
                feed_used[j] = true;
                pairs.push((i, j));
            }
        }
    }
    pairs.sort();
    let left = |used: &[bool]| used.iter().enumerate().filter(|(_, u)| !**u).map(|(i, _)| i).collect();
    (pairs, left(&sheet_used), left(&feed_used))
}

/// Resolves names through the alias tables, strictly read-only (lookups
/// only), caching each answer for the run.
struct Resolver<'a> {
    pool: &'a SqlitePool,
    customers: HashMap<String, Option<customers::Customer>>,
    products: HashMap<String, Option<products::Product>>,
    unknown_customers: BTreeMap<String, Side>,
    unknown_menus: BTreeMap<String, Side>,
}

impl<'a> Resolver<'a> {
    fn new(pool: &'a SqlitePool) -> Self {
        Self {
            pool,
            customers: HashMap::new(),
            products: HashMap::new(),
            unknown_customers: BTreeMap::new(),
            unknown_menus: BTreeMap::new(),
        }
    }

    fn unknown(&self, seen: &BTreeMap<String, Side>) -> Vec<UnknownAlias> {
        seen.iter().map(|(alias, side)| UnknownAlias { alias: alias.clone(), side: *side }).collect()
    }

    fn note(seen: &mut BTreeMap<String, Side>, alias: &str, side: Side) {
        let merged = seen.get(alias).map_or(side, |s| s.and(side));
        seen.insert(alias.to_string(), merged);
    }

    async fn customer(&mut self, alias: &str) -> Result<Option<customers::Customer>, CrossCheckError> {
        if !self.customers.contains_key(alias) {
            let c = customers::find_by_alias(self.pool, alias).await.map_err(other("Customer lookup failed"))?;
            self.customers.insert(alias.to_string(), c);
        }
        Ok(self.customers[alias].clone())
    }

    async fn product(&mut self, alias: &str) -> Result<Option<products::Product>, CrossCheckError> {
        if !self.products.contains_key(alias) {
            let p = products::find_by_alias(self.pool, alias).await.map_err(other("Menu lookup failed"))?;
            self.products.insert(alias.to_string(), p);
        }
        Ok(self.products[alias].clone())
    }

    async fn resolve_all(&mut self, orders: &[ParsedOrder], side: Side) -> Result<Vec<Keyed>, CrossCheckError> {
        let mut out = Vec::new();
        for o in orders {
            let (customer_key, customer) = match self.customer(&o.customer).await? {
                Some(c) => (format!("id:{}", c.id), c.name),
                None => {
                    Self::note(&mut self.unknown_customers, &o.customer, side);
                    (format!("alias:{}", o.customer), o.customer.clone())
                }
            };
            let mut items = Vec::new();
            let mut qty_by_item: BTreeMap<String, (String, i64)> = BTreeMap::new();
            for it in &o.items {
                let (key, name) = match self.product(&it.menu_name).await? {
                    Some(p) => (format!("id:{}", p.id), p.name_th),
                    None => {
                        Self::note(&mut self.unknown_menus, &it.menu_name, side);
                        (format!("alias:{}", it.menu_name), it.menu_name.clone())
                    }
                };
                qty_by_item.entry(key).or_insert_with(|| (name.clone(), 0)).1 += it.quantity;
                items.push(CrossItem { name, qty: it.quantity });
            }
            out.push(Keyed {
                customer_key,
                qty_by_item,
                money: o.money,
                order: CrossOrder { source_row: o.source_row, customer, date: o.date.clone(), items },
            });
        }
        Ok(out)
    }
}

/// The ISO week of the Batch's delivery start: the week its Sheet tab holds.
fn iso_week_of(delivery_start: &str) -> Result<u32, CrossCheckError> {
    use chrono::Datelike;
    let d = chrono::NaiveDate::parse_from_str(delivery_start, "%Y-%m-%d").map_err(|_| {
        CrossCheckError::Other(format!("Batch delivery start '{delivery_start}' is not a date"))
    })?;
    Ok(d.iso_week().week())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::pool::init_memory_pool;
    use crate::sheets::client::{FakeSheetsClient, ValueRange};
    use crate::somporn::client::StubSompornClient;
    use crate::somporn::types::FeedBatchSnapshot;
    use crate::sync::somporn_source::fixtures::*;
    use std::collections::HashMap;

    fn stub(b: FeedBatchSnapshot) -> StubSompornClient {
        StubSompornClient { snapshots: HashMap::from([(b.batch.id.clone(), b)]), ..Default::default() }
    }

    /// A Week-47 tab: menu A ฿50 / B ฿70, order rows start at sheet row 6.
    fn sheet47(orders: Vec<Vec<&str>>) -> FakeSheetsClient {
        let mut rows = vec![
            vec!["Menu", "", "Total", "Left", "Price"],
            vec!["A", "", "10", "5", "50"],
            vec!["B", "", "10", "5", "70"],
            vec![""],
            vec!["ช่องทาง", "ลูกค้า", "A", "B", "สถานที่ส่ง", "Note"],
        ];
        rows.extend(orders);
        let vr = ValueRange {
            values: rows.into_iter().map(|r| r.into_iter().map(String::from).collect()).collect(),
        };
        FakeSheetsClient {
            tabs: vec!["Order_46".into(), "Order_47".into()],
            values: HashMap::from([("Order_47!A1:Z200".to_string(), vr)]),
        }
    }

    async fn customer_with_aliases(pool: &SqlitePool, name: &str, aliases: &[&str]) {
        let c = crate::db::customers::create(pool, name).await.unwrap();
        for a in aliases {
            crate::db::customers::upsert_alias(pool, a, &c.id).await.unwrap();
        }
    }

    async fn product_with_aliases(pool: &SqlitePool, name: &str, price: i64, aliases: &[&str]) {
        let p = crate::db::products::create(pool, name, None, price).await.unwrap();
        for a in aliases {
            crate::db::products::upsert_alias(pool, a, &p.id).await.unwrap();
        }
    }

    fn rows(orders: &[CrossOrder]) -> Vec<i64> {
        orders.iter().map(|o| o.source_row).collect()
    }

    #[tokio::test]
    async fn pairs_by_resolved_customer_and_lists_one_sided_orders_on_both_sides() {
        let pool = init_memory_pool().await.unwrap();
        // Same customer, spelled differently on each side.
        customer_with_aliases(&pool, "ป้าแดง", &["ป้าแดง", "Aunt Daeng"]).await;
        customer_with_aliases(&pool, "Sheet Only", &["Sheet Only"]).await;
        customer_with_aliases(&pool, "Feed Only", &["Feed Only"]).await;
        product_with_aliases(&pool, "A", 50, &["A"]).await;
        let sheets = sheet47(vec![
            vec!["Line", "ป้าแดง", "1", "", "", ""],     // row 6
            vec!["Line", "Sheet Only", "1", "", "", ""], // row 7
        ]);
        let b = batch("2026-W47", vec![
            order(11, "Aunt Daeng", vec![item("A", 1, "50.00")]),
            order(12, "Feed Only", vec![item("A", 1, "50.00")]),
        ]);

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        assert!(r.tab_found);
        let pairs: Vec<_> = r.paired.iter().map(|p| (p.customer.as_str(), p.sheet_row, p.somporn_row)).collect();
        assert_eq!(pairs, [("ป้าแดง", 6, 11)]);
        assert_eq!(rows(&r.sheet_only), [7]);
        assert_eq!(rows(&r.somporn_only), [12]);
        assert_eq!(r.somporn_only[0].customer, "Feed Only");
        assert_eq!(r.somporn_only[0].date.as_deref(), Some("2026-11-21"));
    }

    #[tokio::test]
    async fn a_customers_extra_order_on_one_side_is_one_sided_not_dropped() {
        let pool = init_memory_pool().await.unwrap();
        customer_with_aliases(&pool, "ป้าแดง", &["ป้าแดง"]).await;
        let sheets = sheet47(vec![
            vec!["Line", "ป้าแดง", "1", "", "", ""], // row 6
            vec!["Line", "ป้าแดง", "", "2", "", ""], // row 7
            vec!["Line", "ป้าแดง", "3", "", "", ""], // row 8
        ]);
        let mut sat = order(21, "ป้าแดง", vec![item("A", 1, "50.00")]);
        sat.date = Some("2026-11-21".into());
        let mut sun = order(22, "ป้าแดง", vec![item("B", 2, "70.00")]);
        sun.date = Some("2026-11-22".into());

        let r = run(&pool, &sheets, "ss", &stub(batch("2026-W47", vec![sat, sun])), "id-2026-W47").await.unwrap();

        let pairs: Vec<_> = r.paired.iter().map(|p| (p.sheet_row, p.somporn_row, p.date.as_deref())).collect();
        assert_eq!(pairs, [(6, 21, Some("2026-11-21")), (7, 22, Some("2026-11-22"))]);
        assert_eq!(rows(&r.sheet_only), [8]);
        assert!(r.somporn_only.is_empty());
    }

    #[tokio::test]
    async fn an_undated_sheet_order_pairs_with_the_customers_closest_matching_order() {
        let pool = init_memory_pool().await.unwrap();
        customer_with_aliases(&pool, "ป้าแดง", &["ป้าแดง"]).await;
        product_with_aliases(&pool, "A", 50, &["A"]).await;
        product_with_aliases(&pool, "B", 70, &["B"]).await;
        let sheets = sheet47(vec![
            vec!["Line", "ป้าแดง", "", "2", "", ""], // row 6: B×2
            vec!["Line", "ป้าแดง", "1", "", "", ""], // row 7: A×1
        ]);
        let a = order(21, "ป้าแดง", vec![item("A", 1, "50.00")]);
        let b = order(22, "ป้าแดง", vec![item("B", 2, "70.00")]);

        let r = run(&pool, &sheets, "ss", &stub(batch("2026-W47", vec![a, b])), "id-2026-W47").await.unwrap();

        let pairs: Vec<_> = r.paired.iter().map(|p| (p.sheet_row, p.somporn_row)).collect();
        assert_eq!(pairs, [(6, 22), (7, 21)]);
    }

    #[tokio::test]
    async fn lists_item_by_qty_differences_for_a_paired_order() {
        let pool = init_memory_pool().await.unwrap();
        customer_with_aliases(&pool, "ป้าแดง", &["ป้าแดง"]).await;
        // The Sheet header "A" and the feed's "Banana bread" are one product.
        product_with_aliases(&pool, "ขนมปังกล้วย", 50, &["A", "Banana bread"]).await;
        product_with_aliases(&pool, "บราวนี่", 70, &["B", "Brownie"]).await;
        let sheets = sheet47(vec![vec!["Line", "ป้าแดง", "1", "2", "", ""]]);
        let o = order(21, "ป้าแดง", vec![
            item("Banana bread", 1, "50.00"),
            item("Banana bread", 1, "50.00"), // duplicate lines sum: 2
            item("Cookie", 3, "20.00"),       // unknown alias, only on สมพร
        ]);

        let r = run(&pool, &sheets, "ss", &stub(batch("2026-W47", vec![o])), "id-2026-W47").await.unwrap();

        assert_eq!(r.paired.len(), 1);
        let diffs: Vec<_> = r.paired[0].item_diffs.iter()
            .map(|d| (d.name.as_str(), d.sheet_qty, d.somporn_qty)).collect();
        assert_eq!(diffs, [("Cookie", 0, 3), ("ขนมปังกล้วย", 1, 2), ("บราวนี่", 2, 0)]);
    }

    #[tokio::test]
    async fn a_paired_order_with_the_same_items_has_no_item_differences() {
        let pool = init_memory_pool().await.unwrap();
        customer_with_aliases(&pool, "ป้าแดง", &["ป้าแดง"]).await;
        product_with_aliases(&pool, "ขนมปังกล้วย", 50, &["A", "Banana bread"]).await;
        let sheets = sheet47(vec![vec!["Line", "ป้าแดง", "2", "", "", ""]]);
        let o = order(21, "ป้าแดง", vec![item("Banana bread", 2, "50.00")]);

        let r = run(&pool, &sheets, "ss", &stub(batch("2026-W47", vec![o])), "id-2026-W47").await.unwrap();

        assert!(r.paired[0].item_diffs.is_empty());
    }

    /// ป้าแดง with A and B known, and a Week-47 tab with her one order (row 6).
    async fn one_order_week(pool: &SqlitePool) -> FakeSheetsClient {
        customer_with_aliases(pool, "ป้าแดง", &["ป้าแดง"]).await;
        product_with_aliases(pool, "A", 50, &["A"]).await;
        product_with_aliases(pool, "B", 70, &["B"]).await;
        sheet47(vec![vec!["Line", "ป้าแดง", "1", "", "", ""]])
    }

    /// Sync the tab the ordinary Sheet way, then give row 6 the money the
    /// Operator entered in mini-pos (the Sheet tab itself holds none).
    async fn sync_sheet_with_money(pool: &SqlitePool, sheets: &FakeSheetsClient, discount: i64, fee: i64) {
        use crate::sync::{engine, types::{SyncMappings, SyncOptions}};
        let snap = sheet_source::fetch_snapshot(sheets, "ss", "Order_47").await.unwrap();
        engine::apply_sync(pool, snap, SyncOptions::sheet(), SyncMappings { menu: vec![], customer: vec![] })
            .await.unwrap();
        sqlx::query(r#"UPDATE "order" SET discount = ?, delivery_fee = ? WHERE source_tab = 'Order_47' AND source_row = 6"#)
            .bind(discount).bind(fee).execute(pool).await.unwrap();
    }

    fn feed_order(discount: &str, fee: Option<&str>) -> crate::somporn::types::FeedOrder {
        let mut o = order(21, "ป้าแดง", vec![item("A", 1, "50.00")]);
        o.notes = None;
        o.discount = discount.into();
        o.delivery_fee = fee.map(String::from);
        o
    }

    fn money(p: &PairedOrder) -> (Option<MoneyDiff>, Option<MoneyDiff>) {
        (p.discount_diff.clone(), p.delivery_fee_diff.clone())
    }

    #[tokio::test]
    async fn lists_discount_and_delivery_fee_differences_against_the_synced_sheet_order() {
        let pool = init_memory_pool().await.unwrap();
        let sheets = one_order_week(&pool).await;
        sync_sheet_with_money(&pool, &sheets, 10, 40).await;
        let b = batch("2026-W47", vec![feed_order("0.00", Some("60.00"))]);

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        assert!(r.paired[0].sheet_money_known);
        assert_eq!(money(&r.paired[0]), (
            Some(MoneyDiff { sheet: Some(10), somporn: Some(0) }),
            Some(MoneyDiff { sheet: Some(40), somporn: Some(60) }),
        ));
    }

    #[tokio::test]
    async fn matching_money_has_no_differences() {
        let pool = init_memory_pool().await.unwrap();
        let sheets = one_order_week(&pool).await;
        sync_sheet_with_money(&pool, &sheets, 10, 40).await;
        let b = batch("2026-W47", vec![feed_order("10.00", Some("40.00"))]);

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        assert_eq!(money(&r.paired[0]), (None, None));
    }

    #[tokio::test]
    async fn an_open_amount_fee_differs_from_a_fixed_one() {
        let pool = init_memory_pool().await.unwrap();
        let sheets = one_order_week(&pool).await;
        sync_sheet_with_money(&pool, &sheets, 0, 40).await;
        let b = batch("2026-W47", vec![feed_order("0.00", None)]);

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        // `None` = Open amount (no fee yet).
        assert_eq!(money(&r.paired[0]), (None, Some(MoneyDiff { sheet: Some(40), somporn: None })));
    }

    #[tokio::test]
    async fn money_is_not_compared_when_the_sheet_row_was_never_synced() {
        let pool = init_memory_pool().await.unwrap();
        let sheets = one_order_week(&pool).await;
        let b = batch("2026-W47", vec![feed_order("10.00", Some("60.00"))]);

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        assert!(!r.paired[0].sheet_money_known);
        assert_eq!(money(&r.paired[0]), (None, None));
    }

    fn unknowns(list: &[UnknownAlias]) -> Vec<(&str, Side)> {
        list.iter().map(|u| (u.alias.as_str(), u.side)).collect()
    }

    /// A week with unknown names on both sides: "Newbie" on both, "แป้ง" only
    /// on the Sheet, "Feed New" only on สมพร; menu "B" (Sheet header) and
    /// "Cookie" (feed) are unknown.
    async fn week_with_unknowns(pool: &SqlitePool) -> (FakeSheetsClient, StubSompornClient) {
        customer_with_aliases(pool, "ป้าแดง", &["ป้าแดง"]).await;
        product_with_aliases(pool, "A", 50, &["A"]).await;
        let sheets = sheet47(vec![
            vec!["Line", "ป้าแดง", "1", "", "", ""],
            vec!["Line", "Newbie", "", "1", "", ""],
            vec!["Line", "แป้ง", "1", "", "", ""],
        ]);
        let b = batch("2026-W47", vec![
            order(21, "ป้าแดง", vec![item("A", 1, "50.00"), item("Cookie", 1, "20.00")]),
            order(22, "Newbie", vec![item("A", 1, "50.00")]),
            order(23, "Feed New", vec![item("Cookie", 2, "20.00")]),
        ]);
        (sheets, stub(b))
    }

    #[tokio::test]
    async fn unknown_aliases_are_listed_with_their_side() {
        let pool = init_memory_pool().await.unwrap();
        let (sheets, feed) = week_with_unknowns(&pool).await;

        let r = run(&pool, &sheets, "ss", &feed, "id-2026-W47").await.unwrap();

        assert_eq!(unknowns(&r.unknown_customers), [
            ("Feed New", Side::Somporn), ("Newbie", Side::Both), ("แป้ง", Side::Sheet),
        ]);
        assert_eq!(unknowns(&r.unknown_menus), [("B", Side::Sheet), ("Cookie", Side::Somporn)]);
        // An unknown customer still pairs by the raw name it's written as.
        assert!(r.paired.iter().any(|p| p.customer == "Newbie" && p.sheet_row == 7 && p.somporn_row == 22));
    }

    /// Every row of every table, as text, to compare before and after.
    async fn dump_db(pool: &SqlitePool) -> Vec<(String, Vec<String>)> {
        let tables: Vec<(String,)> = sqlx::query_as(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE '_sqlx%' AND name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .fetch_all(pool).await.unwrap();
        let mut out = Vec::new();
        for (t,) in tables {
            let cols: Vec<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info(?)")
                .bind(&t).fetch_all(pool).await.unwrap();
            let cols = cols.iter().map(|(c,)| format!("\"{c}\"")).collect::<Vec<_>>().join(", ");
            let rows: Vec<(String,)> = sqlx::query_as(&format!("SELECT json_array({cols}) FROM \"{t}\" ORDER BY rowid"))
                .fetch_all(pool).await.unwrap();
            out.push((t, rows.into_iter().map(|(r,)| r).collect()));
        }
        out
    }

    #[tokio::test]
    async fn a_run_leaves_every_table_unchanged() {
        let pool = init_memory_pool().await.unwrap();
        let (sheets, feed) = week_with_unknowns(&pool).await;
        product_with_aliases(&pool, "B", 70, &["B"]).await;
        customer_with_aliases(&pool, "Newbie", &["Newbie"]).await;
        customer_with_aliases(&pool, "แป้ง", &["แป้ง"]).await;
        sync_sheet_with_money(&pool, &sheets, 10, 40).await; // real orders + items in the DB
        crate::db::sync_ignore::ignore_menu(&pool, "Order_47", "X").await.unwrap();
        let before = dump_db(&pool).await;
        let names: Vec<_> = before.iter().map(|(t, _)| t.as_str()).collect();
        for t in ["order", "order_item", "product", "customer", "product_alias", "customer_alias"] {
            assert!(names.contains(&t), "{t} missing from {names:?}");
        }
        assert!(before.iter().any(|(t, rows)| t == "order" && !rows.is_empty()));

        let r = run(&pool, &sheets, "ss", &feed, "id-2026-W47").await.unwrap();

        assert!(!r.unknown_menus.is_empty(), "the run did meet unknown names");
        assert_eq!(dump_db(&pool).await, before);
    }

    fn keyed(customer: &str, row: i64, date: Option<&str>) -> Keyed {
        Keyed {
            customer_key: customer.into(),
            qty_by_item: BTreeMap::new(),
            money: None,
            order: CrossOrder { source_row: row, customer: customer.into(), date: date.map(String::from), items: vec![] },
        }
    }

    #[test]
    fn same_date_pairs_first_and_two_different_dates_never_pair() {
        // Should a source ever carry dates on both sides: a same-date match
        // wins over an earlier undated one, and a date mismatch is two
        // one-sided orders rather than a pair.
        let sheet = [keyed("c", 1, None), keyed("c", 2, Some("2026-11-22")), keyed("d", 3, Some("2026-11-21"))];
        let feed = [keyed("c", 11, Some("2026-11-21")), keyed("c", 12, Some("2026-11-22")), keyed("d", 13, Some("2026-11-22"))];

        let (pairs, sheet_left, feed_left) = pair(&sheet, &feed);

        assert_eq!(pairs, [(0, 0), (1, 1)]);
        assert_eq!(sheet_left, [2]);
        assert_eq!(feed_left, [2]);
    }

    #[tokio::test]
    async fn reports_no_matching_tab_when_the_weeks_tab_is_missing() {
        let pool = init_memory_pool().await.unwrap();
        // Batch delivers from 2026-11-20 → ISO week 47; the sheet only has 46/48.
        let b = batch("2026-W47", vec![order(1, "C1", vec![item("A", 1, "50.00")])]);
        let sheets = FakeSheetsClient { tabs: vec!["Order_46".into(), "Order_48".into()], values: HashMap::new() };

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W47").await.unwrap();

        assert_eq!(r.batch_name, "2026-W47");
        assert_eq!(r.expected_tab, "Order_47");
        assert!(!r.tab_found);
    }

    #[tokio::test]
    async fn finds_the_weeks_tab_by_week_number_as_sync_reads_it_even_zero_padded() {
        let pool = init_memory_pool().await.unwrap();
        // 2026-01-30 is in ISO week 5; Sheet sync reads "Order_05" as week 5 too.
        let mut b = batch("2026-W05", vec![]);
        b.batch.delivery_start_date = "2026-01-30".into();
        let tab = sheet47(vec![]).values.remove("Order_47!A1:Z200").unwrap();
        let sheets = FakeSheetsClient {
            tabs: vec!["Order_04".into(), "Order_05".into()],
            values: HashMap::from([("Order_05!A1:Z200".to_string(), tab)]),
        };

        let r = run(&pool, &sheets, "ss", &stub(b), "id-2026-W05").await.unwrap();

        assert_eq!(r.expected_tab, "Order_05");
        assert!(r.tab_found);
    }
}
