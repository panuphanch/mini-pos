use crate::db::{customers, orders, products};
use crate::printer::network;
use crate::printer::receipt::{build_receipt, DiscountType, PrinterConfig, ReceiptData, ReceiptItem};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;
use tauri::State;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderEditItem {
    pub product_id: String,
    pub quantity: i64,
    pub unit_price: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderEditPayload {
    pub items: Vec<OrderEditItem>,
    pub discount: i64,
    pub delivery_fee: i64,
}

#[tauri::command]
pub async fn list_orders(
    state: State<'_, AppState>,
    tab: Option<String>,
    include_deleted: Option<bool>,
    limit: Option<i64>,
) -> Result<Vec<orders::OrderListRow>, String> {
    orders::list_view(
        &state.db, tab.as_deref(), include_deleted.unwrap_or(false), limit.unwrap_or(200),
    ).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_order(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<orders::OrderDetail>, String> {
    orders::get_view(&state.db, &id).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn update_order(
    state: State<'_, AppState>,
    id: String,
    payload: OrderEditPayload,
) -> Result<(), String> {
    let items: Vec<orders::EditOrderItem> = payload.items.into_iter().map(|it| {
        orders::EditOrderItem {
            product_id: it.product_id, quantity: it.quantity, unit_price: it.unit_price,
        }
    }).collect();
    orders::apply_order_edit(&state.db, &id, &items, payload.discount, payload.delivery_fee)
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn print_order(
    state: State<'_, AppState>,
    id: String,
) -> Result<String, String> {
    let config = state.config().await;
    let receipt = receipt_for_order(&state.db, &id).await?;
    let printer = PrinterConfig::from(&config);
    let bytes = build_receipt(&receipt, &printer)
        .map_err(|e| format!("Build receipt: {}", e))?;
    network::send_to_printer(&printer.ip, &bytes)
        .map_err(|e| format!("Print: {}", e))?;
    orders::mark_printed(&state.db, &id).await.map_err(|e| e.to_string())?;
    Ok("Printed".into())
}

/// What a stored order prints: its items, money figures and which QR it gets.
async fn receipt_for_order(pool: &SqlitePool, id: &str) -> Result<ReceiptData, String> {
    let Some((order, items)) = orders::get_with_items(pool, id).await
        .map_err(|e| e.to_string())? else {
        return Err(format!("Order {} not found", id));
    };
    let cust_name = customers::get_by_id(pool, &order.customer_id).await
        .map_err(|e| e.to_string())?
        .map(|c| c.name).unwrap_or_else(|| "(unknown)".into());

    // Collapse identical products (same product + unit price) into one receipt
    // line with summed quantity. A merged order keeps one order_item row per
    // source sheet row, so the same product can appear several times; the
    // receipt should print "Carrot Cake×4", not four "Carrot Cake×1". Raw rows
    // stay untouched in the DB for sync/edit.
    let aggregated = orders::aggregate_items(&items);
    let mut receipt_items = Vec::with_capacity(aggregated.len());
    for it in aggregated {
        let p = products::get_by_id(pool, &it.product_id).await
            .map_err(|e| e.to_string())?;
        let name = p.map(|p| p.name_th).unwrap_or_else(|| "(deleted)".into());
        receipt_items.push(ReceiptItem {
            name, quantity: it.quantity as f64, price: it.unit_price as f64,
        });
    }

    Ok(ReceiptData {
        customer_name: cust_name,
        items: receipt_items,
        // A stored order's discount is always a baht amount — every writer
        // subtracts it straight off the subtotal (apply_order_edit, merge,
        // สมพร sync). "None" here dropped it from the receipt *and* the QR.
        discount_type: DiscountType::Fixed,
        discount: order.discount as f64,
        delivery_fee: order.delivery_fee as f64,
        // Resolved here rather than passed in, so print_order can't be handed a
        // value the operator has since changed on the Orders page.
        open_amount: order.open_amount(),
        receipt_only: order.receipt_only(),
    })
}

/// Record the operator's open-amount decision for one order. Always writes an
/// explicit value — see [`orders::set_open_amount_override`].
#[tauri::command]
pub async fn set_order_open_amount(
    state: State<'_, AppState>,
    id: String,
    open_amount: bool,
) -> Result<(), String> {
    orders::set_open_amount_override(&state.db, &id, open_amount)
        .await.map_err(|e| e.to_string())
}

/// Choose what Print produces for one order: a ใบเสร็จ (no QR) or a บิล.
#[tauri::command]
pub async fn set_order_receipt_only(
    state: State<'_, AppState>,
    id: String,
    receipt_only: bool,
) -> Result<(), String> {
    orders::set_receipt_only(&state.db, &id, receipt_only)
        .await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn delete_order(
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    orders::delete_order(&state.db, &id).await.map_err(|e| e.to_string())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeResult {
    pub master_order_id: String,
    pub master_order_number: String,
    pub merged_count: usize,
}

#[tauri::command]
pub async fn merge_orders(
    state: State<'_, AppState>,
    order_ids: Vec<String>,
) -> Result<MergeResult, String> {
    let out = orders::merge_orders(&state.db, &order_ids).await.map_err(|e| e.to_string())?;
    Ok(MergeResult {
        master_order_id: out.master_order_id,
        master_order_number: out.master_order_number,
        merged_count: out.merged_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::orders::{set_source_fields, upsert_from_source, SourceFields, UpsertOrderInput, UpsertOrderItemInput};
    use crate::order_source::OrderSource;
    use crate::db::pool::init_memory_pool;
    use crate::printer::promptpay::{generate_promptpay_qr, AccountType};

    fn printer() -> PrinterConfig {
        PrinterConfig {
            ip: "127.0.0.1".into(),
            paper_width: 80,
            shop_name: "Granny's".into(),
            shop_phone: "02-000-0000".into(),
            shop_line: "@grannys".into(),
            qr_text: "Scan to Pay".into(),
            qr_code_type: "phone".into(),
            qr_code_value: "0898350889".into(),
            thank_you_message: "ขอบคุณค่ะ".into(),
        }
    }

    fn contains(haystack: &[u8], needle: &[u8]) -> bool {
        haystack.windows(needle.len()).any(|w| w == needle)
    }

    /// Seed a 2 × 85 order (total 170, no fee) carrying `notes`, recorded as a
    /// สมพร order with the feed's Open-amount flag.
    async fn seed_somporn_order(pool: &SqlitePool, row: i64, notes: Option<&str>, open: i64) -> String {
        let p = products::create(pool, &format!("เค้ก{row}"), None, 85).await.unwrap();
        let c = customers::create(pool, &format!("K.{row}")).await.unwrap();
        let mut tx = pool.begin().await.unwrap();
        let out = upsert_from_source(&mut tx, UpsertOrderInput {
            customer_id: &c.id, channel: None, delivery_location: None, notes,
            total_amount: 170, order_date: "2026-11-23",
            source_tab: "somporn:2026-W48", source_row: row,
            items: vec![UpsertOrderItemInput { product_id: &p.id, quantity: 2, unit_price: 85 }],
        }).await.unwrap();
        set_source_fields(&mut tx, &out.order_id, SourceFields {
            source: OrderSource::Somporn, discount: None, delivery_fee: None, source_open_amount: Some(open),
        }).await.unwrap();
        tx.commit().await.unwrap();
        out.order_id
    }

    async fn printed(pool: &SqlitePool, id: &str) -> Vec<u8> {
        let receipt = receipt_for_order(pool, id).await.unwrap();
        build_receipt(&receipt, &printer()).unwrap()
    }

    fn open_qr() -> String {
        generate_promptpay_qr(AccountType::Phone, "0898350889", 0.0, true)
    }

    fn fixed_qr(total: f64) -> String {
        generate_promptpay_qr(AccountType::Phone, "0898350889", total, false)
    }

    #[tokio::test]
    async fn a_somporn_order_with_an_unknown_fee_prints_an_open_amount_qr() {
        let pool = init_memory_pool().await.unwrap();
        // No ส่งเย็น note: the feed's flag alone decides.
        let id = seed_somporn_order(&pool, 1, None, 1).await;

        let bytes = printed(&pool, &id).await;
        assert!(contains(&bytes, open_qr().as_bytes()));
        assert!(!contains(&bytes, fixed_qr(170.0).as_bytes()));
    }

    #[tokio::test]
    async fn a_somporn_order_with_a_known_fee_prints_the_fixed_amount_even_with_a_cold_note() {
        let pool = init_memory_pool().await.unwrap();
        let id = seed_somporn_order(&pool, 2, Some("ส่งเย็น"), 0).await;

        let bytes = printed(&pool, &id).await;
        assert!(contains(&bytes, fixed_qr(170.0).as_bytes()));
        assert!(!contains(&bytes, open_qr().as_bytes()));
    }

    /// Regression: print_order hardcoded discount_type "none", so a discounted
    /// order printed no Discount line and its QR asked for the full price.
    #[tokio::test]
    async fn a_discounted_order_prints_a_qr_for_the_discounted_total() {
        let pool = init_memory_pool().await.unwrap();
        let id = seed_somporn_order(&pool, 3, None, 0).await;
        sqlx::query(r#"UPDATE "order" SET discount = 20, total_amount = 150 WHERE id = ?"#)
            .bind(&id).execute(&pool).await.unwrap();

        let bytes = printed(&pool, &id).await;
        assert!(contains(&bytes, fixed_qr(150.0).as_bytes()));
        assert!(!contains(&bytes, fixed_qr(170.0).as_bytes()));
    }

    #[tokio::test]
    async fn print_follows_the_orders_current_receipt_only_choice() {
        let pool = init_memory_pool().await.unwrap();
        let id = seed_somporn_order(&pool, 4, None, 0).await;
        let bill = printed(&pool, &id).await;
        assert!(contains(&bill, fixed_qr(170.0).as_bytes()));

        orders::set_receipt_only(&pool, &id, true).await.unwrap();
        assert!(!contains(&printed(&pool, &id).await, fixed_qr(170.0).as_bytes()));

        orders::set_receipt_only(&pool, &id, false).await.unwrap();
        assert_eq!(printed(&pool, &id).await, bill);
    }

    #[tokio::test]
    async fn an_unknown_order_has_no_receipt() {
        let pool = init_memory_pool().await.unwrap();
        assert!(receipt_for_order(&pool, "no-such-order").await.is_err());
    }
}
