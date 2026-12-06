import type { FeedBatch, OrderSource, SompornError, SyncPreview } from './types';

function isSompornError(e: unknown): e is SompornError {
  return typeof e === 'object' && e !== null && typeof (e as { kind?: unknown }).kind === 'string';
}

/** Operator-facing text for a failed feed call: each failure says what to fix. */
export function describeSompornError(e: unknown): string {
  if (!isSompornError(e)) return e instanceof Error ? e.message : String(e);
  switch (e.kind) {
    case 'notConfigured':
      return 'Enter the สมพร feed URL first';
    case 'unauthorized':
      return 'Token rejected (401): check the feed token';
    case 'notFound':
      return 'Feed not found (404): check the feed URL';
    case 'network':
      return `สมพร is unreachable: check the URL and the internet connection (${e.message})`;
    case 'server':
      return `สมพร server error (${e.status}): try again later`;
    case 'badResponse':
      return `Unexpected response from สมพร: ${e.message}`;
  }
}

/**
 * Operator-facing text for a failed สมพร sync (Batch list, preview, apply).
 * Feed failures arrive as a `SompornError`; anything after the fetch is
 * already a sentence and passes through.
 */
export function describeSompornSyncError(e: unknown): string {
  if (!isSompornError(e)) return e instanceof Error ? e.message : String(e);
  switch (e.kind) {
    case 'notConfigured':
      return 'สมพร feed URL is not set: add it in Settings';
    case 'unauthorized':
      return 'Token rejected, check Settings';
    case 'notFound':
      return 'Batch not found (404): it may have been removed in สมพร. Refresh the batch list';
    case 'network':
      return `สมพร is unreachable: check the internet connection (${e.message})`;
    case 'server':
      return `สมพร server error (${e.status}): try again later`;
    case 'badResponse':
      return `Unexpected response from สมพร: ${e.message}`;
  }
}

/** Batch picker label: ISO week plus delivery dates, e.g. `2026-W47 · 20/11 – 22/11`. */
export function batchLabel(b: FeedBatch): string {
  const dm = (iso: string) => {
    const [, m, d] = iso.split('-');
    return `${Number(d)}/${Number(m)}`;
  };
  return `${b.name} · ${dm(b.deliveryStartDate)} – ${dm(b.deliveryEndDate)}`;
}

/**
 * Whether a preview must wait for the Operator instead of applying straight
 * away. Unknown names always do. In สมพร mode so does an order that failed to
 * parse (e.g. a satang amount), so it is seen before anything is written.
 */
export function needsReview(p: SyncPreview, source: OrderSource): boolean {
  if (p.unknownMenus.length > 0 || p.unknownCustomers.length > 0) return true;
  return source === 'somporn' && p.parseErrors.length > 0;
}

export function describeConnectionSuccess(batches: FeedBatch[]): string {
  if (batches.length === 0) return 'Connected to สมพร: no batches yet';
  const noun = batches.length === 1 ? 'batch' : 'batches';
  return `Connected to สมพร: ${batches.length} ${noun}, latest ${batches[0].name}`;
}

/** The feed token is masked once saved; a freshly typed (unsaved) one stays readable. */
export function isTokenMasked(typed: string, saved: string | undefined): boolean {
  return typed !== '' && typed === saved;
}
