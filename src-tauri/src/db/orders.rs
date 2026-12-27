use crate::db::ids::{new_id, now_iso};
use crate::order_source::OrderSource;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OrderRow {
    pub id: String,
    pub order_number: String,
    pub customer_id: String,
    pub channel: Option<String>,
    pub delivery_location: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub total_amount: i64,
    pub discount: i64,
    pub delivery_fee: i64,
    pub order_date: String,
    pub source_tab: Option<String>,
    pub source_row: Option<i64>,
    pub synced_at: Option<String>,
    pub printed_at: Option<String>,
    pub print_count: i64,
    pub deleted_at: Option<String>,
    pub sync_locked: i64,
    pub merged_into_id: Option<String>,
    pub open_amount_override: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
    pub source: OrderSource,
    /// The feed's Open-amount flag. Written only by สมพร sync; `None` on Sheet
    /// orders.
    pub source_open_amount: Option<i64>,
    /// Print a ใบเสร็จ (no QR) instead of a บิล. Never written by sync.
    pub receipt_only: Option<i64>,
}

/// สมพร orders are read-only here: corrections happen in สมพร and come back
/// on re-sync, so a local write would be silently undone. Refuse it loudly.
fn ensure_writable(order_number: &str, source: OrderSource) -> Result<(), sqlx::Error> {
    if source == OrderSource::Somporn {
        return Err(sqlx::Error::Protocol(format!(
            "order {} is managed in สมพร; correct it there and re-sync", order_number
        )));
    }
    Ok(())
}

/// Load an order's number and source, failing if it doesn't exist or is a
/// สมพร order.
async fn ensure_order_writable<'e, E>(executor: E, order_id: &str) -> Result<(), sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Sqlite>,
{
    let row: Option<(String, OrderSource)> = sqlx::query_as(
        r#"SELECT order_number, source FROM "order" WHERE id = ?"#,
    )
    .bind(order_id).fetch_optional(executor).await?;
    let (order_number, source) = row.ok_or(sqlx::Error::RowNotFound)?;
    ensure_writable(&order_number, source)
}

pub struct EditOrderItem {
    pub product_id: String,
    pub quantity: i64,
    pub unit_price: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OrderItemRow {
    pub id: String,
    pub order_id: String,
    pub product_id: String,
    pub quantity: i64,
    pub unit_price: i64,
    pub source_row: Option<i64>,
}

pub struct UpsertOrderInput<'a> {
    pub customer_id: &'a str,
    pub channel: Option<&'a str>,
    pub delivery_location: Option<&'a str>,
    pub notes: Option<&'a str>,
    pub total_amount: i64,
    pub order_date: &'a str,
    pub source_tab: &'a str,
    pub source_row: i64,
    pub items: Vec<UpsertOrderItemInput<'a>>,
}

pub struct UpsertOrderItemInput<'a> {
    pub product_id: &'a str,
    pub quantity: i64,
    pub unit_price: i64,
}

pub struct UpsertOutcome {
    // Returned for callers and asserted in tests; `cargo run` doesn't read them
    // directly today, so silence the dead-code lint without removing the contract.
    #[allow(dead_code)]
    pub order_id: String,
    #[allow(dead_code)]
    pub order_number: String,
    pub was_insert: bool,
}

/// Upsert an order keyed by (source_tab, source_row). Replaces items.
/// `printed_at` and `print_count` are never touched.
pub async fn upsert_from_source(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    input: UpsertOrderInput<'_>,
) -> Result<UpsertOutcome, sqlx::Error> {
    let now = now_iso();

    let existing: Option<(String, String, i64)> = sqlx::query_as(
        r#"SELECT id, order_number, sync_locked FROM "order"
           WHERE source_tab = ? AND source_row = ?"#,
    )
    .bind(input.source_tab).bind(input.source_row)
    .fetch_optional(&mut **tx).await?;

    let (order_id, order_number, was_insert) = match existing {
        Some((id, num, locked)) => {
            if locked == 0 {
                sqlx::query(
                    r#"UPDATE "order" SET
                         customer_id = ?, channel = ?, delivery_location = ?, notes = ?,
                         total_amount = ?, order_date = ?, synced_at = ?, updated_at = ?,
                         deleted_at = NULL
                       WHERE id = ?"#,
                )
                .bind(input.customer_id).bind(input.channel).bind(input.delivery_location)
                .bind(input.notes).bind(input.total_amount).bind(input.order_date)
                .bind(&now).bind(&now).bind(&id)
                .execute(&mut **tx).await?;
            }
            // Locked rows: skip the UPDATE entirely so the user's edits stay
            // intact. We still return was_insert=false so the caller counts the
            // row as "kept" rather than "new" — that drives the soft-delete
            // bookkeeping below.
            (id, num, false)
        }
        None => {
            // Next seq = number of orders already keyed to this tab + 1.
            // Counting (rather than parsing the seq out of `order_number`) keeps
            // this correct when the tab name itself contains the delimiter '-'
            // (e.g. "16-17/05/26"). Soft-deleted rows are included on purpose so
            // their seqs aren't reused.
            let count: (i64,) = sqlx::query_as(
                r#"SELECT COUNT(*) FROM "order" WHERE source_tab = ?"#,
            )
            .bind(input.source_tab).fetch_one(&mut **tx).await?;
            let next_seq = count.0 + 1;
            let id = new_id();
            let num = format!("{}-{}", input.source_tab, next_seq);
            sqlx::query(
                r#"INSERT INTO "order"
                   (id, order_number, customer_id, channel, delivery_location, notes,
                    status, total_amount, order_date, source_tab, source_row,
                    synced_at, created_at, updated_at)
                   VALUES (?, ?, ?, ?, ?, ?, 'confirmed', ?, ?, ?, ?, ?, ?, ?)"#,
            )
            .bind(&id).bind(&num).bind(input.customer_id).bind(input.channel)
            .bind(input.delivery_location).bind(input.notes).bind(input.total_amount)
            .bind(input.order_date).bind(input.source_tab).bind(input.source_row)
            .bind(&now).bind(&now).bind(&now)
            .execute(&mut **tx).await?;
            (id, num, true)
        }
    };

    // Locked rows keep their items as-is. Refresh them only when the row is
    // either brand new or being updated from the sheet, AND only for items
    // tagged with this sheet row. Other source_rows' items stay (the merge
    // feature relies on this: a master order holds items from multiple
    // source_rows).
    let is_locked: (i64,) = sqlx::query_as(
        r#"SELECT sync_locked FROM "order" WHERE id = ?"#,
    )
    .bind(&order_id).fetch_one(&mut **tx).await?;
    if is_locked.0 == 0 {
        sqlx::query(
            r#"DELETE FROM order_item WHERE order_id = ? AND source_row = ?"#,
        )
        .bind(&order_id).bind(input.source_row).execute(&mut **tx).await?;
        for item in input.items {
            sqlx::query(
                r#"INSERT INTO order_item
                   (id, order_id, product_id, quantity, unit_price, source_row)
                   VALUES (?, ?, ?, ?, ?, ?)"#,
            )
            .bind(new_id()).bind(&order_id).bind(item.product_id)
            .bind(item.quantity).bind(item.unit_price).bind(input.source_row)
            .execute(&mut **tx).await?;
        }
    }

    Ok(UpsertOutcome { order_id, order_number, was_insert })
}

/// What a sync source says about an order beyond what `upsert_from_source`
/// writes: where it came from, and (for a source that owns its money) its
/// discount, delivery fee and Open-amount flag. `None` money fields leave the
/// stored value alone, which is how Sheet sync keeps its old behaviour.
pub struct SourceFields {
    pub source: OrderSource,
    pub discount: Option<i64>,
    pub delivery_fee: Option<i64>,
    pub source_open_amount: Option<i64>,
}

