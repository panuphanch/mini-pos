// === Config (mirror of Rust AppConfig with camelCase serde) ===

export type TabStrategy =
  | 'latest'
  | 'currentWeek'
  | { pinned: string };

export interface AppConfig {
  printerIp: string;
  paperWidth: number;
  spreadsheetId: string;
  serviceAccountPath: string;
  defaultTabStrategy: TabStrategy;
  orderSource: OrderSource;
  sompornFeedUrl: string;
  sompornFeedToken: string;
  shopName: string;
  shopPhone: string;
  shopLine: string;
  promptpayType: string;        // "phone" | "id_card"
  promptpayValue: string;
  thankYouMessage: string;
}

// === สมพร feed (mirror of src-tauri/src/somporn) ===

/** One Weekly Menu from the feed; dates are YYYY-MM-DD. */
export interface FeedBatch {
  id: string;
  name: string; // ISO week, e.g. "2026-W47"
  deliveryStartDate: string;
  deliveryEndDate: string;
}

/** Rust `SompornError`, serialized with a `kind` tag. */
export type SompornError =
  | { kind: 'notConfigured' }
  | { kind: 'unauthorized' }
  | { kind: 'notFound' }
  | { kind: 'network'; message: string }
  | { kind: 'server'; status: number }
  | { kind: 'badResponse'; message: string };

// === Catalog ===

export interface ProductLite {
  id: string;
  nameTh: string;
  nameEn: string | null;
  sellingPrice: number;
}

export interface CustomerLite {
  id: string;
  name: string;
  nickname: string | null;
}

// === Orders ===

/** Mirrors Rust `OrderSource` (serde lowercase). */
export type OrderSource = 'sheet' | 'somporn';

export interface OrderListRow {
  id: string;
  orderNumber: string;
  customerName: string;
  channel: string | null;
  deliveryLocation: string | null;
  totalAmount: number;
  sourceTab: string | null;
  sourceRow: number | null;
  printedAt: string | null;
  printCount: number;
  deletedAt: string | null;
  orderDate: string;
  notes: string | null;
  itemsSummary: string;
  syncLocked: boolean;
  mergedIntoId: string | null;
  mergedIntoOrderNumber: string | null;
  mergedFromCount: number;
  /**
   * Resolved backend-side. สมพร orders: the feed's flag only. Sheet orders:
   * operator override if set, else the note's ส่งเย็น.
   */
  openAmount: boolean;
  /** Print produces a ใบเสร็จ (no QR) instead of a บิล. */
  receiptOnly: boolean;
  /** Which Order source wrote this order; สมพร orders are read-only here. */
  source: OrderSource;
}

export interface OrderDetailItem {
  productId: string;
  nameTh: string;
  quantity: number;
  unitPrice: number;
}

export interface OrderDetail {
  id: string;
  orderNumber: string;
  customerName: string;
  channel: string | null;
  deliveryLocation: string | null;
  notes: string | null;
  status: string;
  totalAmount: number;
  discount: number;
  deliveryFee: number;
  orderDate: string;
  sourceTab: string | null;
  sourceRow: number | null;
  printedAt: string | null;
  printCount: number;
  deletedAt: string | null;
  syncLocked: boolean;
  items: OrderDetailItem[];
  mergedIntoId: string | null;
  mergedIntoOrderNumber: string | null;
  mergedFromCount: number;
  /**
   * Resolved backend-side. สมพร orders: the feed's flag only. Sheet orders:
   * operator override if set, else the note's ส่งเย็น.
   */
  openAmount: boolean;
  /** Which Order source wrote this order; สมพร orders are read-only here. */
  source: OrderSource;
}

export interface MergeResult {
  masterOrderId: string;
  masterOrderNumber: string;
  mergedCount: number;
}

export interface OrderEditItem {
  productId: string;
  quantity: number;
  unitPrice: number;
}

export interface OrderEditPayload {
  items: OrderEditItem[];
  discount: number;
  deliveryFee: number;
}

// === Sync ===

export interface UnknownMenu {
  alias: string;
  suggestedPrice: number;
}

export interface UnknownCustomer {
  alias: string;
}

