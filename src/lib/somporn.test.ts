import { describe, expect, it } from 'vitest';
import { describeConnectionSuccess, describeSompornError } from './somporn';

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
