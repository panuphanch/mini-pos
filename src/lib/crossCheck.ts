// Transitional Cross-check (สมพร Batch vs the same week's Sheet tab).
// Delete with CrossCheckPanel and src-tauri/src/crosscheck once the Owner is
// off the Sheet.
import type { AppConfig, CrossCheckReport, CrossOrder, PairedOrder } from './types';

/** The panel needs the Sheet, so it is on whenever Sheet credentials are set. */
export function crossCheckEnabled(cfg: AppConfig | null): boolean {
  return !!cfg && cfg.spreadsheetId.trim() !== '' && cfg.serviceAccountPath.trim() !== '';
}

export interface CrossCheckGroups {
  /**
   * noTab: no `Order_<week>` tab; agree: nothing to look at; itemsAgree:
   * nothing differs, but some pairs' money wasn't compared (Sheet row never
   * synced); differ: see lists.
   */
  verdict: 'noTab' | 'agree' | 'itemsAgree' | 'differ';
  /** Paired orders with at least one difference. */
  differing: PairedOrder[];
  /** Paired orders that agree completely, money included. */
  agreeingCount: number;
  /** Paired orders whose items agree but whose money wasn't compared. */
  itemsAgreeMoneyUnknownCount: number;
  sheetOnly: CrossOrder[];
  sompornOnly: CrossOrder[];
}

const hasDifference = (p: PairedOrder) =>
  p.itemDiffs.length > 0 || p.discountDiff !== null || p.deliveryFeeDiff !== null;

/** Date, then customer; undated (Sheet) orders last. */
function byDateThenCustomer<T extends { date: string | null; customer: string }>(a: T, b: T): number {
  if (a.date !== b.date) {
    if (a.date === null) return 1;
    if (b.date === null) return -1;
    return a.date < b.date ? -1 : 1;
  }
  return a.customer.localeCompare(b.customer, 'th');
}

export function groupCrossCheck(r: CrossCheckReport): CrossCheckGroups {
  const differing = r.paired.filter(hasDifference).sort(byDateThenCustomer);
  const itemsAgreeMoneyUnknownCount = r.paired.filter((p) => !hasDifference(p) && !p.sheetMoneyKnown).length;
  const sheetOnly = [...r.sheetOnly].sort(byDateThenCustomer);
  const sompornOnly = [...r.sompornOnly].sort(byDateThenCustomer);
  const anyDifference =
    differing.length > 0 ||
    sheetOnly.length > 0 ||
    sompornOnly.length > 0 ||
    r.unknownCustomers.length > 0 ||
    r.unknownMenus.length > 0 ||
    r.parseErrors.length > 0;
  return {
    verdict: !r.tabFound
      ? 'noTab'
      : anyDifference
        ? 'differ'
        : itemsAgreeMoneyUnknownCount > 0
          ? 'itemsAgree'
          : 'agree',
    differing,
    agreeingCount: r.paired.length - differing.length - itemsAgreeMoneyUnknownCount,
    itemsAgreeMoneyUnknownCount,
    sheetOnly,
    sompornOnly,
  };
}

/** `YYYY-MM-DD` → unpadded `d/m`; "no date" for an undated (Sheet) order. */
export function dayMonth(iso: string | null): string {
  if (!iso) return 'no date';
  const [, m, d] = iso.split('-');
  return `${Number(d)}/${Number(m)}`;
}

/** Whole baht, or "Open amount" for a null delivery fee. */
export function describeMoney(v: number | null): string {
  return v === null ? 'Open amount' : `฿${v}`;
}
