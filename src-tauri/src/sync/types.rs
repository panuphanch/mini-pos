use crate::order_source::OrderSource;
use crate::sheets::parser::{MenuRow, ParsedOrder};
use serde::{Deserialize, Serialize};

/// One week of orders from an Order source, already fetched and parsed. The
/// engine reconciles and writes this without knowing where it came from.
#[derive(Debug, Clone)]
pub struct SyncSnapshot {
    /// Recorded on every order written from this snapshot (`order.source`).
    pub source: OrderSource,
    /// Key the orders are stored under (`order.source_tab`), e.g. `Order_47`.
    pub source_tab: String,
    /// `YYYY-MM-DD`, used as each order's date.
    pub week_start_date: String,
    /// Menu names with prices. Index N pairs positionally with `order_columns[N]`.
    pub menu: Vec<MenuRow>,
    /// Menu names as the orders' items reference them.
    pub order_columns: Vec<String>,
    pub orders: Vec<ParsedOrder>,
    pub parse_errors: Vec<String>,
    /// Rows the source still holds but that failed to parse (reported in
    /// `parse_errors`). They are left exactly as they are in the database:
    /// never written, and never soft-deleted as if cancelled.
    pub held_rows: Vec<i64>,
}

/// Source-specific behaviour the caller turns on per call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncOptions {
    /// Drop rows and menu names on the per-tab ignore lists.
    pub apply_ignore_lists: bool,
    /// Surface a known alias whose source price differs from its product's
    /// price, and block apply until the cashier resolves it.
    pub detect_price_drift: bool,
}

impl SyncOptions {
    /// The Google Sheet source: ignore lists and price drift both on.
    pub fn sheet() -> Self {
        Self { apply_ignore_lists: true, detect_price_drift: true }
    }

    /// สมพร's feed: it owns every price, so there is no drift to surface, and
    /// there are no ignore lists.
    pub fn somporn() -> Self {
        Self { apply_ignore_lists: false, detect_price_drift: false }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownMenu {
    pub alias: String,
    pub suggested_price: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCustomer {
    pub alias: String,
}

/// A menu column header that already resolves to a product, but whose price on
/// the sheet this week disagrees with the bound product's price. The wife reuses
/// short headers across weeks; when she repoints one at a repriced or different
/// cake, the stale alias would otherwise apply the old price silently. We surface
/// the conflict so the cashier must decide rather than letting it slip through.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriftedMenu {
    pub alias: String,
    pub product_id: String,
    pub product_name_th: String,
    pub product_name_en: Option<String>,
    pub current_price: i64,
    pub sheet_price: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncPreview {
    pub tab: String,
    pub week_start_date: String,
    pub unknown_menus: Vec<UnknownMenu>,
    pub drifted_menus: Vec<DriftedMenu>,
    pub unknown_customers: Vec<UnknownCustomer>,
    pub parsed_orders: Vec<ParsedOrder>,
    pub will_insert: i64,
    pub will_update: i64,
    pub will_soft_delete: i64,
    pub parse_errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MenuMappingChoice {
    // `rename_all` on an externally-tagged enum only renames the variant tag
    // (Existing → "existing"), NOT the inner struct-variant fields. So each
    // variant needs its own `rename_all` for camelCase field names to work
    // over the Tauri/JSON boundary.
    #[serde(rename_all = "camelCase")]
    Existing { product_id: String },
    #[serde(rename_all = "camelCase")]
    Create { name_th: String, name_en: Option<String>, selling_price: i64 },
    // Resolution for a drifted alias: keep the same product but adopt the
    // sheet's new price, updating the product so future weeks stay aligned.
    #[serde(rename_all = "camelCase")]
    UpdatePrice { product_id: String, selling_price: i64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CustomerMappingChoice {
    #[serde(rename_all = "camelCase")]
    Existing { customer_id: String },
    #[serde(rename_all = "camelCase")]
    Create { name: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncMappings {
    pub menu: Vec<(String, MenuMappingChoice)>,
    pub customer: Vec<(String, CustomerMappingChoice)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub tab: String,
    pub rows_added: i64,
    pub rows_updated: i64,
    pub rows_soft_deleted: i64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Locks in the JSON shape the TypeScript layer relies on, so a future
    /// refactor of the Rust enum can't silently change the wire format.
    #[test]
    fn menu_mapping_create_uses_camel_case_field_names() {
        let json = serde_json::json!({
            "create": {
                "nameTh": "มัทฉะเลเยอร์",
                "nameEn": null,
                "sellingPrice": 165,
            }
        });
        let decoded: MenuMappingChoice = serde_json::from_value(json.clone()).unwrap();
        match decoded {
            MenuMappingChoice::Create { name_th, name_en, selling_price } => {
                assert_eq!(name_th, "มัทฉะเลเยอร์");
                assert_eq!(name_en, None);
                assert_eq!(selling_price, 165);
            }
            other => panic!("expected Create, got {:?}", other),
        }
        // And round-trip back to the same JSON shape.
        let encoded = serde_json::to_value(&MenuMappingChoice::Create {
            name_th: "มัทฉะเลเยอร์".into(),
            name_en: None,
            selling_price: 165,
        }).unwrap();
        assert_eq!(encoded, json);
    }

    #[test]
    fn menu_mapping_update_price_uses_camel_case() {
        let json = serde_json::json!({
            "updatePrice": { "productId": "abc", "sellingPrice": 115 }
        });
        let decoded: MenuMappingChoice = serde_json::from_value(json.clone()).unwrap();
        match decoded {
            MenuMappingChoice::UpdatePrice { product_id, selling_price } => {
                assert_eq!(product_id, "abc");
                assert_eq!(selling_price, 115);
            }
            other => panic!("expected UpdatePrice, got {:?}", other),
        }
        // Round-trip back to the same JSON shape the TS layer sends.
        let encoded = serde_json::to_value(&MenuMappingChoice::UpdatePrice {
            product_id: "abc".into(),
            selling_price: 115,
        }).unwrap();
        assert_eq!(encoded, json);
    }

    #[test]
    fn menu_mapping_existing_uses_camel_case() {
        let json = serde_json::json!({ "existing": { "productId": "abc" } });
        let decoded: MenuMappingChoice = serde_json::from_value(json).unwrap();
        match decoded {
            MenuMappingChoice::Existing { product_id } => assert_eq!(product_id, "abc"),
            other => panic!("expected Existing, got {:?}", other),
        }
    }

    #[test]
    fn customer_mapping_uses_camel_case() {
        let json = serde_json::json!({ "existing": { "customerId": "xyz" } });
        let decoded: CustomerMappingChoice = serde_json::from_value(json).unwrap();
        match decoded {
            CustomerMappingChoice::Existing { customer_id } => assert_eq!(customer_id, "xyz"),
            other => panic!("expected Existing, got {:?}", other),
        }
    }
}
