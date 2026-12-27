import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import OrdersPage from './OrdersPage';
import type { OrderListRow } from '../lib/types';

const listMock = vi.fn();
const setReceiptOnlyMock = vi.fn();

vi.mock('../lib/tauri', () => ({
  ordersApi: {
    list: (...a: unknown[]) => listMock(...a),
    setReceiptOnly: (...a: unknown[]) => setReceiptOnlyMock(...a),
  },
}));

const order = (over: Partial<OrderListRow>): OrderListRow => ({
  id: 'o1',
  orderNumber: 'A-001',
  customerName: 'Alice',
  channel: null,
  deliveryLocation: null,
  totalAmount: 250,
  sourceTab: 'Order_30',
  sourceRow: 4,
  printedAt: null,
  printCount: 0,
  deletedAt: null,
  orderDate: '2026-05-17',
  notes: null,
  itemsSummary: 'เค้ก×1',
  syncLocked: false,
  mergedIntoId: null,
  mergedIntoOrderNumber: null,
  mergedFromCount: 0,
  openAmount: false,
  receiptOnly: false,
  source: 'sheet',
  ...over,
});

const receiptSwitch = (orderNumber: string) =>
  screen.findByRole('switch', { name: `พิมพ์เป็นใบเสร็จ for order ${orderNumber}` });

describe('บิล / ใบเสร็จ switch', () => {
  beforeEach(() => {
    listMock.mockResolvedValue([
      order({}),
      order({ id: 'o2', orderNumber: 'S-002', source: 'somporn' }),
    ]);
    setReceiptOnlyMock.mockResolvedValue(undefined);
  });
  afterEach(() => vi.resetAllMocks());

  it('switches a สมพร order to ใบเสร็จ and back, leaving other orders on บิล', async () => {
    render(<OrdersPage />);
    const somporn = await receiptSwitch('S-002');
    expect(somporn).not.toBeChecked();
    expect(somporn).toBeEnabled();

    await userEvent.click(somporn);
    expect(setReceiptOnlyMock).toHaveBeenLastCalledWith('o2', true);
    expect(somporn).toBeChecked();
    expect(await receiptSwitch('A-001')).not.toBeChecked();

    await userEvent.click(somporn);
    expect(setReceiptOnlyMock).toHaveBeenLastCalledWith('o2', false);
    expect(somporn).not.toBeChecked();
  });

  it('stays put and shows the error when the write fails', async () => {
    setReceiptOnlyMock.mockRejectedValue('db is locked');
    render(<OrdersPage />);
    const sheet = await receiptSwitch('A-001');
    await userEvent.click(sheet);
    expect(await screen.findByText('db is locked')).toBeInTheDocument();
    expect(sheet).not.toBeChecked();
  });
});
