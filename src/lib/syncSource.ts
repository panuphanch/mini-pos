// What the Sync page does differently per Order source, in one place: its
// labels, how it lists sync targets (Sheet tabs or สมพร Batches), and which
// commands preview / apply a target.
import { sheets, somporn } from './tauri';
import { batchLabel, describeSompornSyncError } from './somporn';
import type {
  AppConfig,
  OrderSource,
  SyncMappings,
  SyncPreview,
  SyncResult,
  TabStrategy,
} from './types';

/** One entry in the picker: a Sheet tab, or a สมพร Batch. */
export interface SyncTarget {
  value: string;
  label: string;
}

export interface SyncSourceDescriptor {
  title: string;
  subtitle: string;
  /** What one target is called: "Pick a {noun} and click Sync now." */
  noun: 'batch' | 'tab';
  pickerPlaceholder: string;
  refreshLabel: string;
  /** Whether the mapping form offers per-tab ignore lists. */
  allowIgnore: boolean;
  /** Why the source can't be used yet, or null when it is configured. */
  missingConfig: (cfg: AppConfig) => string | null;
  /** The picker's entries, and the one to select when none is. */
  listTargets: (cfg: AppConfig) => Promise<{ targets: SyncTarget[]; fallback: string }>;
  preview: (target: string) => Promise<SyncPreview>;
  apply: (target: string, preview: SyncPreview, mappings: SyncMappings) => Promise<SyncResult>;
  describeError: (e: unknown) => string;
}

function isoWeekNumber(date: Date): number {
  const d = new Date(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
  d.setUTCDate(d.getUTCDate() + 4 - (d.getUTCDay() || 7));
  const yearStart = new Date(Date.UTC(d.getUTCFullYear(), 0, 1));
  return Math.ceil(((d.getTime() - yearStart.getTime()) / 86400000 + 1) / 7);
}

function pickDefaultTab(names: string[], strategy: TabStrategy): string {
  if (names.length === 0) return '';
  if (strategy === 'latest') return names[0];
  if (strategy === 'currentWeek') {
    const target = `Order_${isoWeekNumber(new Date())}`;
    return names.includes(target) ? target : names[0];
  }
  return names.includes(strategy.pinned) ? strategy.pinned : names[0];
}

const plainError = (e: unknown) => (e instanceof Error ? e.message : String(e));

const SOMPORN: SyncSourceDescriptor = {
  title: 'Sync from สมพร',
  subtitle: 'Pull a weekly Batch of orders into the local database.',
  noun: 'batch',
  pickerPlaceholder: 'Choose batch',
  refreshLabel: 'Refresh batches',
  allowIgnore: false,
  missingConfig: (cfg) => (cfg.sompornFeedUrl ? null : 'สมพร feed URL is not set: add it in Settings'),
  listTargets: async () => {
    // Newest first, as the feed returns them.
    const targets = (await somporn.listBatches()).map((b) => ({ value: b.id, label: batchLabel(b) }));
    return { targets, fallback: targets[0]?.value ?? '' };
  },
  preview: (batchId) => somporn.previewSync(batchId),
  apply: (batchId, _preview, mappings) => somporn.applySync(batchId, mappings),
  describeError: describeSompornSyncError,
};

const SHEET: SyncSourceDescriptor = {
  title: 'Sync from Google Sheet',
  subtitle: 'Pull weekly order tabs into the local database.',
  noun: 'tab',
  pickerPlaceholder: 'Choose tab',
  refreshLabel: 'Refresh tabs',
  allowIgnore: true,
  missingConfig: (cfg) =>
    cfg.spreadsheetId ? null : 'Configure Spreadsheet ID and service account in Settings',
  listTargets: async (cfg) => {
    const names = (await sheets.testConnection(cfg)).map((t) => t.name);
    return {
      targets: names.map((n) => ({ value: n, label: n })),
      fallback: pickDefaultTab(names, cfg.defaultTabStrategy),
    };
  },
  preview: (tab) => sheets.syncWeek(tab),
  apply: (_tab, preview, mappings) => sheets.applySync(preview.tab, mappings),
  describeError: plainError,
};

export function syncSourceFor(source: OrderSource): SyncSourceDescriptor {
  return source === 'somporn' ? SOMPORN : SHEET;
}
