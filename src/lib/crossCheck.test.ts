import { describe, expect, it } from 'vitest';
import { crossCheckEnabled, dayMonth, describeMoney, groupCrossCheck } from './crossCheck';
import type { AppConfig, CrossCheckReport, CrossOrder, PairedOrder } from './types';

const config = (over: Partial<AppConfig> = {}): AppConfig => ({
  printerIp: '',
  paperWidth: 80,
  spreadsheetId: 'ss',
  serviceAccountPath: 'sa.json',
  defaultTabStrategy: 'latest',
  orderSource: 'somporn',
  sompornFeedUrl: '',
  sompornFeedToken: '',
  shopName: '',
  shopPhone: '',
  shopLine: '',
  promptpayType: 'phone',
  promptpayValue: '',
  thankYouMessage: '',
  ...over,
});

describe('crossCheckEnabled', () => {
  it('is on when Sheet credentials are configured, whatever the Order source', () => {
    expect(crossCheckEnabled(config())).toBe(true);
    expect(crossCheckEnabled(config({ orderSource: 'sheet' }))).toBe(true);
  });

  it('is off without a spreadsheet ID or service account', () => {
    expect(crossCheckEnabled(config({ spreadsheetId: '' }))).toBe(false);
    expect(crossCheckEnabled(config({ spreadsheetId: '   ' }))).toBe(false);
    expect(crossCheckEnabled(config({ serviceAccountPath: '' }))).toBe(false);
    expect(crossCheckEnabled(null)).toBe(false);
  });
});

const paired = (over: Partial<PairedOrder> = {}): PairedOrder => ({
  customer: 'ป้าแดง',
  date: '2026-11-21',
  sheetRow: 6,
  sompornRow: 21,
  itemDiffs: [],
  sheetMoneyKnown: true,
  discountDiff: null,
  deliveryFeeDiff: null,
  ...over,
});

const one = (customer: string, date: string | null, sourceRow: number): CrossOrder => ({
  customer,
  date,
  sourceRow,
  items: [],
});

const report = (over: Partial<CrossCheckReport> = {}): CrossCheckReport => ({
  batchName: '2026-W47',
  expectedTab: 'Order_47',
  tabFound: true,
  paired: [],
  sheetOnly: [],
  sompornOnly: [],
  unknownCustomers: [],
  unknownMenus: [],
  parseErrors: [],
  ...over,
});

describe('groupCrossCheck', () => {
  it('says there is no matching tab', () => {
    expect(groupCrossCheck(report({ tabFound: false })).verdict).toBe('noTab');
  });

  it('agrees when every order pairs with no differences', () => {
    const g = groupCrossCheck(report({ paired: [paired(), paired({ sheetRow: 7, sompornRow: 22 })] }));
    expect(g.verdict).toBe('agree');
    expect(g.differing).toEqual([]);
    expect(g.agreeingCount).toBe(2);
  });

  it('does not count a pair whose money was not compared as agreeing', () => {
    const unsynced = paired({ sheetRow: 7, sompornRow: 22, sheetMoneyKnown: false });
    const g = groupCrossCheck(report({ paired: [paired(), unsynced] }));
    expect(g.verdict).toBe('itemsAgree');
    expect(g.agreeingCount).toBe(1);
    expect(g.itemsAgreeMoneyUnknownCount).toBe(1);
    expect(g.differing).toEqual([]);
  });

  it('still differs when an unsynced pair has an item difference', () => {
    const unsynced = paired({ sheetMoneyKnown: false, itemDiffs: [{ name: 'A', sheetQty: 1, sompornQty: 2 }] });
    const g = groupCrossCheck(report({ paired: [unsynced] }));
    expect(g.verdict).toBe('differ');
    expect(g.itemsAgreeMoneyUnknownCount).toBe(0);
    expect(g.agreeingCount).toBe(0);
  });

  it('separates paired orders with any difference from those that agree', () => {
    const itemDiff = paired({ customer: 'B', itemDiffs: [{ name: 'A', sheetQty: 1, sompornQty: 2 }] });
    const feeDiff = paired({ customer: 'C', deliveryFeeDiff: { sheet: 40, somporn: null } });
    const discountDiff = paired({ customer: 'D', discountDiff: { sheet: 10, somporn: 0 } });
    const g = groupCrossCheck(report({ paired: [paired(), itemDiff, feeDiff, discountDiff] }));

    expect(g.verdict).toBe('differ');
    expect(g.differing.map((p) => p.customer)).toEqual(['B', 'C', 'D']);
    expect(g.agreeingCount).toBe(1);
  });

  it('differs when an order is on one side only, or a name is unknown', () => {
    expect(groupCrossCheck(report({ sheetOnly: [one('X', null, 9)] })).verdict).toBe('differ');
    expect(groupCrossCheck(report({ sompornOnly: [one('X', '2026-11-21', 9)] })).verdict).toBe('differ');
    expect(
      groupCrossCheck(report({ unknownMenus: [{ alias: 'Cookie', side: 'somporn' }] })).verdict,
    ).toBe('differ');
  });

  it('sorts each list by date, then customer, undated last', () => {
    const g = groupCrossCheck(
      report({
        sompornOnly: [one('ข', '2026-11-22', 1), one('ก', '2026-11-22', 2), one('ค', '2026-11-21', 3)],
        sheetOnly: [one('B', null, 8), one('A', null, 9)],
        paired: [
          paired({ customer: 'Z', date: null, itemDiffs: [{ name: 'A', sheetQty: 1, sompornQty: 0 }] }),
          paired({ customer: 'Y', date: '2026-11-20', itemDiffs: [{ name: 'A', sheetQty: 1, sompornQty: 0 }] }),
        ],
      }),
    );
    expect(g.sompornOnly.map((o) => o.customer)).toEqual(['ค', 'ก', 'ข']);
    expect(g.sheetOnly.map((o) => o.customer)).toEqual(['A', 'B']);
    expect(g.differing.map((p) => p.customer)).toEqual(['Y', 'Z']);
  });
});

describe('dayMonth', () => {
  it('shows a date as unpadded day/month, and "no date" for none', () => {
    expect(dayMonth('2026-11-05')).toBe('5/11');
    expect(dayMonth('2026-01-21')).toBe('21/1');
    expect(dayMonth(null)).toBe('no date');
  });
});

describe('describeMoney', () => {
  it('shows baht, and Open amount for a null fee', () => {
    expect(describeMoney(40)).toBe('฿40');
    expect(describeMoney(null)).toBe('Open amount');
  });
});
