import type { OrderSource } from './types';

/** Shown wherever a สมพร order's write controls are withheld. */
export const SOMPORN_MANAGED_HINT = 'Managed in สมพร — correct it there and re-sync';

export interface OrderAccess {
  canEdit: boolean;
  canMerge: boolean;
  canSetOpenAmount: boolean;
  canPrint: boolean;
  /** Why the write controls are withheld, or null when they aren't. */
  readOnlyHint: string | null;
}

/**
 * What the Orders page may do to one order. สมพร orders are read-only here —
 * a local edit would be silently undone by the next re-sync — so they only
 * print. The backend refuses the same writes; this keeps the UI from offering
 * them.
 */
export function orderAccess(order: { source: OrderSource }): OrderAccess {
  const writable = order.source !== 'somporn';
  return {
    canEdit: writable,
    canMerge: writable,
    canSetOpenAmount: writable,
    canPrint: true,
    readOnlyHint: writable ? null : SOMPORN_MANAGED_HINT,
  };
}

/** A merge needs two or more orders, every one of them mergeable. */
export function canMergeOrders(orders: Array<{ source: OrderSource }>): boolean {
  return orders.length >= 2 && orders.every((o) => orderAccess(o).canMerge);
}
