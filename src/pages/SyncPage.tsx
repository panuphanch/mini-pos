import { useCallback, useEffect, useState } from 'react';
import { AlertCircle, CheckCircle2, RefreshCw } from 'lucide-react';
import { sheets, somporn } from '../lib/tauri';
import type {
  AppConfig,
  OrderSource,
  SyncMappings,
  SyncPreview,
  SyncResult,
  TabStrategy,
} from '../lib/types';
import { batchLabel, describeSompornSyncError, needsReview } from '../lib/somporn';
import MappingForm from '../components/MappingForm';
import CrossCheckPanel from '../components/CrossCheckPanel';
import { Button } from '../components/ui/button';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../components/ui/select';

interface SyncPageProps {
  appConfig: AppConfig | null;
}

/** One entry in the picker: a Sheet tab, or a สมพร Batch. */
interface SyncTarget {
  value: string;
  label: string;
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

export default function SyncPage({ appConfig }: SyncPageProps) {
  const source: OrderSource = appConfig?.orderSource ?? 'somporn';
  const isSomporn = source === 'somporn';
  const describeError = isSomporn ? describeSompornSyncError : plainError;

  const [targets, setTargets] = useState<SyncTarget[]>([]);
  const [selected, setSelected] = useState<string>('');
  const [preview, setPreview] = useState<SyncPreview | null>(null);
  // The picker value the open preview came from (tab name or Batch id).
  const [previewTarget, setPreviewTarget] = useState<string>('');
  const [applying, setApplying] = useState(false);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');
  const [error, setError] = useState('');

  const loadTargets = useCallback(async () => {
    if (!appConfig) return;
    if (isSomporn ? !appConfig.sompornFeedUrl : !appConfig.spreadsheetId) {
      setError(
        isSomporn
          ? 'สมพร feed URL is not set: add it in Settings'
          : 'Configure Spreadsheet ID and service account in Settings',
      );
      return;
    }
    setBusy(true);
    setError('');
    setMessage('');
    try {
      let list: SyncTarget[];
      let fallback: string;
      if (isSomporn) {
        // Newest first, as the feed returns them.
        const batches = await somporn.listBatches();
        list = batches.map((b) => ({ value: b.id, label: batchLabel(b) }));
        fallback = list[0]?.value ?? '';
      } else {
        const names = (await sheets.testConnection(appConfig)).map((t) => t.name);
        list = names.map((n) => ({ value: n, label: n }));
        fallback = pickDefaultTab(names, appConfig.defaultTabStrategy);
      }
      setTargets(list);
      setSelected((cur) => (list.some((t) => t.value === cur) ? cur : fallback));
    } catch (e) {
      setError(describeError(e));
    } finally {
      setBusy(false);
    }
    // describeError is derived from isSomporn.
  }, [appConfig, isSomporn]);

  useEffect(() => {
    loadTargets();
  }, [loadTargets]);

  const runSync = async () => {
    if (!appConfig || !selected) return;
    setBusy(true);
    setError('');
    setMessage('');
    setPreview(null);
    try {
      const p = isSomporn
        ? await somporn.previewSync(selected)
        : await sheets.syncWeek(selected);
      setPreview(p);
      setPreviewTarget(selected);
      if (!needsReview(p, source)) {
        await doApply({ menu: [], customer: [] }, p, selected);
      }
    } catch (e) {
      setError(describeError(e));
    } finally {
      setBusy(false);
    }
  };

  const doApply = async (mappings: SyncMappings, p: SyncPreview, target: string) => {
    if (!appConfig) return;
    setApplying(true);
    setError('');
    try {
      const res: SyncResult = isSomporn
        ? await somporn.applySync(target, mappings)
        : await sheets.applySync(p.tab, mappings);
      setMessage(
        `Synced ${p.tab}: +${res.rowsAdded} new · ~${res.rowsUpdated} updated · −${res.rowsSoftDeleted} removed`,
      );
      setPreview(null);
    } catch (e) {
      setError(describeError(e));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div className="h-full bg-background flex flex-col">
      <header className="p-5 border-b border-border flex flex-wrap items-end gap-3">
        <div className="flex-1 min-w-0">
          <h1 className="text-2xl font-bold tracking-tight">
            {isSomporn ? 'Sync from สมพร' : 'Sync from Google Sheet'}
          </h1>
          <p className="text-sm text-muted-foreground mt-1">
            {isSomporn
              ? 'Pull a weekly Batch of orders into the local database.'
              : 'Pull weekly order tabs into the local database.'}
          </p>
        </div>
        <div className="w-56">
          <Select value={selected} onValueChange={setSelected}>
            <SelectTrigger>
              <SelectValue placeholder={isSomporn ? 'Choose batch' : 'Choose tab'} />
            </SelectTrigger>
            <SelectContent>
              {targets.map((t) => (
                <SelectItem key={t.value} value={t.value}>
                  {t.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <Button variant="outline" onClick={loadTargets} disabled={busy}>
          <RefreshCw className="h-4 w-4" />
          {isSomporn ? 'Refresh batches' : 'Refresh tabs'}
        </Button>
        <Button onClick={runSync} disabled={busy || !selected}>
          Sync now
        </Button>
      </header>

      {error && (
        <div className="flex items-start gap-2 bg-destructive/10 text-destructive px-5 py-2.5 text-sm border-b border-destructive/30">
          <AlertCircle className="h-4 w-4 mt-0.5 shrink-0" />
          <span>{error}</span>
        </div>
      )}
      {message && (
        <div className="flex items-start gap-2 bg-success/10 text-success px-5 py-2.5 text-sm border-b border-success/30">
          <CheckCircle2 className="h-4 w-4 mt-0.5 shrink-0" />
          <span>{message}</span>
        </div>
      )}

      <div className="flex-1 overflow-hidden">
        {preview && needsReview(preview, source) ? (
          <MappingForm
            preview={preview}
            applying={applying}
            allowIgnore={!isSomporn}
            onApply={(m) => doApply(m, preview, previewTarget)}
            onCancel={() => setPreview(null)}
          />
        ) : (
          <div className="p-6 text-muted-foreground text-sm">
            {busy ? 'Working…' : `Pick a ${isSomporn ? 'batch' : 'tab'} and click Sync now.`}
          </div>
        )}
      </div>

      <CrossCheckPanel appConfig={appConfig} />
    </div>
  );
}
