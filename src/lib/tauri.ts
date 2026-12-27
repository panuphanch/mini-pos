import { invoke } from '@tauri-apps/api/core';
import type {
  AppConfig,
  CrossCheckReport,
  CustomerLite,
  FeedBatch,
  MergeResult,
  OrderDetail,
  OrderEditPayload,
  OrderListRow,
  ProductLite,
  ReceiptData,
  SyncMappings,
  SyncPreview,
  SyncResult,
} from './types';

export const appConfig = {
  load: () => invoke<AppConfig>('load_config'),
  save: (config: AppConfig) => invoke<string>('save_config', { config }),
};

export const printer = {
  test: (ip: string) => invoke<string>('test_printer', { ip }),
  checkStatus: (ip: string) => invoke<boolean>('check_printer_status', { ip }),
  printReceipt: (receipt: ReceiptData) =>
    invoke<string>('print_receipt', { receipt }),
};

export const sheets = {
  testConnection: (config: AppConfig) =>
    invoke<{ name: string }[]>('test_sheets_connection', { config }),
  syncWeek: (tab: string) =>
    invoke<SyncPreview>('sync_week', { tab }),
  applySync: (tab: string, mappings: SyncMappings) =>
    invoke<SyncResult>('apply_sync', { tab, mappings }),
  ignoreMenu: (tab: string, alias: string, ignore = true) =>
    invoke<void>('ignore_sync_menu', { tab, alias, ignore }),
  ignoreRow: (tab: string, sourceRow: number, ignore = true) =>
    invoke<void>('ignore_sync_row', { tab, sourceRow, ignore }),
};

export const somporn = {
  /** Checks the typed URL + token; rejects with a `SompornError` object. */
  testConnection: (feedUrl: string, token: string) =>
    invoke<FeedBatch[]>('test_somporn_connection', { feedUrl, token }),
  // The calls below use the saved feed settings. Feed failures reject with a
  // `SompornError` object, sync failures with a string (describeSompornSyncError).
  listBatches: () => invoke<FeedBatch[]>('list_somporn_batches'),
  previewSync: (batchId: string) =>
    invoke<SyncPreview>('preview_somporn_sync', { batchId }),
  applySync: (batchId: string, mappings: SyncMappings) =>
    invoke<SyncResult>('apply_somporn_sync', { batchId, mappings }),
};

/** Transitional Cross-check: read-only; feed failures reject with a `SompornError`. */
export const crossCheck = {
  run: (batchId: string) => invoke<CrossCheckReport>('run_cross_check', { batchId }),
};

export const catalog = {
  searchProducts: (q: string, limit = 20) =>
    invoke<ProductLite[]>('search_products', { q, limit }),
  searchCustomers: (q: string, limit = 20) =>
    invoke<CustomerLite[]>('search_customers', { q, limit }),
};

export const ordersApi = {
  list: (opts: { tab?: string; includeDeleted?: boolean; limit?: number } = {}) =>
    invoke<OrderListRow[]>('list_orders', {
      tab: opts.tab ?? null,
      includeDeleted: opts.includeDeleted ?? false,
      limit: opts.limit ?? 200,
    }),
  get: (id: string) => invoke<OrderDetail | null>('get_order', { id }),
  print: (id: string) =>
    invoke<string>('print_order', { id }),
  update: (id: string, payload: OrderEditPayload) =>
    invoke<void>('update_order', { id, payload }),
  setOpenAmount: (id: string, openAmount: boolean) =>
    invoke<void>('set_order_open_amount', { id, openAmount }),
  setReceiptOnly: (id: string, receiptOnly: boolean) =>
    invoke<void>('set_order_receipt_only', { id, receiptOnly }),
  delete: (id: string) => invoke<void>('delete_order', { id }),
  merge: (orderIds: string[]) =>
    invoke<MergeResult>('merge_orders', { orderIds }),
};
