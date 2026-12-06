import type { FeedBatch, SompornError } from './types';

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

export function describeConnectionSuccess(batches: FeedBatch[]): string {
  if (batches.length === 0) return 'Connected to สมพร: no batches yet';
  const noun = batches.length === 1 ? 'batch' : 'batches';
  return `Connected to สมพร: ${batches.length} ${noun}, latest ${batches[0].name}`;
}
