import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import SyncPage from './SyncPage';
import type { AppConfig, FeedBatch, SyncPreview } from '../lib/types';

const testConnectionMock = vi.fn();
const listBatchesMock = vi.fn();
const previewMock = vi.fn();
const applyMock = vi.fn();
const syncWeekMock = vi.fn();

vi.mock('../lib/tauri', () => ({
  sheets: {
    testConnection: (...a: unknown[]) => testConnectionMock(...a),
    syncWeek: (...a: unknown[]) => syncWeekMock(...a),
    applySync: vi.fn(),
  },
  somporn: {
    listBatches: (...a: unknown[]) => listBatchesMock(...a),
    previewSync: (...a: unknown[]) => previewMock(...a),
    applySync: (...a: unknown[]) => applyMock(...a),
  },
  catalog: { searchProducts: vi.fn(), searchCustomers: vi.fn() },
  crossCheck: { run: vi.fn() },
}));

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

const batches: FeedBatch[] = [
  { id: 'b48', name: '2026-W48', deliveryStartDate: '2026-11-27', deliveryEndDate: '2026-11-29' },
  { id: 'b47', name: '2026-W47', deliveryStartDate: '2026-11-20', deliveryEndDate: '2026-11-22' },
];

const emptyPreview = (over: Partial<SyncPreview> = {}): SyncPreview => ({
  tab: 'somporn:2026-W48',
  weekStartDate: '2026-11-27',
  unknownMenus: [],
  driftedMenus: [],
  unknownCustomers: [],
  parsedOrders: [],
  willInsert: 1,
  willUpdate: 0,
  willSoftDelete: 0,
  parseErrors: [],
  ...over,
});

afterEach(() => vi.clearAllMocks());

describe('SyncPage', () => {
  it('shows the Batch picker in สมพร mode, newest Batch selected', async () => {
    listBatchesMock.mockResolvedValue(batches);
    render(<SyncPage appConfig={config()} />);

    expect(await screen.findByText('2026-W48 · 27/11 – 29/11')).toBeInTheDocument();
    expect(screen.getByRole('heading')).toHaveTextContent(/สมพร/);
    expect(testConnectionMock).not.toHaveBeenCalled();
  });

  it('shows the tab picker in Sheet mode', async () => {
    testConnectionMock.mockResolvedValue([{ name: 'Order_48' }]);
    render(<SyncPage appConfig={config({ orderSource: 'sheet' })} />);

    expect(await screen.findByText('Order_48')).toBeInTheDocument();
    expect(screen.getByRole('heading')).toHaveTextContent(/Google Sheet/);
    expect(listBatchesMock).not.toHaveBeenCalled();
  });

  it.each([
    [{ kind: 'unauthorized' }, /token rejected, check Settings/i],
    [{ kind: 'notFound' }, /404/],
    [{ kind: 'network', message: 'refused' }, /unreachable.*refused/i],
    [{ kind: 'server', status: 503 }, /server error \(503\)/i],
  ])('shows a feed failure %o inline', async (err, text) => {
    listBatchesMock.mockRejectedValue(err);
    render(<SyncPage appConfig={config()} />);
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it('previews and applies the selected Batch', async () => {
    listBatchesMock.mockResolvedValue(batches);
    previewMock.mockResolvedValue(emptyPreview());
    applyMock.mockResolvedValue({ tab: 'somporn:2026-W48', rowsAdded: 1, rowsUpdated: 0, rowsSoftDeleted: 0 });
    render(<SyncPage appConfig={config()} />);
    await screen.findByText('2026-W48 · 27/11 – 29/11');

    await userEvent.click(screen.getByRole('button', { name: /sync now/i }));

    expect(previewMock).toHaveBeenCalledWith('b48');
    expect(applyMock).toHaveBeenCalledWith('b48', { menu: [], customer: [] });
    expect(await screen.findByText(/Synced somporn:2026-W48: \+1 new/)).toBeInTheDocument();
  });

  it('shows a failed order in the preview instead of applying', async () => {
    listBatchesMock.mockResolvedValue(batches);
    previewMock.mockResolvedValue(
      emptyPreview({ parseErrors: ["Order 2 (C2): delivery fee: '40.25' has satang"] }),
    );
    render(<SyncPage appConfig={config()} />);
    await screen.findByText('2026-W48 · 27/11 – 29/11');

    await userEvent.click(screen.getByRole('button', { name: /sync now/i }));

    expect(await screen.findByText(/40\.25/)).toBeInTheDocument();
    expect(applyMock).not.toHaveBeenCalled();
  });
});
