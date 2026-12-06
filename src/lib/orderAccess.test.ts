import { describe, expect, it } from 'vitest';
import { canMergeOrders, orderAccess, SOMPORN_MANAGED_HINT } from './orderAccess';

describe('orderAccess', () => {
  it('lets a Sheet order be edited, merged, Open-amount toggled and printed', () => {
    expect(orderAccess({ source: 'sheet' })).toEqual({
      canEdit: true,
      canMerge: true,
      canSetOpenAmount: true,
      canPrint: true,
      readOnlyHint: null,
    });
  });

  it('makes a สมพร order print-only and says where it is managed', () => {
    expect(orderAccess({ source: 'somporn' })).toEqual({
      canEdit: false,
      canMerge: false,
      canSetOpenAmount: false,
      canPrint: true,
      readOnlyHint: SOMPORN_MANAGED_HINT,
    });
    expect(SOMPORN_MANAGED_HINT).toContain('สมพร');
  });
});

describe('canMergeOrders', () => {
  it('allows two or more Sheet orders', () => {
    expect(canMergeOrders([{ source: 'sheet' }, { source: 'sheet' }])).toBe(true);
  });

  it('needs at least two orders', () => {
    expect(canMergeOrders([{ source: 'sheet' }])).toBe(false);
  });

  it('refuses any selection containing a สมพร order', () => {
    expect(canMergeOrders([{ source: 'sheet' }, { source: 'somporn' }])).toBe(false);
  });
});
