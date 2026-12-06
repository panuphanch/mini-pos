// Transitional Cross-check panel: compare a สมพร Batch with the same week's
// Sheet tab. Read-only, results on screen only. Delete with src/lib/crossCheck.ts
// and src-tauri/src/crosscheck once the Owner is off the Sheet.
import { useState } from 'react';
import { AlertCircle, ChevronDown, ChevronRight, CheckCircle2 } from 'lucide-react';
import { crossCheck, somporn } from '../lib/tauri';
import type { AppConfig, CrossCheckReport, CrossOrder, FeedBatch, UnknownAlias } from '../lib/types';
import { crossCheckEnabled, dayMonth, describeMoney, groupCrossCheck } from '../lib/crossCheck';
import { batchLabel, describeSompornSyncError } from '../lib/somporn';
import { Button } from './ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from './ui/select';

const SIDE_LABEL = { sheet: 'Sheet only', somporn: 'สมพร only', both: 'both sides' } as const;

function OrderList({ title, orders, rowLabel }: { title: string; orders: CrossOrder[]; rowLabel: string }) {
  if (orders.length === 0) return null;
  return (
    <section>
      <h3 className="font-semibold mb-1">
        {title} ({orders.length})
      </h3>
      <ul className="space-y-1">
        {orders.map((o) => (
          <li key={o.sourceRow} className="rounded border border-border px-3 py-1.5">
            <span className="font-medium">{o.customer}</span>
            <span className="text-muted-foreground">
              {' '}
              · {dayMonth(o.date)} · {rowLabel} {o.sourceRow}
            </span>
            <div className="text-muted-foreground">
              {o.items.map((it) => `${it.name} ×${it.qty}`).join(', ') || 'no items'}
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

function Unknowns({ title, list }: { title: string; list: UnknownAlias[] }) {
  if (list.length === 0) return null;
  return (
    <section>
      <h3 className="font-semibold mb-1">{title}</h3>
      <p className="text-muted-foreground">
        {list.map((u) => `${u.alias} (${SIDE_LABEL[u.side]})`).join(', ')}
      </p>
    </section>
  );
}

function Result({ report }: { report: CrossCheckReport }) {
  const g = groupCrossCheck(report);
  if (g.verdict === 'noTab') {
    return (
      <p className="text-muted-foreground">
        No matching tab: the spreadsheet has no {report.expectedTab} for {report.batchName}.
      </p>
    );
  }
  return (
    <div className="space-y-4">
      <p className="flex items-center gap-2">
        {g.verdict === 'agree' && <CheckCircle2 className="h-4 w-4 text-success" />}
        {report.batchName} vs {report.expectedTab}: {report.paired.length} paired ({g.agreeingCount} agree
        {g.itemsAgreeMoneyUnknownCount > 0 &&
          `, ${g.itemsAgreeMoneyUnknownCount} items agree, money not compared`}
        ),{' '}
        {g.sheetOnly.length} Sheet only, {g.sompornOnly.length} สมพร only.
      </p>
      <Unknowns title="Unknown customers (not mapped, nothing created)" list={report.unknownCustomers} />
      <Unknowns title="Unknown menu names (not mapped, nothing created)" list={report.unknownMenus} />
      {report.parseErrors.length > 0 && (
        <section>
          <h3 className="font-semibold mb-1">Rows that couldn't be read</h3>
          <ul className="text-muted-foreground">
            {report.parseErrors.map((e) => (
              <li key={e}>{e}</li>
            ))}
          </ul>
        </section>
      )}
      {g.differing.length > 0 && (
        <section>
          <h3 className="font-semibold mb-1">Paired with differences ({g.differing.length})</h3>
          <ul className="space-y-1">
            {g.differing.map((p) => (
              <li key={`${p.sheetRow}-${p.sompornRow}`} className="rounded border border-border px-3 py-1.5">
                <span className="font-medium">{p.customer}</span>
                <span className="text-muted-foreground">
                  {' '}
                  · {dayMonth(p.date)} · Sheet row {p.sheetRow} ↔ สมพร #{p.sompornRow}
                </span>
                <ul className="pl-3">
                  {p.itemDiffs.map((d) => (
                    <li key={d.name}>
                      {d.name}: Sheet {d.sheetQty} · สมพร {d.sompornQty}
                    </li>
                  ))}
                  {p.discountDiff && (
                    <li>
                      Discount: Sheet {describeMoney(p.discountDiff.sheet)} · สมพร{' '}
                      {describeMoney(p.discountDiff.somporn)}
                    </li>
                  )}
                  {p.deliveryFeeDiff && (
                    <li>
                      Delivery fee: Sheet {describeMoney(p.deliveryFeeDiff.sheet)} · สมพร{' '}
                      {describeMoney(p.deliveryFeeDiff.somporn)}
                    </li>
                  )}
                </ul>
              </li>
            ))}
          </ul>
        </section>
      )}
      {report.paired.some((p) => !p.sheetMoneyKnown) && (
        <p className="text-muted-foreground">
          Discount and delivery fee aren't compared for Sheet rows that haven't been synced yet.
        </p>
      )}
      <OrderList title="Only in the Sheet" orders={g.sheetOnly} rowLabel="Sheet row" />
      <OrderList title="Only in สมพร" orders={g.sompornOnly} rowLabel="สมพร #" />
    </div>
  );
}

export default function CrossCheckPanel({ appConfig }: { appConfig: AppConfig | null }) {
  const enabled = crossCheckEnabled(appConfig);
  const [open, setOpen] = useState(false);
  const [batches, setBatches] = useState<FeedBatch[]>([]);
  const [selected, setSelected] = useState('');
  const [report, setReport] = useState<CrossCheckReport | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');

  const loadBatches = async () => {
    setBusy(true);
    setError('');
    try {
      const list = await somporn.listBatches();
      setBatches(list);
      setSelected((cur) => (list.some((b) => b.id === cur) ? cur : (list[0]?.id ?? '')));
    } catch (e) {
      setError(describeSompornSyncError(e));
    } finally {
      setBusy(false);
    }
  };

  const toggle = () => {
    const next = !open;
    setOpen(next);
    if (next && batches.length === 0) loadBatches();
  };

  const compare = async () => {
    if (!selected) return;
    setBusy(true);
    setError('');
    setReport(null);
    try {
      setReport(await crossCheck.run(selected));
    } catch (e) {
      setError(describeSompornSyncError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="border-t border-border text-sm">
      <div className="px-5 py-3 flex items-center gap-3">
        <Button variant="ghost" onClick={toggle} disabled={!enabled}>
          {open ? <ChevronDown className="h-4 w-4" /> : <ChevronRight className="h-4 w-4" />}
          Cross-check with Sheet
        </Button>
        <span className="text-muted-foreground">
          {enabled
            ? 'Compare a สมพร batch with the same week’s Sheet tab. Read-only.'
            : 'Needs Sheet credentials (Spreadsheet ID and service account in Settings).'}
        </span>
      </div>
      {open && enabled && (
        <div className="px-5 pb-4 space-y-3 max-h-[50vh] overflow-auto">
          <div className="flex items-center gap-3">
            <div className="w-56">
              <Select value={selected} onValueChange={setSelected}>
                <SelectTrigger>
                  <SelectValue placeholder="Choose batch" />
                </SelectTrigger>
                <SelectContent>
                  {batches.map((b) => (
                    <SelectItem key={b.id} value={b.id}>
                      {batchLabel(b)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            </div>
            <Button onClick={compare} disabled={busy || !selected}>
              Compare
            </Button>
          </div>
          {error && (
            <div className="flex items-start gap-2 text-destructive">
              <AlertCircle className="h-4 w-4 mt-0.5 shrink-0" />
              <span>{error}</span>
            </div>
          )}
          {busy && <p className="text-muted-foreground">Working…</p>}
          {report && <Result report={report} />}
        </div>
      )}
    </div>
  );
}
