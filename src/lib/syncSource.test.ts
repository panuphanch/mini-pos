import { afterEach, describe, expect, it, vi } from 'vitest';
import { syncSourceFor } from './syncSource';
import type { AppConfig, SyncPreview } from './types';

const tauri = vi.hoisted(() => ({
  sheetsTestConnection: vi.fn(),
  sheetsSyncWeek: vi.fn(),
  sheetsApply: vi.fn(),
  sompornList: vi.fn(),
  sompornPreview: vi.fn(),
  sompornApply: vi.fn(),
}));

vi.mock('./tauri', () => ({
  sheets: {
    testConnection: tauri.sheetsTestConnection,
    syncWeek: tauri.sheetsSyncWeek,
    applySync: tauri.sheetsApply,
  },
  somporn: {
    listBatches: tauri.sompornList,
    previewSync: tauri.sompornPreview,
    applySync: tauri.sompornApply,
  },
}));

afterEach(() => vi.clearAllMocks());

const config = (over: Partial<AppConfig> = {}): AppConfig => ({
  printerIp: '',
  paperWidth: 80,
  spreadsheetId: 'ss',
  serviceAccountPath: 'sa.json',
  defaultTabStrategy: 'latest',
  orderSource: 'somporn',
  sompornFeedUrl: 'https://somporn.example',
  sompornFeedToken: 'tok',
  shopName: '',
  shopPhone: '',
  shopLine: '',
  promptpayType: 'phone',
  promptpayValue: '',
  thankYouMessage: '',
  ...over,
});

const preview = { tab: 'Order_47' } as SyncPreview;
const mappings = { menu: [], customer: [] };

describe('syncSourceFor("somporn")', () => {
  const s = syncSourceFor('somporn');

  it('speaks of batches and has no ignore lists', () => {
    expect(s.title).toBe('Sync from สมพร');
    expect(s.noun).toBe('batch');
    expect(s.refreshLabel).toBe('Refresh batches');
    expect(s.allowIgnore).toBe(false);
  });

  it('needs the feed URL', () => {
    expect(s.missingConfig(config({ sompornFeedUrl: '' }))).toBe('สมพร feed URL is not set: add it in Settings');
    expect(s.missingConfig(config({ spreadsheetId: '' }))).toBeNull();
  });

  it('lists batches newest first and picks the newest', async () => {
    tauri.sompornList.mockResolvedValue([
      { id: 'b48', name: '2026-W48', deliveryStartDate: '2026-11-27', deliveryEndDate: '2026-11-29' },
      { id: 'b47', name: '2026-W47', deliveryStartDate: '2026-11-20', deliveryEndDate: '2026-11-22' },
    ]);
    const { targets, fallback } = await s.listTargets(config());
    expect(targets).toEqual([
      { value: 'b48', label: '2026-W48 · 27/11 – 29/11' },
      { value: 'b47', label: '2026-W47 · 20/11 – 22/11' },
    ]);
    expect(fallback).toBe('b48');
  });

  it('previews and applies by Batch id', async () => {
    await s.preview('b48');
    await s.apply('b48', preview, mappings);
    expect(tauri.sompornPreview).toHaveBeenCalledWith('b48');
    expect(tauri.sompornApply).toHaveBeenCalledWith('b48', mappings);
  });

  it('describes a typed feed error', () => {
    expect(s.describeError({ kind: 'unauthorized' })).toBe('Token rejected, check Settings');
  });
});

describe('syncSourceFor("sheet")', () => {
  const s = syncSourceFor('sheet');

  it('speaks of tabs and keeps ignore lists', () => {
    expect(s.title).toBe('Sync from Google Sheet');
    expect(s.noun).toBe('tab');
    expect(s.refreshLabel).toBe('Refresh tabs');
    expect(s.allowIgnore).toBe(true);
  });

  it('needs the spreadsheet ID', () => {
    expect(s.missingConfig(config({ spreadsheetId: '' }))).toBe(
      'Configure Spreadsheet ID and service account in Settings',
    );
    expect(s.missingConfig(config({ sompornFeedUrl: '' }))).toBeNull();
  });

  it('lists tabs and picks one by the tab strategy', async () => {
    tauri.sheetsTestConnection.mockResolvedValue([{ name: 'Order_48' }, { name: 'Order_47' }]);
    const cfg = config({ defaultTabStrategy: { pinned: 'Order_47' } });
    const { targets, fallback } = await s.listTargets(cfg);
    expect(targets).toEqual([
      { value: 'Order_48', label: 'Order_48' },
      { value: 'Order_47', label: 'Order_47' },
    ]);
    expect(fallback).toBe('Order_47');
    expect(tauri.sheetsTestConnection).toHaveBeenCalledWith(cfg);
  });

  it("previews by tab and applies the preview's tab", async () => {
    await s.preview('Order_47');
    await s.apply('ignored', preview, mappings);
    expect(tauri.sheetsSyncWeek).toHaveBeenCalledWith('Order_47');
    expect(tauri.sheetsApply).toHaveBeenCalledWith('Order_47', mappings);
  });

  it('passes plain error text through', () => {
    expect(s.describeError(new Error('Sync preview failed: boom'))).toBe('Sync preview failed: boom');
    expect(s.describeError('Auth error: x')).toBe('Auth error: x');
  });
});
