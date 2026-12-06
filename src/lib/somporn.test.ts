import { describe, expect, it } from 'vitest';
import {
  batchLabel,
  describeConnectionSuccess,
  describeSompornError,
  isTokenMasked,
  describeSompornSyncError,
  needsReview,
} from './somporn';
import type { SyncPreview } from './types';

describe('describeSompornError', () => {
  it('gives 401, 404, network and 5xx each their own message', () => {
    const msgs = [
      describeSompornError({ kind: 'unauthorized' }),
      describeSompornError({ kind: 'notFound' }),
      describeSompornError({ kind: 'network', message: 'connection refused' }),
      describeSompornError({ kind: 'server', status: 503 }),
    ];
    expect(new Set(msgs).size).toBe(4);
    expect(msgs[0]).toMatch(/token rejected/i);
    expect(msgs[1]).toMatch(/not found/i);
    expect(msgs[2]).toMatch(/unreachable/i);
    expect(msgs[2]).toContain('connection refused');
    expect(msgs[3]).toMatch(/server error/i);
    expect(msgs[3]).toContain('503');
  });

  it('asks for the URL when none is set', () => {
    expect(describeSompornError({ kind: 'notConfigured' })).toMatch(/feed URL/i);
  });

  it('shows the detail of an unexpected response', () => {
    expect(describeSompornError({ kind: 'badResponse', message: 'HTTP 400: bad' })).toContain(
      'HTTP 400: bad',
    );
  });

  it('falls back to the raw text for anything untyped', () => {
    expect(describeSompornError('boom')).toBe('boom');
    expect(describeSompornError(new Error('kaput'))).toBe('kaput');
  });
});

describe('describeConnectionSuccess', () => {
  it('reports the batch count and the newest batch', () => {
    const b = (name: string) => ({
      id: name,
      name,
      deliveryStartDate: '2026-11-27',
      deliveryEndDate: '2026-11-29',
    });
    expect(describeConnectionSuccess([b('2026-W48'), b('2026-W47')])).toBe(
      'Connected to สมพร: 2 batches, latest 2026-W48',
    );
    expect(describeConnectionSuccess([])).toBe('Connected to สมพร: no batches yet');
  });
});

describe('describeSompornSyncError', () => {
  it('gives 401, 404, network and 5xx each their own message on the Sync page', () => {
    const msgs = [
      describeSompornSyncError({ kind: 'unauthorized' }),
      describeSompornSyncError({ kind: 'notFound' }),
      describeSompornSyncError({ kind: 'network', message: 'connection refused' }),
      describeSompornSyncError({ kind: 'server', status: 502 }),
    ];
    expect(new Set(msgs).size).toBe(4);
    expect(msgs[0]).toMatch(/token rejected, check Settings/i);
    expect(msgs[1]).toMatch(/batch/i);
    expect(msgs[1]).toContain('404');
    expect(msgs[2]).toMatch(/unreachable/i);
    expect(msgs[2]).toContain('connection refused');
    expect(msgs[3]).toMatch(/server error/i);
    expect(msgs[3]).toContain('502');
  });

  it('points at Settings when the feed URL is missing', () => {
    expect(describeSompornSyncError({ kind: 'notConfigured' })).toMatch(/Settings/);
  });

  it('passes a sync failure (plain text) through', () => {
    expect(describeSompornSyncError('Apply sync failed: Menu alias unresolved: A')).toBe(
      'Apply sync failed: Menu alias unresolved: A',
    );
  });
});

describe('batchLabel', () => {
  it('shows the ISO week and the delivery date range', () => {
    expect(
      batchLabel({
        id: 'b1',
        name: '2026-W47',
        deliveryStartDate: '2026-11-20',
        deliveryEndDate: '2026-11-22',
      }),
    ).toBe('2026-W47 · 20/11 – 22/11');
  });
});

describe('needsReview', () => {
  const preview = (over: Partial<SyncPreview> = {}): SyncPreview => ({
    tab: 't',
    weekStartDate: '2026-11-20',
    unknownMenus: [],
    driftedMenus: [],
    unknownCustomers: [],
    parsedOrders: [],
    willInsert: 0,
    willUpdate: 0,
    willSoftDelete: 0,
    parseErrors: [],
    ...over,
  });

  it('stops for unknown names in either source', () => {
    const p = preview({ unknownCustomers: [{ alias: 'C' }] });
    expect(needsReview(p, 'sheet')).toBe(true);
    expect(needsReview(p, 'somporn')).toBe(true);
    expect(needsReview(preview(), 'somporn')).toBe(false);
  });

  it('stops for a failed สมพร order so it is never applied unseen; Sheet is unchanged', () => {
    const p = preview({ parseErrors: ['Order 2 (C2): delivery fee: 40.25 has satang'] });
    expect(needsReview(p, 'somporn')).toBe(true);
    expect(needsReview(p, 'sheet')).toBe(false);
  });
});

describe('isTokenMasked', () => {
  it('masks the token once it is saved', () => {
    expect(isTokenMasked('tok-123', 'tok-123')).toBe(true);
  });

  it('keeps a freshly typed (unsaved) token readable', () => {
    expect(isTokenMasked('tok-1234', 'tok-123')).toBe(false);
    expect(isTokenMasked('tok-123', undefined)).toBe(false);
  });

  it('has nothing to mask when empty', () => {
    expect(isTokenMasked('', '')).toBe(false);
  });
});
