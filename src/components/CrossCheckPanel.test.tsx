import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import CrossCheckPanel from './CrossCheckPanel';
import type { AppConfig, CrossCheckReport, FeedBatch } from '../lib/types';

const listBatchesMock = vi.fn();
const runMock = vi.fn();

vi.mock('../lib/tauri', () => ({
  somporn: { listBatches: (...a: unknown[]) => listBatchesMock(...a) },
  crossCheck: { run: (...a: unknown[]) => runMock(...a) },
}));

const config = (over: Partial<AppConfig> = {}): AppConfig => ({
  printerIp: '',
  paperWidth: 80,
  spreadsheetId: 'ss',
  serviceAccountPath: 'sa.json',
  defaultTabStrategy: 'latest',
  orderSource: 'sheet',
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

const report = (over: Partial<CrossCheckReport> = {}): CrossCheckReport => ({
  batchName: '2026-W48',
  expectedTab: 'Order_48',
  tabFound: true,
  paired: [],
  sheetOnly: [],
  sompornOnly: [],
  unknownCustomers: [],
  unknownMenus: [],
  parseErrors: [],
  ...over,
});

afterEach(() => vi.clearAllMocks());

async function openAndCompare() {
  await userEvent.click(screen.getByRole('button', { name: /cross-check/i }));
  await screen.findByText('2026-W48 · 27/11 – 29/11');
  await userEvent.click(screen.getByRole('button', { name: /compare/i }));
}

describe('CrossCheckPanel', () => {
  it('is disabled until Sheet credentials are configured', () => {
    render(<CrossCheckPanel appConfig={config({ spreadsheetId: '' })} />);
    expect(screen.getByRole('button', { name: /cross-check/i })).toBeDisabled();
    expect(screen.getByText(/sheet credentials/i)).toBeInTheDocument();
    expect(listBatchesMock).not.toHaveBeenCalled();
  });

  it('compares the chosen Batch and reports a missing tab', async () => {
    listBatchesMock.mockResolvedValue(batches);
    runMock.mockResolvedValue(report({ tabFound: false }));
    render(<CrossCheckPanel appConfig={config()} />);

    await openAndCompare();

    expect(runMock).toHaveBeenCalledWith('b48');
    expect(await screen.findByText(/no matching tab.*Order_48/i)).toBeInTheDocument();
  });

  it('lists one-sided orders, differences and unknown names', async () => {
    listBatchesMock.mockResolvedValue(batches);
    runMock.mockResolvedValue(
      report({
        paired: [
          {
            customer: 'ป้าแดง',
            date: '2026-11-28',
            sheetRow: 6,
            sompornRow: 21,
            itemDiffs: [{ name: 'บราวนี่', sheetQty: 2, sompornQty: 1 }],
            sheetMoneyKnown: true,
            discountDiff: null,
            deliveryFeeDiff: { sheet: 40, somporn: null },
          },
        ],
        sheetOnly: [{ sourceRow: 9, customer: 'Sheet Lady', date: null, items: [{ name: 'A', qty: 1 }] }],
        sompornOnly: [{ sourceRow: 30, customer: 'Feed Guy', date: '2026-11-29', items: [] }],
        unknownMenus: [{ alias: 'Cookie', side: 'somporn' }],
      }),
    );
    render(<CrossCheckPanel appConfig={config()} />);

    await openAndCompare();

    expect(await screen.findByText('Sheet Lady')).toBeInTheDocument();
    expect(screen.getByText('Feed Guy')).toBeInTheDocument();
    expect(screen.getByText(/บราวนี่: Sheet 2 · สมพร 1/)).toBeInTheDocument();
    expect(screen.getByText(/Delivery fee: Sheet ฿40 · สมพร Open amount/)).toBeInTheDocument();
    expect(screen.getByText(/Cookie/)).toBeInTheDocument();
  });

  it('shows a feed failure inline', async () => {
    listBatchesMock.mockRejectedValue({ kind: 'unauthorized' });
    render(<CrossCheckPanel appConfig={config()} />);
    await userEvent.click(screen.getByRole('button', { name: /cross-check/i }));
    expect(await screen.findByText(/token rejected/i)).toBeInTheDocument();
  });
});
