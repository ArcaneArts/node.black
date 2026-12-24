// Numbers as pictures. One color, because the length says it.

import { type ReactNode, useRef, useState } from 'react';
import './charts.css';
import { useLink, useWords } from './host.tsx';
import { useWidthOf } from './lines.ts';
import { size as said } from './words.ts';

export interface Part {
  id: string;
  name: string;
  /** Bytes, unless `say` makes something else of it. */
  size: number;
  to?: string | undefined;
  /** Not in use any more, such as old versions and the trash. Drawn hatched. */
  old?: boolean | undefined;
}

/** The largest things in something, each with a bar for its share. For a look
 * at a folder. */
export function Largest({ parts, most = 4, say = said }: { parts: readonly Part[]; most?: number; say?: (n: number) => string }) {
  const total = parts.reduce((sum, one) => sum + one.size, 0);
  if (total === 0) return null;
  return (
    <ul className="nb-largest" aria-label="Largest">
      {parts.toSorted((a, b) => b.size - a.size).slice(0, most).map((one) => (
        <li key={one.id}>
          <b title={one.name.length > 30 ? one.name : undefined}>{one.name}</b>
          <small>{say(one.size)}</small>
          <span aria-hidden><i style={{ width: `${Math.max(1, (one.size / total) * 100)}%` }} /></span>
        </li>
      ))}
    </ul>
  );
}

const shade = (one: Part, i: number) => (one.old ? 'old' : Math.min(i, 2));

/** How full something is, and with what. With a limit, the empty part is what
 * is left. */
export function Used({ parts, limit, say = said, children }: {
  /** Largest first, and what is `old` last. */
  parts: readonly Part[];
  /** Null for no limit. */
  limit: number | null;
  say?: (n: number) => string;
  /** At the end of the first line, such as a link to the folder. */
  children?: ReactNode;
}) {
  const link = useLink();
  const total = parts.reduce((sum, one) => sum + one.size, 0);
  const tight = limit !== null && total > limit * 0.9;
  return (
    <div className="nb-used" data-tight={tight || undefined}>
      <header>
        <p><b>{total === 0 ? 'Nothing yet' : say(total)}</b>{total > 0 && <span> {limit === null ? 'with no limit' : `of ${say(limit)}`}</span>}</p>
        {children}
      </header>
      <div className="nb-used-bar" role="img" aria-label={`${say(total)} used, ${limit === null ? 'no limit' : `of ${say(limit)}`}`}>
        {parts.map((one, i) => <i key={one.id} data-part={shade(one, i)} style={{ width: `${(one.size / (limit ?? Math.max(total, 1))) * 100}%` }} />)}
      </div>
      {tight && limit !== null && <p className="nb-status" data-tone="attention" data-wraps><span>{total >= limit ? 'Full. Nothing new comes in.' : `${say(limit - total)} left. New files stop coming in when it is full.`}</span></p>}
      <ul>
        {parts.map((one, i) => {
          const inner = <><i data-part={shade(one, i)} aria-hidden /><b>{one.name}</b><small>{say(one.size)}</small></>;
          return <li key={one.id}>{one.to ? <a {...link(one.to, one.id)}>{inner}</a> : <span>{inner}</span>}</li>;
        })}
      </ul>
    </div>
  );
}

/** How a number went over time, such as changes per day. One number at a time:
 * two of them are two of these. */
export function Trend({ name, points, say = (n) => n.toLocaleString('en') }: {
  /** What is counted: `Changes`. */
  name: string;
  /** One for each day, hour or month, oldest first. */
  points: readonly { at: number; value: number }[];
  say?: (n: number) => string;
}) {
  const box = useRef<HTMLDivElement>(null);
  const width = useWidthOf(box);
  const [over, setOver] = useState<number | null>(null);
  const { day, weekday } = useWords();
  const most = Math.max(1, ...points.map((one) => one.value));
  const step = width / Math.max(1, points.length);
  const bar = Math.min(24, Math.max(1.5, step - 2));
  const shown = over === null ? undefined : points[over];
  const total = points.reduce((sum, one) => sum + one.value, 0);
  const first = points[0];
  const last = points.at(-1);
  const pick = (x: number) => setOver(Math.max(0, Math.min(points.length - 1, Math.floor(x / step))));
  if (!first || !last) return null;
  return (
    <figure className="nb-trend">
      <figcaption><b>{name}</b><span aria-live="polite">{shown ? `${say(shown.value)}, ${weekday(shown.at)}` : `${say(total)} in all`}</span></figcaption>
      <div
        ref={box}
        tabIndex={0}
        role="img"
        aria-label={`${name} from ${day(first.at)} to ${day(last.at)}. ${say(total)} in all, ${say(most)} at most.`}
        onPointerMove={(e) => pick(e.clientX - e.currentTarget.getBoundingClientRect().left)}
        onPointerLeave={() => setOver(null)}
        onBlur={() => setOver(null)}
        onKeyDown={(e) => {
          if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
          e.preventDefault();
          setOver((now) => Math.max(0, Math.min(points.length - 1, (now ?? points.length) + (e.key === 'ArrowLeft' ? -1 : 1))));
        }}
      >
        {width > 0 && (
          <svg width={width} height={96} aria-hidden>
            {points.map((one, i) => {
              const height = one.value === 0 ? 0 : Math.max(2, (one.value / most) * 88);
              const round = Math.min(4, bar / 2, height);
              const x = i * step + (step - bar) / 2;
              return height > 0 && <path key={one.at} data-on={over === i || undefined} data-off={(over !== null && over !== i) || undefined} d={`M${x},95 v${-(height - round)} q0,${-round} ${round},${-round} h${bar - 2 * round} q${round},0 ${round},${round} v${height - round} z`} />;
            })}
            <line x1={0} x2={width} y1={95.5} y2={95.5} />
          </svg>
        )}
      </div>
      <p aria-hidden><span>{day(first.at)}</span><span>{day(last.at)}</span></p>
      <table className="nb-hidden">
        <caption>{name}</caption>
        <tbody>{points.slice(-60).map((one) => <tr key={one.at}><th scope="row">{weekday(one.at)}</th><td>{say(one.value)}</td></tr>)}</tbody>
      </table>
    </figure>
  );
}

/** One number that matters by itself, with its name under it. */
export function Figure({ name, value, note }: { name: string; value: string; note?: ReactNode }) {
  return <div className="nb-figure"><b>{value}</b><span>{name}</span>{note && <small>{note}</small>}</div>;
}
