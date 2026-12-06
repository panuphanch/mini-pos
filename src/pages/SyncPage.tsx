import { useCallback, useEffect, useState } from 'react';
import { AlertCircle, CheckCircle2, RefreshCw } from 'lucide-react';
import type { AppConfig, OrderSource, SyncMappings, SyncPreview } from '../lib/types';
import { needsReview } from '../lib/somporn';
import { syncSourceFor, type SyncTarget } from '../lib/syncSource';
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

export default function SyncPage({ appConfig }: SyncPageProps) {
  const source: OrderSource = appConfig?.orderSource ?? 'somporn';
  const src = syncSourceFor(source);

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
    const missing = src.missingConfig(appConfig);
    if (missing) {
      setError(missing);
      return;
    }
    setBusy(true);
    setError('');
    setMessage('');
    try {
      const { targets: list, fallback } = await src.listTargets(appConfig);
      setTargets(list);
      setSelected((cur) => (list.some((t) => t.value === cur) ? cur : fallback));
    } catch (e) {
      setError(src.describeError(e));
    } finally {
      setBusy(false);
    }
  }, [appConfig, src]);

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
      const p = await src.preview(selected);
      setPreview(p);
      setPreviewTarget(selected);
      if (!needsReview(p, source)) {
        await doApply({ menu: [], customer: [] }, p, selected);
      }
    } catch (e) {
      setError(src.describeError(e));
    } finally {
      setBusy(false);
    }
  };

  const doApply = async (mappings: SyncMappings, p: SyncPreview, target: string) => {
    if (!appConfig) return;
    setApplying(true);
    setError('');
    try {
      const res = await src.apply(target, p, mappings);
      setMessage(
        `Synced ${p.tab}: +${res.rowsAdded} new · ~${res.rowsUpdated} updated · −${res.rowsSoftDeleted} removed`,
      );
      setPreview(null);
    } catch (e) {
      setError(src.describeError(e));
    } finally {
      setApplying(false);
    }
  };

  return (
    <div className="h-full bg-background flex flex-col">
      <header className="p-5 border-b border-border flex flex-wrap items-end gap-3">
        <div className="flex-1 min-w-0">
          <h1 className="text-2xl font-bold tracking-tight">
            {src.title}
          </h1>
          <p className="text-sm text-muted-foreground mt-1">
            {src.subtitle}
          </p>
        </div>
        <div className="w-56">
          <Select value={selected} onValueChange={setSelected}>
            <SelectTrigger>
              <SelectValue placeholder={src.pickerPlaceholder} />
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
          {src.refreshLabel}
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
            allowIgnore={src.allowIgnore}
            onApply={(m) => doApply(m, preview, previewTarget)}
            onCancel={() => setPreview(null)}
          />
        ) : (
          <div className="p-6 text-muted-foreground text-sm">
            {busy ? 'Working…' : `Pick a ${src.noun} and click Sync now.`}
          </div>
        )}
      </div>

      <CrossCheckPanel appConfig={appConfig} />
    </div>
  );
}
