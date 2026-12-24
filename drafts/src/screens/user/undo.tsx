import { Diamond, Undo2 } from 'lucide-react';
import { useState } from 'react';
import { user } from '../../data/people.ts';
import { clock, count, NOW } from '../../data/time.ts';
import { pathOf } from '../../shared/store.ts';
import { undoing } from './account.ts';
import type { Change } from './data.ts';

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const STEP = 3 * MINUTE;
const HALF = 30 * MINUTE;

/** Today's changes on a line. Drag the mark back to choose how much to undo.
 * It starts at the first change, so undoing everything is one press. */
export function Undo({ changes, end, undone, offline, href, onUndo }: {
  changes: Change[];
  /** Now, or when this was last seen. */
  end: number;
  undone: number | undefined;
  offline: boolean;
  href: (path: string) => string;
  /** With a time, undoes back to it. Without, puts everything back. */
  onUndo: (from?: number) => void;
}) {
  const first = changes[0]?.at ?? end;
  const start = Math.floor(first / HALF) * HALF;
  const [picked, setPicked] = useState(first);
  const from = undone ?? picked;
  const { back, left } = undoing(changes, from);
  const place = (at: number) => ((at - start) / (end - start)) * 100;

  const heaps = new Map<number, Change[]>();
  for (const one of changes) {
    const at = Math.floor(one.at / STEP) * STEP;
    heaps.set(at, [...(heaps.get(at) ?? []), one]);
  }
  const tallest = Math.max(...[...heaps.values()].map((all) => all.length));
  const next = Math.ceil((start + 1) / HOUR) * HOUR;
  // Leaves out an hour that would run into the end.
  const hours = [start, ...Array.from({ length: Math.floor((end - next) / HOUR) + 1 }, (_, i) => next + i * HOUR).filter((at) => at - start > 20 * MINUTE && end - at > 12 * MINUTE)];

  return (
    <section className="usr-undo" data-undone={undone !== undefined || undefined}>
      <header>
        <h2>{undone === undefined ? `${count(changes.length, 'change')} today` : `${count(back.length, 'change')} undone, back to ${clock(from)}`}</h2>
        {undone === undefined ? (
          <button type="button" className="button" disabled={offline || back.length === 0} onClick={() => onUndo(from)}>
            <Undo2 size={16} />Undo all since {clock(from)}
          </button>
        ) : (
          <button type="button" className="button" disabled={offline} onClick={() => onUndo()}>Put it all back</button>
        )}
      </header>
      <div className="usr-line">
        <div className="usr-line-in" style={{ '--at': `${place(from)}%` }}>
          {[...heaps].map(([at, all]) => {
            const middle = at + STEP / 2;
            const chosen = all.some((one) => one.at >= from);
            return (
              <i
                key={at}
                className="usr-heap"
                data-chosen={chosen || undefined}
                data-stays={(chosen && all.every((one) => one.since)) || undefined}
                style={{ left: `${place(Math.min(middle, end))}%`, height: `${30 + (all.length / Math.max(tallest, 3)) * 70}%` }}
              />
            );
          })}
          {undone === undefined && <span className="usr-mark" aria-hidden><b>{clock(from)}</b></span>}
        </div>
        {undone === undefined && (
          <input
            type="range"
            aria-label="Undo back to"
            aria-valuetext={`${clock(from)}, ${count(back.length, 'change')}`}
            min={start}
            max={end}
            step={MINUTE}
            value={from}
            onChange={(e) => setPicked(Number(e.target.value))}
          />
        )}
      </div>
      <div className="usr-hours" aria-hidden>
        {hours.map((at) => <span key={at} style={{ left: `${place(at)}%` }}>{clock(at)}</span>)}
        <span style={{ left: '100%' }}>{end === NOW ? 'now' : clock(end)}</span>
      </div>
      {left.length > 0 && (
        <div className="usr-stays">
          <p><Diamond size={12} aria-hidden />{undone === undefined ? 'Undo skips what others changed since' : 'Skipped, because others changed it since'}</p>
          {left.map((one) => (
            <a key={one.name} href={href(`${pathOf(one.on)}/${one.name}`)}>
              <b>{one.name}</b>
              {one.since && <small>{user(one.since.who).name}, {clock(one.since.at)}</small>}
            </a>
          ))}
        </div>
      )}
    </section>
  );
}