/// Record `fields` on an order just upserted from a sync source.
///
/// `sync_locked` protects the cashier's edits (items, discount, delivery fee),
/// so a locked order keeps its money, as in `upsert_from_source`. Its source
/// and the feed's Open-amount flag are facts about where the row came from,
/// not something the cashier edits, so they are recorded either way.
pub async fn set_source_fields(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    order_id: &str,
    fields: SourceFields,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "order" SET
             source = ?,
             discount = CASE WHEN sync_locked = 0 THEN COALESCE(?, discount) ELSE discount END,
             delivery_fee = CASE WHEN sync_locked = 0 THEN COALESCE(?, delivery_fee) ELSE delivery_fee END,
             source_open_amount = ?
           WHERE id = ?"#,
    )
    .bind(fields.source)
    .bind(fields.discount)
    .bind(fields.delivery_fee)
    .bind(fields.source_open_amount)
    .bind(order_id)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub async fn soft_delete_missing_rows(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    tab: &str,
    keep_rows: &[i64],
) -> Result<i64, sqlx::Error> {
    // Locked rows are always preserved here — the cashier asked us to keep
    // their edited version even if the sheet no longer references it.
    //
    // When keep_rows is empty we want to soft-delete every live row for the
    // tab (still respecting sync_locked). Building `NOT IN (NULL)` would
    // silently match nothing in SQLite, so drop that predicate entirely.
    let sql = if keep_rows.is_empty() {
        r#"UPDATE "order" SET deleted_at = ?, updated_at = ?
           WHERE source_tab = ? AND deleted_at IS NULL AND sync_locked = 0
             AND merged_into_id IS NULL"#.to_string()
    } else {
        let placeholders = keep_rows.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        format!(
            r#"UPDATE "order" SET deleted_at = ?, updated_at = ?
               WHERE source_tab = ? AND deleted_at IS NULL AND sync_locked = 0
                 AND merged_into_id IS NULL
                 AND source_row NOT IN ({})"#,
            placeholders
        )
    };
    let mut q = sqlx::query(&sql).bind(now_iso()).bind(now_iso()).bind(tab);
    for r in keep_rows { q = q.bind(r); }
    let res = q.execute(&mut **tx).await?;
    Ok(res.rows_affected() as i64)
}

