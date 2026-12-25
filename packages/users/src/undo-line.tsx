import type { Happened, Undone } from '@node-black/client';
import { Act, Canvas, count, List, Section, Strip, useWords } from '@node-black/ui';
import { Undo2 } from 'lucide-react';
import { type CSSProperties, useState } from 'react';
import './users.css';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const STEP = 3 * MINUTE;
const HALF = 30 * MINUTE;

/** Today's changes on a line. Drag the mark back to choose how much to undo. It
 * starts at the first change, so undoing everything is one press. */
export function UndoLine({ changes, stays, end, undone, not, onUndo, onPutBack, to }: {
  /** Oldest first. */
  changes: readonly Happened[];
  /** What undo would leave alone, because somebody changed it since. */
  stays: Undone['skipped'];
  /** Now, or when this was last seen. */
  end: number;
  /** What was undone just now, and back to when. */
  undone: { from: number; many: number } | null;
  not?: string | undefined;
  onUndo: (from: number) => void;
  onPutBack: () => void;
  /** The address of a thing. */
  to: (ref: string) => string;
}) {
  const { clock } = useWords();
  const first = changes[0]?.at ?? end;
  const start = Math.floor(first / HALF) * HALF;
  const [picked, setPicked] = useState<number | null>(null);
  const from = undone?.from ?? picked ?? first;
  const place = (at: number) => ((at - start) / Math.max(1, end - start)) * 100;
  const kept = new Set(stays.map((one) => one.change));
  const many = changes.filter((one) => one.at >= from && !kept.has(one.change ?? -1)).length;

  const heaps = new Map<number, Happened[]>();
  for (const one of changes) {
    const at = Math.floor(one.at / STEP) * STEP;
    heaps.set(at, [...(heaps.get(at) ?? []), one]);
  }
  const tallest = Math.max(3, ...[...heaps.values()].map((all) => all.length));
  const next = Math.ceil((start + 1) / HOUR) * HOUR;
  const each = Math.max(1, Math.ceil((end - next) / HOUR / 8)) * HOUR;
  // Leaves out an hour that would run into the end.
  const hours = [start, ...Array.from({ length: Math.max(0, Math.floor((end - next) / each) + 1) }, (_, i) => next + i * each).filter((at) => at - start > (end - start) * 0.06 && end - at > (end - start) * 0.06)];
  const left = [...new Map(stays.filter((one) => changes.some((it) => it.change === one.change && it.at >= from)).map((one) => [one.name, one])).values()];
  return (
    <Section
      title={undone ? `${count(undone.many, 'change')} undone, back to ${clock(from)}` : `${count(changes.length, 'change')} today`}
      act={undone ? <Act do={{ label: 'Put it all back', not: () => not, does: onPutBack }} /> : <Act do={{ label: `Undo all since ${clock(from)}`, icon: Undo2, not: () => not ?? (many === 0 ? 'Nothing left to undo' : undefined), does: () => onUndo(from) }} />}
    >
      <Canvas reason="Changes on a line, to drag back over the ones to undo" label="Today's changes">
        <div className="usr-line" data-undone={undone !== null || undefined}>
          <div className="usr-line-in" style={{ '--at': `${place(from)}%` } as CSSProperties}>
            {[...heaps].map(([at, all]) => {
              const isChosen = all.some((one) => one.at >= from);
              return <i key={at} data-chosen={isChosen || undefined} data-stays={(isChosen && all.every((one) => kept.has(one.change ?? -1))) || undefined} style={{ left: `${place(Math.min(at + STEP / 2, end))}%`, height: `${30 + (all.length / tallest) * 70}%` }} />;
            })}
            {!undone && <span aria-hidden><b>{clock(from)}</b></span>}
          </div>
          {!undone && <input type="range" aria-label="Undo back to" aria-valuetext={`${clock(from)}, ${count(many, 'change')}`} min={start} max={end} step={MINUTE} value={from} onChange={(e) => setPicked(Number(e.target.value))} />}
        </div>
        <div className="usr-hours" aria-hidden>
          {hours.map((at) => <span key={at} style={{ left: `${place(at)}%` }}>{clock(at)}</span>)}
          <span style={{ left: '100%' }}>now</span>
        </div>
      </Canvas>
      {left.length > 0 && (
        <>
          <Strip tone="attention">{undone ? 'Skipped, because others changed it since' : 'Undo skips what others changed since'}</Strip>
          <List label="What stays" rows={left.map((one) => ({ id: String(one.change), name: one.name, to: to(one.ref), note: one.why.why === 'changed_since' ? `${one.why.who.user?.name ?? 'Somebody'}, ${clock(one.why.at)}` : 'It cannot be undone' }))} />
        </>
      )}
    </Section>
  );
}