export interface DriftedMenu {
  alias: string;
  productId: string;
  productNameTh: string;
  productNameEn: string | null;
  currentPrice: number;
  sheetPrice: number;
}

export interface ParsedOrderItem {
  menuName: string;
  quantity: number;
  /** Whole baht; set only by a source that prices each line (สมพร). */
  unitPrice?: number | null;
}

export interface ParsedOrder {
  sourceRow: number;
  channel: string | null;
  customer: string;
  deliveryLocation: string | null;
  notes: string | null;
  items: ParsedOrderItem[];
  // Set only by a source that owns its money and dates (สมพร); null for Sheet.
  date?: string | null;
  money?: OrderMoney | null;
}

/** An order's money beyond its items, from a source that owns it. */
export interface OrderMoney {
  /** Whole baht. */
  discount: number;
  /** Whole baht; null = Open amount (fee still unknown). */
  deliveryFee: number | null;
}

export interface SyncPreview {
  tab: string;
  weekStartDate: string;
  unknownMenus: UnknownMenu[];
  driftedMenus: DriftedMenu[];
  unknownCustomers: UnknownCustomer[];
  parsedOrders: ParsedOrder[];
  willInsert: number;
  willUpdate: number;
  willSoftDelete: number;
  parseErrors: string[];
}

export type MenuMappingChoice =
  | { existing: { productId: string } }
  | { create: { nameTh: string; nameEn: string | null; sellingPrice: number } }
  | { updatePrice: { productId: string; sellingPrice: number } };

export type CustomerMappingChoice =
  | { existing: { customerId: string } }
  | { create: { name: string } };

export interface SyncMappings {
  menu: Array<[string, MenuMappingChoice]>;
  customer: Array<[string, CustomerMappingChoice]>;
}

export interface SyncResult {
  tab: string;
  rowsAdded: number;
  rowsUpdated: number;
  rowsSoftDeleted: number;
}

// === Receipt (existing) ===

export interface ReceiptItem {
  name: string;
  quantity: number;
  price: number;
}

export interface ReceiptData {
  customerName: string;
  items: ReceiptItem[];
  /** Mirrors Rust `DiscountType` (serde lowercase); any other string fails to deserialise. */
  discountType: 'none' | 'percentage' | 'fixed';
  discount: number;
  deliveryFee: number;
  /** Print a QR with no amount so the customer types the figure in themselves. */
  openAmount: boolean;
  /** Print a ใบเสร็จ: the same slip without the PromptPay QR and its caption. */
  receiptOnly: boolean;
}

// === POSPage cart ===

export interface CartItem {
  product: ProductLite;
  quantity: number;
}

// === Cross-check (transitional; mirror of src-tauri/src/crosscheck) ===
// Delete with the Cross-check once the Owner is off the Sheet.

export type CrossCheckSide = 'sheet' | 'somporn' | 'both';

export interface CrossItem {
  name: string;
  qty: number;
}

/** One order on one side; `date` is null on the Sheet (no per-order date). */
export interface CrossOrder {
  sourceRow: number;
  customer: string;
  date: string | null;
  items: CrossItem[];
}

export interface ItemDiff {
  name: string;
  sheetQty: number;
  sompornQty: number;
}

/** Whole baht each side; for the delivery fee, null = Open amount. */
export interface MoneyDiff {
  sheet: number | null;
  somporn: number | null;
}

export interface PairedOrder {
  customer: string;
  date: string | null;
  sheetRow: number;
  sompornRow: number;
  itemDiffs: ItemDiff[];
  /** False when the Sheet row was never synced: money isn't compared. */
  sheetMoneyKnown: boolean;
  discountDiff: MoneyDiff | null;
  deliveryFeeDiff: MoneyDiff | null;
}

export interface UnknownAlias {
  alias: string;
  side: CrossCheckSide;
}

export interface CrossCheckReport {
  batchName: string;
  expectedTab: string;
  tabFound: boolean;
  paired: PairedOrder[];
  sheetOnly: CrossOrder[];
  sompornOnly: CrossOrder[];
  unknownCustomers: UnknownAlias[];
  unknownMenus: UnknownAlias[];
  parseErrors: string[];
}