pub async fn list_by_tab(
    pool: &SqlitePool,
    tab: Option<&str>,
    include_deleted: bool,
    limit: i64,
) -> Result<Vec<OrderRow>, sqlx::Error> {
    let mut sql = String::from(r#"SELECT * FROM "order" WHERE 1=1"#);
    if !include_deleted { sql.push_str(" AND deleted_at IS NULL"); }
    // Merged-away rows are soft-deleted donors; show them only with include_deleted.
    if !include_deleted { sql.push_str(" AND merged_into_id IS NULL"); }
    if tab.is_some() { sql.push_str(" AND source_tab = ?"); }
    sql.push_str(" ORDER BY source_tab DESC, source_row DESC LIMIT ?");
    let mut q = sqlx::query_as::<_, OrderRow>(&sql);
    if let Some(t) = tab { q = q.bind(t); }
    q = q.bind(limit);
    q.fetch_all(pool).await
}

pub async fn get_with_items(
    pool: &SqlitePool, id: &str,
) -> Result<Option<(OrderRow, Vec<OrderItemRow>)>, sqlx::Error> {
    let order = sqlx::query_as::<_, OrderRow>(r#"SELECT * FROM "order" WHERE id = ?"#)
        .bind(id).fetch_optional(pool).await?;
    let Some(order) = order else { return Ok(None); };
    let items = sqlx::query_as::<_, OrderItemRow>(
        "SELECT * FROM order_item WHERE order_id = ? ORDER BY id"
    ).bind(id).fetch_all(pool).await?;
    Ok(Some((order, items)))
}

/// One product line collapsed for display/printing: a product at a given unit
/// price with quantities summed across the underlying `order_item` rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregatedItem {
    pub product_id: String,
    pub unit_price: i64,
    pub quantity: i64,
}

/// Collapse line items for *display and printing*. A merged order keeps one
/// `order_item` row per source sheet row (so sync can refresh each row
/// independently), which means the same product can appear several times. For
/// the receipt and detail views we want one line per product at a given price,
/// with quantities summed.
///
/// Grouping key is `(product_id, unit_price)`: identical products at the same
/// price collapse into one line; genuinely different products — or the same
/// product sold at two different prices — stay on separate lines. First-seen
/// order is preserved.
///
/// This is display-only: it must NOT be used to rewrite stored rows, or sync
/// provenance (`source_row`) would be lost.
pub fn aggregate_items(items: &[OrderItemRow]) -> Vec<AggregatedItem> {
    let mut out: Vec<AggregatedItem> = Vec::new();
    for it in items {
        match out
            .iter_mut()
            .find(|a| a.product_id == it.product_id && a.unit_price == it.unit_price)
        {
            Some(existing) => existing.quantity += it.quantity,
            None => out.push(AggregatedItem {
                product_id: it.product_id.clone(),
                unit_price: it.unit_price,
                quantity: it.quantity,
            }),
        }
    }
    out
}

// === Read views ===
//
// The enriched shapes the UI consumes: an order joined with its customer name,
// item summary/lines, and resolved merge relationships. All order-read SQL lives
// behind `list_view` / `get_view` so command handlers stay thin and the merge
// resolution is written once.

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderListRow {
    pub id: String,
    pub order_number: String,
    pub customer_name: String,
    pub channel: Option<String>,
    pub delivery_location: Option<String>,
    pub total_amount: i64,
    pub source_tab: Option<String>,
    pub source_row: Option<i64>,
    pub printed_at: Option<String>,
    pub print_count: i64,
    pub deleted_at: Option<String>,
    pub order_date: String,
    pub notes: Option<String>,
    pub items_summary: String,
    pub sync_locked: bool,
    pub merged_into_id: Option<String>,
    pub merged_into_order_number: Option<String>,
    pub merged_from_count: i64,
    pub open_amount: bool,
    pub receipt_only: bool,
    pub source: OrderSource,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetailItem {
    pub product_id: String,
    pub name_th: String,
    pub quantity: i64,
    pub unit_price: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderDetail {
    pub id: String,
    pub order_number: String,
    pub customer_name: String,
    pub channel: Option<String>,
    pub delivery_location: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub total_amount: i64,
    pub discount: i64,
    pub delivery_fee: i64,
    pub order_date: String,
    pub source_tab: Option<String>,
    pub source_row: Option<i64>,
    pub printed_at: Option<String>,
    pub print_count: i64,
    pub deleted_at: Option<String>,
    pub sync_locked: bool,
    pub merged_into_id: Option<String>,
    pub merged_into_order_number: Option<String>,
    pub merged_from_count: i64,
    pub open_amount: bool,
    pub source: OrderSource,
    pub items: Vec<OrderDetailItem>,
}

/// Cold deliveries are marked in the weekly sheet's free-text note with this
/// word. It lives here and nowhere else: the frontend never matches on it, it
/// only renders the boolean this module resolves.
const COLD_DELIVERY_KEYWORD: &str = "ส่งเย็น";

impl OrderRow {
    /// Whether this order prints an open-amount (no figure) PromptPay QR.
    ///
    /// A สมพร order takes it from the feed alone (`source_open_amount`): สมพร
    /// owns every money field, so neither the operator override nor the note
    /// has a say. The rest of this describes Sheet orders.
    ///
    /// The operator's override wins when there is one — `Some(0)` forces a
    /// fixed-amount QR, `Some(1)` forces an open one — and sync never writes it,
    /// so editing the sheet can't undo a decision the operator made. With no
    /// override (`None`) the order follows its note, which is what makes
    /// correcting a note in the sheet and re-syncing change the behaviour. The
    /// note match is a plain substring so real notes like "ส่งเย็น 10 โมง"
    /// still count.
    pub fn open_amount(&self) -> bool {
        if self.source == OrderSource::Somporn {
            return self.source_open_amount.is_some_and(|flag| flag != 0);
        }
        match self.open_amount_override {
            Some(flag) => flag != 0,
            None => self
                .notes
                .as_deref()
                .is_some_and(|n| n.contains(COLD_DELIVERY_KEYWORD)),
        }
    }

    /// Whether Print produces a ใบเสร็จ (no QR). An order nobody has switched
    /// is a บิล.
    pub fn receipt_only(&self) -> bool {
        self.receipt_only.is_some_and(|flag| flag != 0)
    }
}

/// Resolve an order's merge relationships: how many donor rows point at it, and
/// (if it is itself a donor) the order number it was merged into. Used by both
/// the list and detail views — written once so the two can't drift.
async fn merge_info(
    pool: &SqlitePool,
    id: &str,
    merged_into_id: Option<&str>,
) -> Result<(i64, Option<String>), sqlx::Error> {
    let merged_from_count: (i64,) =
        sqlx::query_as(r#"SELECT COUNT(*) FROM "order" WHERE merged_into_id = ?"#)
            .bind(id)
            .fetch_one(pool)
            .await?;
    let merged_into_order_number = match merged_into_id {
        Some(mid) => sqlx::query_as::<_, (String,)>(
            r#"SELECT order_number FROM "order" WHERE id = ?"#,
        )
        .bind(mid)
        .fetch_optional(pool)
        .await?
        .map(|t| t.0),
        None => None,
    };
    Ok((merged_from_count.0, merged_into_order_number))
}

/// Per-order item summary like "Carrot Cake×4 Mango×2". Collapses identical
/// `(product, unit_price)` rows the way [`aggregate_items`] does, but in SQL for
/// the list view. A merged order keeps one `order_item` row per source sheet
/// row, so the same product can appear several times.
async fn items_summary(pool: &SqlitePool, order_id: &str) -> Result<String, sqlx::Error> {
    let items = sqlx::query_as::<_, (String, i64)>(
        r#"SELECT p.name_th, SUM(oi.quantity) AS qty FROM order_item oi
           JOIN product p ON p.id = oi.product_id
           WHERE oi.order_id = ?
           GROUP BY oi.product_id, oi.unit_price
           ORDER BY MIN(oi.id)"#,
    )
    .bind(order_id)
    .fetch_all(pool)
    .await?;
    Ok(items
        .iter()
        .map(|(n, q)| format!("{}×{}", n, q))
        .collect::<Vec<_>>()
        .join(" "))
}

/// List orders for the UI, enriched with customer name, item summary, and merge
/// relationships.
// ponytail: per-order enrichment queries (N+1) — fine at weekly-bakery scale
// (limit 200, dozens of rows). Batch into IN-clause queries if it ever grows.
pub async fn list_view(
    pool: &SqlitePool,
    tab: Option<&str>,
    include_deleted: bool,
    limit: i64,
) -> Result<Vec<OrderListRow>, sqlx::Error> {
    let rows = list_by_tab(pool, tab, include_deleted, limit).await?;
    let mut out = Vec::with_capacity(rows.len());
    for r in rows {
        let customer_name = crate::db::customers::get_by_id(pool, &r.customer_id)
            .await?
            .map(|c| c.name)
            .unwrap_or_else(|| "(unknown)".into());
        let items_summary = items_summary(pool, &r.id).await?;
        let (merged_from_count, merged_into_order_number) =
            merge_info(pool, &r.id, r.merged_into_id.as_deref()).await?;
        let open_amount = r.open_amount();
        let receipt_only = r.receipt_only();
        out.push(OrderListRow {
            id: r.id,
            order_number: r.order_number,
            customer_name,
            channel: r.channel,
            delivery_location: r.delivery_location,
            total_amount: r.total_amount,
            source_tab: r.source_tab,
            source_row: r.source_row,
            printed_at: r.printed_at,
            print_count: r.print_count,
            deleted_at: r.deleted_at,
            order_date: r.order_date,
            notes: r.notes,
            items_summary,
            sync_locked: r.sync_locked != 0,
            merged_into_id: r.merged_into_id,
            merged_into_order_number,
            merged_from_count,
            open_amount,
            receipt_only,
            source: r.source,
        });
    }
    Ok(out)
}

/// Full order detail for the UI, with item lines (product names) and merge info.
pub async fn get_view(pool: &SqlitePool, id: &str) -> Result<Option<OrderDetail>, sqlx::Error> {
    let Some((r, items)) = get_with_items(pool, id).await? else {
        return Ok(None);
    };
    let customer_name = crate::db::customers::get_by_id(pool, &r.customer_id)
        .await?
        .map(|c| c.name)
        .unwrap_or_else(|| "(unknown)".into());
    let mut detail_items = Vec::with_capacity(items.len());
    for it in items {
        let name_th = crate::db::products::get_by_id(pool, &it.product_id)
            .await?
            .map(|p| p.name_th)
            .unwrap_or_else(|| "(deleted product)".into());
        detail_items.push(OrderDetailItem {
            product_id: it.product_id,
            name_th,
            quantity: it.quantity,
            unit_price: it.unit_price,
        });
    }
    let (merged_from_count, merged_into_order_number) =
        merge_info(pool, &r.id, r.merged_into_id.as_deref()).await?;
    let open_amount = r.open_amount();
    Ok(Some(OrderDetail {
        id: r.id,
        order_number: r.order_number,
        customer_name,
        channel: r.channel,
        delivery_location: r.delivery_location,
        notes: r.notes,
        status: r.status,
        total_amount: r.total_amount,
        discount: r.discount,
        delivery_fee: r.delivery_fee,
        order_date: r.order_date,
        source_tab: r.source_tab,
        source_row: r.source_row,
        printed_at: r.printed_at,
        print_count: r.print_count,
        deleted_at: r.deleted_at,
        sync_locked: r.sync_locked != 0,
        merged_into_id: r.merged_into_id,
        merged_into_order_number,
        merged_from_count,
        open_amount,
        source: r.source,
        items: detail_items,
    }))
}

/// Apply a manual edit to an order. Replaces the line items, recomputes the
/// total as `subtotal - discount + delivery_fee`, and flips `sync_locked = 1`
/// so future syncs from the sheet leave this row alone. Refused for สมพร orders.
pub async fn apply_order_edit(
    pool: &SqlitePool,
    order_id: &str,
    items: &[EditOrderItem],
    discount: i64,
    delivery_fee: i64,
) -> Result<(), sqlx::Error> {
    let subtotal: i64 = items.iter().map(|i| i.quantity * i.unit_price).sum();
    let total = (subtotal - discount + delivery_fee).max(0);
    let now = now_iso();
    let mut tx = pool.begin().await?;
    ensure_order_writable(&mut *tx, order_id).await?;

    sqlx::query(
        r#"UPDATE "order" SET
             total_amount = ?, discount = ?, delivery_fee = ?,
             sync_locked = 1, updated_at = ?
           WHERE id = ?"#,
    )
    .bind(total).bind(discount).bind(delivery_fee).bind(&now).bind(order_id)
    .execute(&mut *tx).await?;

    sqlx::query(r#"DELETE FROM order_item WHERE order_id = ?"#)
        .bind(order_id).execute(&mut *tx).await?;
    for it in items {
        sqlx::query(
            r#"INSERT INTO order_item (id, order_id, product_id, quantity, unit_price)
               VALUES (?, ?, ?, ?, ?)"#,
        )
        .bind(new_id()).bind(order_id).bind(&it.product_id)
        .bind(it.quantity).bind(it.unit_price)
        .execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Record the operator's open-amount decision for an order.
///
/// Always writes an explicit `0`/`1`, never back to `NULL`: once the operator
/// has touched the toggle the order stops following its note, even if the value
/// they land on happens to agree with it. Sync leaves this column alone, so the
/// decision survives a re-sync of an edited sheet.
pub async fn set_open_amount_override(
    pool: &SqlitePool,
    id: &str,
    open_amount: bool,
) -> Result<(), sqlx::Error> {
    // An unknown id must not report success: the toggle would stay where the
    // operator put it until the next refresh silently moved it back.
    ensure_order_writable(pool, id).await?;
    let res = sqlx::query(
        r#"UPDATE "order" SET open_amount_override = ?, updated_at = ? WHERE id = ?"#,
    )
    .bind(if open_amount { 1 } else { 0 })
    .bind(now_iso())
    .bind(id)
    .execute(pool)
    .await?;
    if res.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

/// Record whether Print produces a ใบเสร็จ (no QR) or a บิล for an order.
///
/// Deliberately allowed on สมพร orders, unlike the other setters: sync never
/// writes this column, so a re-sync can't undo it.
pub async fn set_receipt_only(
    pool: &SqlitePool,
    id: &str,
    receipt_only: bool,
) -> Result<(), sqlx::Error> {
    let res = sqlx::query(
        r#"UPDATE "order" SET receipt_only = ?, updated_at = ? WHERE id = ?"#,
    )
    .bind(i64::from(receipt_only)).bind(now_iso()).bind(id)
    .execute(pool).await?;
    if res.rows_affected() == 0 {
        return Err(sqlx::Error::RowNotFound);
    }
    Ok(())
}

pub async fn mark_printed(pool: &SqlitePool, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"UPDATE "order" SET printed_at = ?, print_count = print_count + 1, updated_at = ?
           WHERE id = ?"#,
    )
    .bind(now_iso()).bind(now_iso()).bind(id)
    .execute(pool).await?;
    Ok(())
}

pub async fn insert_sync_log(
    pool: &SqlitePool, tab: &str, added: i64, updated: i64, deleted: i64,
    status: &str, error: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO sync_log
           (id, tab_name, synced_at, rows_added, rows_updated, rows_soft_deleted, status, error_message)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?)"#,
    )
    .bind(new_id()).bind(tab).bind(now_iso())
    .bind(added).bind(updated).bind(deleted).bind(status).bind(error)
    .execute(pool).await?;
    Ok(())
}

pub async fn upsert_week_mapping(
    pool: &SqlitePool, tab: &str, week_start: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        r#"INSERT INTO tab_week_mapping (tab_name, week_start_date) VALUES (?, ?)
           ON CONFLICT(tab_name) DO UPDATE SET week_start_date = excluded.week_start_date"#,
    )
    .bind(tab).bind(week_start).execute(pool).await?;
    Ok(())
}

/// Soft-delete an order and lock it against re-sync.
///
/// Returns an error if the order doesn't exist or is already soft-deleted.
/// The lock is what stops the next `apply_sync` from inserting the row again.
/// A future task adds an additional guard against deleting a row that's been
/// merged into another order.
pub async fn delete_order(pool: &SqlitePool, order_id: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;

    let row: Option<(Option<String>,)> = sqlx::query_as(
        r#"SELECT deleted_at FROM "order" WHERE id = ?"#,
    )
    .bind(order_id).fetch_optional(&mut *tx).await?;
    let Some((deleted_at,)) = row else {
        return Err(sqlx::Error::RowNotFound);
    };
    if deleted_at.is_some() {
        return Err(sqlx::Error::Protocol(
            format!("order {} is already deleted", order_id).into()
        ));
    }
    let now = now_iso();
    sqlx::query(
        r#"UPDATE "order" SET deleted_at = ?, sync_locked = 1, updated_at = ?
           WHERE id = ?"#,
    )
    .bind(&now).bind(&now).bind(order_id)
    .execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}

#[derive(Debug)]
pub struct MergeOutcome {
    pub master_order_id: String,
    pub master_order_number: String,
    pub merged_count: usize,
}

/// Merge `order_ids` into one master order. The master is the input order
/// with the smallest `source_row`. Donor orders are soft-deleted and their
/// `merged_into_id` points at the master; their items move onto the master,
/// tagged with the donor's `source_row`. Discount and delivery_fee are summed.
///
/// Constraints:
///   * 2+ ids required.
///   * All orders must share the same `source_tab`.
///   * No order may already be merged-away (`merged_into_id IS NOT NULL`).
///   * No order may be `sync_locked` (manual override; merge would replace it).
///   * No order may be soft-deleted.
///   * No order may be a สมพร order (read-only here).
pub async fn merge_orders(
    pool: &SqlitePool,
    order_ids: &[String],
) -> Result<MergeOutcome, sqlx::Error> {
    if order_ids.len() < 2 {
        return Err(sqlx::Error::Protocol(
            "merge requires at least two orders".into(),
        ));
    }
    let mut rows: Vec<OrderRow> = Vec::with_capacity(order_ids.len());
    for id in order_ids {
        let row = sqlx::query_as::<_, OrderRow>(
            r#"SELECT * FROM "order" WHERE id = ?"#,
        ).bind(id).fetch_optional(pool).await?
        .ok_or(sqlx::Error::RowNotFound)?;
        rows.push(row);
    }
    // Constraint checks. Source first: a สมพร order never shares a tab with a
    // Sheet order, and "managed in สมพร" is the reason worth showing.
    for r in &rows {
        ensure_writable(&r.order_number, r.source)?;
    }
    let tab = rows[0].source_tab.clone();
    for r in &rows {
        if r.source_tab.is_none() {
            return Err(sqlx::Error::Protocol(
                format!("order {} has no source_tab; cannot be merged", r.order_number).into()
            ));
        }
        if r.source_tab != tab {
            return Err(sqlx::Error::Protocol(
                "all orders must share the same source_tab".into()
            ));
        }
        if r.merged_into_id.is_some() {
            return Err(sqlx::Error::Protocol(
                format!("order {} is already merged into another", r.order_number).into()
            ));
        }
        if r.sync_locked != 0 {
            return Err(sqlx::Error::Protocol(
                format!("order {} has manual edits; unlock before merging", r.order_number).into()
            ));
        }
        if r.deleted_at.is_some() {
            return Err(sqlx::Error::Protocol(
                format!("order {} is removed", r.order_number).into()
            ));
        }
    }

    // Master = lowest source_row.
    rows.sort_by_key(|r| r.source_row.unwrap_or(i64::MAX));
    let master = rows.remove(0);
    let donors = rows;
    let now = now_iso();

    let mut tx = pool.begin().await?;

    // Only the donors' items move. A donor's own `notes` and `open_amount_override`
    // are dropped, so a cold-delivery donor merged into a plain master loses that
    // state and prints a fixed-amount QR — see issue #27. `receipt_only` is the
    // same: the master keeps its own choice.
    // Move each donor's items onto the master, tagged with the donor's source_row.
    let mut summed_discount = master.discount;
    let mut summed_delivery = master.delivery_fee;
    for d in &donors {
        let donor_row = d.source_row.unwrap_or(0);
        sqlx::query(
            r#"UPDATE order_item
               SET order_id = ?, source_row = ?
               WHERE order_id = ?"#,
        )
        .bind(&master.id).bind(donor_row).bind(&d.id)
        .execute(&mut *tx).await?;

        summed_discount += d.discount;
        summed_delivery += d.delivery_fee;

        sqlx::query(
            r#"UPDATE "order" SET
                 merged_into_id = ?, deleted_at = ?, sync_locked = 0, updated_at = ?
               WHERE id = ?"#,
        )
        .bind(&master.id).bind(&now).bind(&now).bind(&d.id)
        .execute(&mut *tx).await?;
    }

    // Recompute master total = subtotal - discount + delivery_fee.
    let subtotal: (i64,) = sqlx::query_as(
        r#"SELECT COALESCE(SUM(quantity * unit_price), 0) FROM order_item WHERE order_id = ?"#,
    ).bind(&master.id).fetch_one(&mut *tx).await?;
    let new_total = (subtotal.0 - summed_discount + summed_delivery).max(0);

    sqlx::query(
        r#"UPDATE "order" SET
             total_amount = ?, discount = ?, delivery_fee = ?, updated_at = ?
           WHERE id = ?"#,
    )
    .bind(new_total).bind(summed_discount).bind(summed_delivery).bind(&now).bind(&master.id)
    .execute(&mut *tx).await?;

    tx.commit().await?;

    Ok(MergeOutcome {
        master_order_id: master.id,
        master_order_number: master.order_number,
        merged_count: donors.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{pool::init_memory_pool, products, customers};

    async fn seed_pc(pool: &SqlitePool) -> (products::Product, customers::Customer) {
        let p = products::create(pool, "เค้กช็อคฟัดจ์", Some("Choco Fudge"), 85).await.unwrap();
        let c = customers::create(pool, "K.Parin").await.unwrap();
        (p, c)
    }

    fn item_row(product_id: &str, quantity: i64, unit_price: i64) -> OrderItemRow {
        OrderItemRow {
            id: format!("oi-{product_id}-{unit_price}-{quantity}"),
            order_id: "o1".into(),
            product_id: product_id.into(),
            quantity,
            unit_price,
            source_row: None,
        }
    }

    #[test]
    fn aggregate_items_collapses_merged_order_into_one_line_per_product() {
        // P'Gig week 30-31/05/26: a merged ×4 order spread across 5 rows —
        // 4 Carrot Cake Cranberry (Loaf) @260 and 1 Carrot Cake Original @230.
        let rows = vec![
            item_row("cranberry", 1, 260),
            item_row("cranberry", 1, 260),
            item_row("cranberry", 1, 260),
            item_row("original", 1, 230),
            item_row("cranberry", 1, 260),
        ];
        let out = aggregate_items(&rows);
        assert_eq!(
            out,
            vec![
                AggregatedItem { product_id: "cranberry".into(), unit_price: 260, quantity: 4 },
                AggregatedItem { product_id: "original".into(), unit_price: 230, quantity: 1 },
            ]
        );
    }

    #[test]
    fn aggregate_items_keeps_same_product_separate_when_price_differs() {
        let rows = vec![item_row("cranberry", 2, 260), item_row("cranberry", 1, 240)];
        let out = aggregate_items(&rows);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], AggregatedItem { product_id: "cranberry".into(), unit_price: 260, quantity: 2 });
        assert_eq!(out[1], AggregatedItem { product_id: "cranberry".into(), unit_price: 240, quantity: 1 });
    }

    #[test]
    fn aggregate_items_preserves_first_seen_order() {
        let rows = vec![item_row("b", 1, 10), item_row("a", 1, 20), item_row("b", 2, 10)];
        let out = aggregate_items(&rows);
        assert_eq!(out.iter().map(|a| a.product_id.as_str()).collect::<Vec<_>>(), vec!["b", "a"]);
        assert_eq!(out[0].quantity, 3);
    }

    #[tokio::test]
    async fn upsert_assigns_stable_order_number_and_replaces_items() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;

        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: Some("Page"),
            delivery_location: Some("X"), notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        assert!(out.was_insert);
        assert_eq!(out.order_number, "Order_30-1");

        // Re-sync with qty 2 -> update, same order_number.
        let mut tx = pool.begin().await.unwrap();
        let out2 = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: Some("Page"),
            delivery_location: Some("X"), notes: Some("packed"),
            total_amount: 170, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 2, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        assert!(!out2.was_insert);
        assert_eq!(out2.order_number, "Order_30-1");

        let (ord, items) = get_with_items(&pool, &out2.order_id).await.unwrap().unwrap();
        assert_eq!(ord.total_amount, 170);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].quantity, 2);
    }

    #[tokio::test]
    async fn mark_printed_persists_across_resync() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        mark_printed(&pool, &out.order_id).await.unwrap();
        let (ord_after_print, _) = get_with_items(&pool, &out.order_id).await.unwrap().unwrap();
        assert!(ord_after_print.printed_at.is_some());
        assert_eq!(ord_after_print.print_count, 1);

        // Re-sync should NOT clear printed_at.
        let mut tx = pool.begin().await.unwrap();
        upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        let (ord_after_resync, _) = get_with_items(&pool, &out.order_id).await.unwrap().unwrap();
        assert!(ord_after_resync.printed_at.is_some());
        assert_eq!(ord_after_resync.print_count, 1);
    }

    #[tokio::test]
    async fn soft_delete_marks_rows_not_in_keep_list() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        for row in [11, 12, 13] {
            let mut tx = pool.begin().await.unwrap();
            upsert_from_source(&mut tx, UpsertOrderInput {
                customer_id: &c.id, channel: None, delivery_location: None, notes: None,
                total_amount: 85, order_date: "2026-05-11",
                source_tab: "Order_30", source_row: row,
                items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
            }).await.unwrap();
            tx.commit().await.unwrap();
        }
        let mut tx = pool.begin().await.unwrap();
        let n = soft_delete_missing_rows(&mut tx, "Order_30", &[11, 13]).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(n, 1);

        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 2);
        let all = list_by_tab(&pool, Some("Order_30"), true, 100).await.unwrap();
        assert_eq!(all.len(), 3);
    }

    #[tokio::test]
    async fn soft_delete_with_empty_keep_list_deletes_all_rows_in_tab() {
        // Regression: when a synced tab loses every order row, keep_rows is
        // empty. The old SQL built `NOT IN (NULL)` which SQLite treats as
        // never-true, so rows stuck around. Empty keep_rows must wipe the tab.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        for row in [11, 12] {
            let mut tx = pool.begin().await.unwrap();
            upsert_from_source(&mut tx, UpsertOrderInput {
                customer_id: &c.id, channel: None, delivery_location: None, notes: None,
                total_amount: 85, order_date: "2026-05-11",
                source_tab: "Order_30", source_row: row,
                items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
            }).await.unwrap();
            tx.commit().await.unwrap();
        }
        let mut tx = pool.begin().await.unwrap();
        let n = soft_delete_missing_rows(&mut tx, "Order_30", &[]).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(n, 2);
        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 0);
    }

    #[tokio::test]
    async fn sync_locked_order_is_not_overwritten_by_upsert_and_is_kept() {
        // When the cashier edits an order locally we set sync_locked = 1. After
        // that flag is on, a re-sync from the sheet must:
        //   1. recognise the row as existing (no insert), but
        //   2. leave items, total, discount, delivery_fee untouched, and
        //   3. NOT soft-delete the row even if the sheet no longer carries it.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;

        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: Some("Page"),
            delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // Cashier edits the order: bump qty and add a delivery fee. We model this
        // here as a direct write — the higher-level update_order command will use
        // the same code path.
        sqlx::query(
            r#"UPDATE "order"
               SET sync_locked = 1, total_amount = 210, delivery_fee = 40,
                   updated_at = ?
               WHERE id = ?"#,
        )
        .bind(now_iso()).bind(&out.order_id)
        .execute(&pool).await.unwrap();
        sqlx::query(r#"DELETE FROM order_item WHERE order_id = ?"#)
            .bind(&out.order_id).execute(&pool).await.unwrap();
        sqlx::query(
            r#"INSERT INTO order_item (id, order_id, product_id, quantity, unit_price)
               VALUES (?, ?, ?, ?, ?)"#,
        )
        .bind(new_id()).bind(&out.order_id).bind(&p.id).bind(2_i64).bind(85_i64)
        .execute(&pool).await.unwrap();

        // A subsequent sync tries to push qty back to 1 — locked row must ignore it.
        let mut tx = pool.begin().await.unwrap();
        let out2 = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: Some("Page"),
            delivery_location: None, notes: Some("from sheet"),
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        assert!(!out2.was_insert, "locked row must be recognised as existing");

        let (ord, items) = get_with_items(&pool, &out.order_id).await.unwrap().unwrap();
        assert_eq!(ord.total_amount, 210, "locked total must not be overwritten");
        assert_eq!(ord.delivery_fee, 40, "locked delivery_fee must not be overwritten");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].quantity, 2, "locked items must not be overwritten");
        assert_eq!(ord.sync_locked, 1);

        // Sheet drops the row entirely: locked row must NOT be soft-deleted.
        let mut tx = pool.begin().await.unwrap();
        let n = soft_delete_missing_rows(&mut tx, "Order_30", &[]).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(n, 0, "locked rows must be excluded from soft-delete");
        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 1, "locked row should still be alive after soft delete");
    }

    #[tokio::test]
    async fn apply_order_edit_replaces_items_and_locks_sync() {
        // The update_order command rebuilds items, recomputes total from
        // subtotal - discount + delivery_fee, and flips sync_locked on.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let p2 = crate::db::products::create(&pool, "ขนมปังกล้วย", None, 60).await.unwrap();

        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        let edit_items = vec![
            EditOrderItem { product_id: p.id.clone(), quantity: 3, unit_price: 85 },
            EditOrderItem { product_id: p2.id.clone(), quantity: 2, unit_price: 60 },
        ];
        apply_order_edit(&pool, &out.order_id, &edit_items, 25, 30).await.unwrap();

        let (ord, items) = get_with_items(&pool, &out.order_id).await.unwrap().unwrap();
        // subtotal = 3*85 + 2*60 = 375. total = 375 - 25 + 30 = 380.
        assert_eq!(ord.total_amount, 380);
        assert_eq!(ord.discount, 25);
        assert_eq!(ord.delivery_fee, 30);
        assert_eq!(ord.sync_locked, 1);
        assert_eq!(items.len(), 2);
    }

    #[tokio::test]
    async fn order_numbers_stay_unique_when_tab_name_contains_dash() {
        // Mimics a real-world tab name like "16-17/05/26". Earlier the seq was
        // parsed out of order_number by INSTR(.., '-') which split at the FIRST
        // dash, returning bogus values and eventually causing UNIQUE collisions.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let tab = "16-17/05/26";
        let mut nums: Vec<String> = Vec::new();
        for row in 11..=20 {
            let mut tx = pool.begin().await.unwrap();
            let out = upsert_from_source(&mut tx, UpsertOrderInput {
                customer_id: &c.id, channel: None, delivery_location: None, notes: None,
                total_amount: 85, order_date: "2026-05-16",
                source_tab: tab, source_row: row,
                items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
            }).await.unwrap();
            tx.commit().await.unwrap();
            nums.push(out.order_number);
        }
        let mut dedup = nums.clone();
        dedup.sort(); dedup.dedup();
        assert_eq!(dedup.len(), nums.len(),
            "order_numbers should all be unique, got: {:?}", nums);
        assert_eq!(nums[0], "16-17/05/26-1");
        assert_eq!(nums[9], "16-17/05/26-10");
    }

    #[tokio::test]
    async fn delete_order_soft_deletes_and_locks_against_resync() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;

        // Insert via the normal sync path so the row mirrors a real sheet row.
        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None,
            delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        delete_order(&pool, &out.order_id).await.unwrap();

        // Hidden by default
        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 0);
        // Visible under include_deleted
        let all = list_by_tab(&pool, Some("Order_30"), true, 100).await.unwrap();
        assert_eq!(all.len(), 1);
        assert!(all[0].deleted_at.is_some());
        assert_eq!(all[0].sync_locked, 1);

        // Re-syncing the same row must NOT resurrect it (sync_locked guards both
        // upsert_from_source and soft_delete_missing_rows).
        let mut tx = pool.begin().await.unwrap();
        upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None,
            delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 0, "deleted+locked row must stay hidden after re-sync");
    }

    #[tokio::test]
    async fn delete_order_rejects_already_deleted() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        delete_order(&pool, &out.order_id).await.unwrap();
        let err = delete_order(&pool, &out.order_id).await.unwrap_err();
        assert!(matches!(err, sqlx::Error::Protocol(_)),
            "expected Protocol error, got {:?}", err);
    }

    #[tokio::test]
    async fn upsert_only_refreshes_items_tagged_with_its_source_row() {
        // Simulates the post-merge state by hand: one order owns items tagged with
        // two different source_rows. Re-running upsert for source_row=11 must only
        // touch items tagged 11 and leave items tagged 12 alone.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;

        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // Hand-insert a second item on the same order tagged with source_row 12.
        sqlx::query(
            r#"INSERT INTO order_item (id, order_id, product_id, quantity, unit_price, source_row)
               VALUES (?, ?, ?, ?, ?, ?)"#,
        )
        .bind(new_id()).bind(&out.order_id).bind(&p.id).bind(3_i64).bind(85_i64).bind(12_i64)
        .execute(&pool).await.unwrap();

        // Re-upsert row 11 with a different quantity — row 12's item must survive.
        let mut tx = pool.begin().await.unwrap();
        upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 170, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 2, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        let items: Vec<(i64, Option<i64>)> = sqlx::query_as(
            r#"SELECT quantity, source_row FROM order_item WHERE order_id = ? ORDER BY source_row"#,
        ).bind(&out.order_id).fetch_all(&pool).await.unwrap();
        assert_eq!(items, vec![(2, Some(11)), (3, Some(12))]);
    }

    #[tokio::test]
    async fn migration_0003_adds_columns_and_backfill_query_runs() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 11,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // The migration's backfill is retroactive — items inserted by code that
        // doesn't yet set source_row will read NULL here. Run the same backfill
        // query that the migration runs to prove the SQL is shaped right.
        sqlx::query(
            r#"UPDATE order_item
                 SET source_row = (
                   SELECT source_row FROM "order" WHERE "order".id = order_item.order_id
                 )
               WHERE source_row IS NULL"#,
        ).execute(&pool).await.unwrap();

        let row: (Option<i64>,) = sqlx::query_as(
            r#"SELECT source_row FROM order_item LIMIT 1"#,
        ).fetch_one(&pool).await.unwrap();
        assert_eq!(row.0, Some(11), "backfill should populate source_row from parent order");

        // Confirm the merged_into_id column exists on "order".
        let _: (Option<String>,) = sqlx::query_as(
            r#"SELECT merged_into_id FROM "order" LIMIT 1"#,
        ).fetch_one(&pool).await.unwrap();
    }

    #[tokio::test]
    async fn merge_two_orders_moves_items_sums_fees_marks_donor() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;

        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 170, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 2, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // Give B a delivery fee so we can confirm the sum.
        sqlx::query(
            r#"UPDATE "order" SET delivery_fee = 40, total_amount = total_amount + 40 WHERE id = ?"#,
        ).bind(&b.order_id).execute(&pool).await.unwrap();

        let out = merge_orders(&pool, &[a.order_id.clone(), b.order_id.clone()]).await.unwrap();

        // Master = lowest source_row (row 4)
        assert_eq!(out.master_order_id, a.order_id);
        assert_eq!(out.merged_count, 1);

        let (master, items) = get_with_items(&pool, &a.order_id).await.unwrap().unwrap();
        assert_eq!(master.delivery_fee, 40);
        assert_eq!(master.discount, 0);
        // 1×85 (row 4) + 2×85 (row 5) + 40 fee = 295
        assert_eq!(master.total_amount, 295);
        assert!(master.merged_into_id.is_none());
        assert_eq!(master.sync_locked, 0, "merge must NOT lock the master");
        assert_eq!(items.len(), 2);

        let donor = sqlx::query_as::<_, OrderRow>(r#"SELECT * FROM "order" WHERE id = ?"#)
            .bind(&b.order_id).fetch_one(&pool).await.unwrap();
        assert_eq!(donor.merged_into_id.as_deref(), Some(a.order_id.as_str()));
        assert!(donor.deleted_at.is_some());
        assert_eq!(donor.sync_locked, 0);
    }

    #[tokio::test]
    async fn merge_rejects_cross_tab() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-18",
            source_tab: "Order_31", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        let err = merge_orders(&pool, &[a.order_id, b.order_id]).await.unwrap_err();
        assert!(matches!(err, sqlx::Error::Protocol(_)),
            "expected Protocol error, got {:?}", err);
    }

    #[tokio::test]
    async fn merge_rejects_locked_donor() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        apply_order_edit(&pool, &b.order_id, &[
            EditOrderItem { product_id: p.id.clone(), quantity: 1, unit_price: 85 },
        ], 0, 0).await.unwrap();
        let err = merge_orders(&pool, &[a.order_id, b.order_id]).await.unwrap_err();
        assert!(matches!(err, sqlx::Error::Protocol(_)),
            "expected Protocol error, got {:?}", err);
    }

    #[tokio::test]
    async fn merge_into_existing_master_succeeds() {
        // After a successful merge, the master order remains a valid merge target
        // — merging another order into it stacks more donors onto the same master.
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let cc = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 6,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // First merge: a becomes master, b is merged away.
        merge_orders(&pool, &[a.order_id.clone(), b.order_id]).await.unwrap();

        // Second merge: a is still master (not merged-away), cc is a fresh donor — must succeed.
        let res = merge_orders(&pool, &[a.order_id.clone(), cc.order_id]).await;
        assert!(res.is_ok(), "merging into an existing master must work");

        // a should still be master after the second merge.
        let (master, _) = get_with_items(&pool, &a.order_id).await.unwrap().unwrap();
        assert!(master.merged_into_id.is_none(), "a must still be master after second merge");
    }

    #[tokio::test]
    async fn merge_rejects_already_merged() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let cc = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 6,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();

        // First merge: a is master, b becomes merged-away.
        merge_orders(&pool, &[a.order_id.clone(), b.order_id.clone()]).await.unwrap();

        // Attempting to merge the already-merged donor (b) again must reject.
        let err = merge_orders(&pool, &[b.order_id.clone(), cc.order_id.clone()])
            .await.unwrap_err();
        assert!(matches!(err, sqlx::Error::Protocol(_)),
            "expected Protocol error, got {:?}", err);
    }

    #[tokio::test]
    async fn list_hides_merged_away_rows_by_default() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        merge_orders(&pool, &[a.order_id.clone(), b.order_id.clone()]).await.unwrap();

        let alive = list_by_tab(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(alive.len(), 1);
        assert_eq!(alive[0].id, a.order_id);

        let all = list_by_tab(&pool, Some("Order_30"), true, 100).await.unwrap();
        assert_eq!(all.len(), 2);
    }

    #[tokio::test]
    async fn soft_delete_missing_rows_skips_merged_away() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        merge_orders(&pool, &[a.order_id.clone(), b.order_id.clone()]).await.unwrap();

        // Sheet sync says "only row 4 still exists". soft_delete_missing_rows must
        // ignore row 5's order shell because it's already merged-away — touching
        // it would re-stamp deleted_at unnecessarily.
        let mut tx = pool.begin().await.unwrap();
        let n = soft_delete_missing_rows(&mut tx, "Order_30", &[4]).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(n, 0);
    }

    /// Insert one synced order carrying `notes`, and return its id.
    async fn seed_order_with_note(
        pool: &SqlitePool,
        customer_id: &str,
        product_id: &str,
        source_row: i64,
        notes: Option<&str>,
    ) -> String {
        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id, channel: None, delivery_location: None, notes,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row,
            items: vec![UpsertOrderItemInput { product_id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        out.order_id
    }

    #[tokio::test]
    async fn untouched_orders_follow_their_note() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        // Real notes carry times and polite particles, so the keyword has to
        // match as a substring, not as the whole note.
        let cold = seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น")).await;
        let cold_with_time = seed_order_with_note(&pool, &c.id, &p.id, 5, Some("ส่งเย็น 10 โมง")).await;
        let unrelated = seed_order_with_note(&pool, &c.id, &p.id, 6, Some("รับเอง")).await;
        let no_note = seed_order_with_note(&pool, &c.id, &p.id, 7, None).await;

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        let flag = |id: &str| list.iter().find(|r| r.id == id).unwrap().open_amount;
        assert!(flag(&cold), "a ส่งเย็น note prints an open-amount QR");
        assert!(flag(&cold_with_time), "surrounding text does not break the match");
        assert!(!flag(&unrelated), "an unrelated note prints the amount");
        assert!(!flag(&no_note), "a missing note prints the amount");

        // The detail view resolves the same way as the list.
        assert!(get_view(&pool, &cold).await.unwrap().unwrap().open_amount);
        assert!(!get_view(&pool, &no_note).await.unwrap().unwrap().open_amount);
    }

    #[tokio::test]
    async fn an_override_beats_the_note_in_both_directions() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        // Shipping turned out to be known despite the note.
        let cold = seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น 10 โมง")).await;
        set_open_amount_override(&pool, &cold, false).await.unwrap();
        // A cold delivery arranged verbally, never written in the sheet.
        let unrelated = seed_order_with_note(&pool, &c.id, &p.id, 5, Some("รับเอง")).await;
        set_open_amount_override(&pool, &unrelated, true).await.unwrap();

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        let flag = |id: &str| list.iter().find(|r| r.id == id).unwrap().open_amount;
        assert!(!flag(&cold), "an explicit off beats a ส่งเย็น note");
        assert!(flag(&unrelated), "an explicit on beats an unrelated note");
        assert!(!get_view(&pool, &cold).await.unwrap().unwrap().open_amount);
        assert!(get_view(&pool, &unrelated).await.unwrap().unwrap().open_amount);
    }

    #[tokio::test]
    async fn a_resync_that_rewrites_the_note_leaves_an_override_intact() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น")).await;
        set_open_amount_override(&pool, &id, false).await.unwrap();

        // The sheet is corrected and the week re-synced: same tab and row, new
        // note. The operator's decision must not be undone.
        seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น 10 โมง")).await;

        let detail = get_view(&pool, &id).await.unwrap().unwrap();
        assert_eq!(detail.notes.as_deref(), Some("ส่งเย็น 10 โมง"), "sync did refresh the note");
        assert!(!detail.open_amount, "but the override still wins");
    }

    #[tokio::test]
    async fn flipping_back_to_agree_with_the_note_still_writes_an_explicit_value() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น")).await;
        set_open_amount_override(&pool, &id, false).await.unwrap();
        set_open_amount_override(&pool, &id, true).await.unwrap();

        let row = sqlx::query_as::<_, OrderRow>(r#"SELECT * FROM "order" WHERE id = ?"#)
            .bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(row.open_amount_override, Some(1), "does not fall back to NULL");
    }

    /// Turn a seeded order into a สมพร one carrying the feed's Open-amount
    /// flag, as สมพร sync records it.
    async fn make_somporn(pool: &SqlitePool, id: &str, source_open_amount: i64) {
        let mut tx = pool.begin().await.unwrap();
        set_source_fields(&mut tx, id, SourceFields {
            source: OrderSource::Somporn, discount: None, delivery_fee: None,
            source_open_amount: Some(source_open_amount),
        }).await.unwrap();
        tx.commit().await.unwrap();
    }

    #[tokio::test]
    async fn a_locked_order_still_records_its_source_but_keeps_its_edited_money() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        let items = vec![EditOrderItem { product_id: p.id.clone(), quantity: 1, unit_price: 85 }];
        apply_order_edit(&pool, &id, &items, 5, 20).await.unwrap(); // locks it

        let mut tx = pool.begin().await.unwrap();
        set_source_fields(&mut tx, &id, SourceFields {
            source: OrderSource::Somporn,
            discount: Some(10),
            delivery_fee: Some(40),
            source_open_amount: Some(1),
        }).await.unwrap();
        tx.commit().await.unwrap();

        let row = get_with_items(&pool, &id).await.unwrap().unwrap().0;
        assert_eq!(row.sync_locked, 1);
        assert_eq!(row.source, OrderSource::Somporn, "provenance is a fact, not an edit");
        assert_eq!(row.source_open_amount, Some(1));
        assert_eq!((row.discount, row.delivery_fee), (5, 20), "the cashier's money edit stands");
    }

    #[tokio::test]
    async fn orders_written_by_sheet_sync_read_back_as_sheet_orders() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;

        let row = sqlx::query_as::<_, OrderRow>(r#"SELECT * FROM "order" WHERE id = ?"#)
            .bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(row.source, OrderSource::Sheet);
        assert_eq!(row.source_open_amount, None);
    }

    #[tokio::test]
    async fn a_somporn_order_flagged_open_by_the_feed_is_open_amount_whatever_the_note_or_override() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        set_open_amount_override(&pool, &id, false).await.unwrap();
        make_somporn(&pool, &id, 1).await;

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert!(list.iter().find(|r| r.id == id).unwrap().open_amount);
        assert!(get_view(&pool, &id).await.unwrap().unwrap().open_amount);
    }

    #[tokio::test]
    async fn a_somporn_order_with_a_known_fee_is_not_open_amount_whatever_the_note_or_override() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        // Note alone says ส่งเย็น.
        let by_note = seed_order_with_note(&pool, &c.id, &p.id, 4, Some("ส่งเย็น 10 โมง")).await;
        make_somporn(&pool, &by_note, 0).await;
        // Override alone says on.
        let by_override = seed_order_with_note(&pool, &c.id, &p.id, 5, None).await;
        set_open_amount_override(&pool, &by_override, true).await.unwrap();
        make_somporn(&pool, &by_override, 0).await;

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        let flag = |id: &str| list.iter().find(|r| r.id == id).unwrap().open_amount;
        assert!(!flag(&by_note), "a ส่งเย็น note does not drive a สมพร order");
        assert!(!flag(&by_override), "the operator override does not drive a สมพร order");
        assert!(!get_view(&pool, &by_note).await.unwrap().unwrap().open_amount);
        assert!(!get_view(&pool, &by_override).await.unwrap().unwrap().open_amount);
    }

    #[tokio::test]
    async fn views_report_each_orders_source() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let sheet = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        let somporn = seed_order_with_note(&pool, &c.id, &p.id, 5, None).await;
        make_somporn(&pool, &somporn, 0).await;

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        let source = |id: &str| list.iter().find(|r| r.id == id).unwrap().source;
        assert_eq!(source(&sheet), OrderSource::Sheet);
        assert_eq!(source(&somporn), OrderSource::Somporn);
        assert_eq!(get_view(&pool, &sheet).await.unwrap().unwrap().source, OrderSource::Sheet);
        assert_eq!(get_view(&pool, &somporn).await.unwrap().unwrap().source, OrderSource::Somporn);

        // It crosses IPC as a lowercase string.
        let json = serde_json::to_value(get_view(&pool, &somporn).await.unwrap().unwrap()).unwrap();
        assert_eq!(json["source"], "somporn");
    }

    #[tokio::test]
    async fn setting_the_override_on_an_unknown_order_is_an_error() {
        let pool = init_memory_pool().await.unwrap();
        // Silently succeeding would leave the Switch showing a state nothing
        // was written for, until the next refresh moved it back.
        let err = set_open_amount_override(&pool, "no-such-order", true).await;
        assert!(matches!(err, Err(sqlx::Error::RowNotFound)));
    }

    #[tokio::test]
    async fn receipt_only_defaults_off_and_changes_only_the_order_it_is_set_on() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let sheet = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        let somporn = seed_order_with_note(&pool, &c.id, &p.id, 5, None).await;
        make_somporn(&pool, &somporn, 0).await;

        for (target, other) in [(&sheet, &somporn), (&somporn, &sheet)] {
            for on in [true, false] {
                set_receipt_only(&pool, target, on).await.unwrap();
                let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
                let flag = |id: &str| list.iter().find(|r| r.id == id).unwrap().receipt_only;
                assert_eq!(flag(target), on);
                assert!(!flag(other));
            }
        }
    }

    #[tokio::test]
    async fn receipt_only_survives_a_resync() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let sheet = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        let somporn = seed_order_with_note(&pool, &c.id, &p.id, 5, None).await;
        make_somporn(&pool, &somporn, 0).await;
        set_receipt_only(&pool, &sheet, true).await.unwrap();
        set_receipt_only(&pool, &somporn, true).await.unwrap();

        seed_order_with_note(&pool, &c.id, &p.id, 4, Some("แก้ไข")).await;
        seed_order_with_note(&pool, &c.id, &p.id, 5, Some("แก้ไข")).await;
        make_somporn(&pool, &somporn, 1).await;

        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(list.len(), 2);
        for row in list {
            assert_eq!(row.notes.as_deref(), Some("แก้ไข"), "sync did rewrite the order");
            assert!(row.receipt_only);
        }
    }

    #[tokio::test]
    async fn setting_receipt_only_on_an_unknown_order_is_an_error() {
        let pool = init_memory_pool().await.unwrap();
        let err = set_receipt_only(&pool, "no-such-order", true).await;
        assert!(matches!(err, Err(sqlx::Error::RowNotFound)));
    }

    #[tokio::test]
    async fn views_enrich_with_customer_summary_and_merge_info() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let mut tx = pool.begin().await.unwrap();
        // Master with two same-product rows; after a donor merges in (its one
        // row moves onto the master) the summary must collapse all three into
        // one "name×3" entry.
        let a = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 170, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 4,
            items: vec![
                UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 },
                UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 },
            ],
        }).await.unwrap();
        let b = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes: None,
            total_amount: 85, order_date: "2026-05-11",
            source_tab: "Order_30", source_row: 5,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 1, unit_price: 85 }],
        }).await.unwrap();
        tx.commit().await.unwrap();
        merge_orders(&pool, &[a.order_id.clone(), b.order_id.clone()]).await.unwrap();

        // Default list shows the master only, enriched.
        let list = list_view(&pool, Some("Order_30"), false, 100).await.unwrap();
        assert_eq!(list.len(), 1);
        let master = &list[0];
        assert_eq!(master.id, a.order_id);
        assert_eq!(master.customer_name, "K.Parin");
        assert_eq!(master.items_summary, "เค้กช็อคฟัดจ์×3");
        assert_eq!(master.merged_from_count, 1, "one donor merged into the master");
        assert!(master.merged_into_order_number.is_none());

        // The donor, fetched directly, points back at the master's order number;
        // its items have moved onto the master, so it carries none.
        let donor = get_view(&pool, &b.order_id).await.unwrap().unwrap();
        assert_eq!(donor.merged_into_order_number.as_deref(), Some(master.order_number.as_str()));
        assert!(donor.items.is_empty());
    }

    /// Everything an operator could see of one order, for "the write left it
    /// untouched" assertions.
    async fn snapshot(pool: &SqlitePool, id: &str) -> serde_json::Value {
        serde_json::to_value(get_view(pool, id).await.unwrap().unwrap()).unwrap()
    }

    fn is_managed_in_somporn(err: &sqlx::Error) -> bool {
        err.to_string().contains("managed in สมพร")
    }

    #[tokio::test]
    async fn editing_a_somporn_order_is_refused_and_leaves_it_unchanged() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        make_somporn(&pool, &id, 0).await;
        let before = snapshot(&pool, &id).await;

        let items = vec![EditOrderItem { product_id: p.id.clone(), quantity: 5, unit_price: 99 }];
        let err = apply_order_edit(&pool, &id, &items, 10, 40).await.unwrap_err();

        assert!(is_managed_in_somporn(&err), "got: {err}");
        assert_eq!(snapshot(&pool, &id).await, before);
    }

    #[tokio::test]
    async fn setting_open_amount_on_a_somporn_order_is_refused_and_leaves_it_unchanged() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        let id = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        make_somporn(&pool, &id, 0).await;
        let before = snapshot(&pool, &id).await;

        let err = set_open_amount_override(&pool, &id, true).await.unwrap_err();

        assert!(is_managed_in_somporn(&err), "got: {err}");
        assert_eq!(snapshot(&pool, &id).await, before);
        let row = sqlx::query_as::<_, OrderRow>(r#"SELECT * FROM "order" WHERE id = ?"#)
            .bind(&id).fetch_one(&pool).await.unwrap();
        assert_eq!(row.open_amount_override, None);
    }

    #[tokio::test]
    async fn merging_with_a_somporn_order_is_refused_whether_it_would_be_target_or_donor() {
        let pool = init_memory_pool().await.unwrap();
        let (p, c) = seed_pc(&pool).await;
        // The lowest source_row becomes the master, so row 4 is the target.
        let somporn_target = seed_order_with_note(&pool, &c.id, &p.id, 4, None).await;
        let sheet_donor = seed_order_with_note(&pool, &c.id, &p.id, 5, None).await;
        let sheet_target = seed_order_with_note(&pool, &c.id, &p.id, 6, None).await;
        let somporn_donor = seed_order_with_note(&pool, &c.id, &p.id, 7, None).await;
        make_somporn(&pool, &somporn_target, 0).await;
        make_somporn(&pool, &somporn_donor, 0).await;

        for pair in [[&somporn_target, &sheet_donor], [&sheet_target, &somporn_donor]] {
            let before = [snapshot(&pool, pair[0]).await, snapshot(&pool, pair[1]).await];

            let err = merge_orders(&pool, &[pair[0].clone(), pair[1].clone()]).await.unwrap_err();

            assert!(is_managed_in_somporn(&err), "got: {err}");
            let after = [snapshot(&pool, pair[0]).await, snapshot(&pool, pair[1]).await];
            assert_eq!(after, before);
        }
    }
}
