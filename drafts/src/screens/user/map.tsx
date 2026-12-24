import { Diamond, Lock } from 'lucide-react';
import { type KeyboardEvent, useMemo, useRef, useState } from 'react';
import { count } from '../../data/time.ts';
import type { Level } from '../../data/types.ts';
import type { At } from '../../shared/menu.tsx';
import { flat, leaves, type Spot } from './reach.ts';

/** How one folder looks: dark, lit, or lit and filled. */
export interface Look {
  level: Level | null;
  opened?: number;
  /** Shown where access was given, such as "Write until 31 Dec". */
  note?: string | undefined;
  /** Something about this folder that needs a decision. */
  warn?: string;
  /** It tried to get in here and could not. */
  asked?: number;
  /** Something is happening here this moment. */
  live?: boolean;
}

interface Cell {
  spot: Spot;
  depth: number;
  row: number;
  rows: number;
  place: number;
  of: number;
}

function cells(at: Spot, depth = 1, row = 1, place = 1, of = 1): Cell[] {
  const out: Cell[] = [{ spot: at, depth, row, rows: leaves(at), place, of }];
  let next = row;
  for (const [i, child] of at.children.entries()) {
    out.push(...cells(child, depth + 1, next, i + 1, at.children.length));
    next += leaves(child);
  }
  return out;
}

const where = ({ spot, depth, row, rows }: Cell) => ({
  gridRow: `${row} / span ${rows}`,
  gridColumn: spot.children.length > 0 ? `${depth}` : `${depth} / -1`,
  '--row': row,
});

/** The map without words, small enough for a tile. How much of it is lit is
 * how much the thing can reach. */
export function Glyph({ map, look }: { map: Spot; look: (id: string) => Look }) {
  const all = useMemo(() => cells(map), [map]);
  return (
    <span className="usr-map usr-glyph" aria-hidden>
      {all.map((one) => {
        const { level, opened = 0 } = look(one.spot.id);
        return <i key={one.spot.id} className="usr-cell" data-lit={level ?? undefined} data-full={(level && opened > 0) || undefined} style={where(one)} />;
      })}
    </span>
  );
}

/** Every folder in its place: a folder is a block, and what is inside it sits
 * to its right. */
export function Reach({ map, look, label, picks = false, menuOn, onPress }: {
  map: Spot;
  look: (id: string) => Look;
  label: string;
  /** Pressing a folder lights it or puts it out, instead of asking what to do. */
  picks?: boolean;
  menuOn?: string | null;
  onPress: (spot: Spot, at: At) => void;
}) {
  const all = useMemo(() => cells(map), [map]);
  const order = useMemo(() => flat(map), [map]);
  const [at, setAt] = useState('root');
  const box = useRef<HTMLDivElement>(null);

  const go = (to: Spot | undefined) => {
    if (!to) return;
    setAt(to.id);
    box.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(to.id)}"]`)?.focus();
  };
  const keys = (e: KeyboardEvent) => {
    const i = order.findIndex((one) => one.id === at);
    const here = order[i];
    if (!here) return;
    if (e.key === 'ArrowDown') go(order[i + 1]);
    else if (e.key === 'ArrowUp') go(order[i - 1]);
    else if (e.key === 'ArrowRight') go(here.children[0]);
    else if (e.key === 'ArrowLeft') go(order.find((one) => one.children.includes(here)));
    else if (e.key === 'Home') go(order[0]);
    else if (e.key === 'End') go(order.at(-1));
    else return;
    e.preventDefault();
  };

  return (
    <div ref={box} className={`usr-map${picks ? ' picks' : ''}`} role="tree" aria-label={label} onKeyDown={keys}>
      {all.map((one) => {
        const { spot } = one;
        const { level, opened = 0, note, warn, asked, live } = look(spot.id);
        const press = (x: number, y: number) => {
          setAt(spot.id);
          onPress(spot, { x, y });
        };
        const says = [
          spot.label, spot.closed ? 'no access' : level ? (picks ? 'chosen' : `can ${level === 'read' ? 'open' : 'change'}`) : picks ? 'not chosen' : 'out of reach',
          opened > 0 && `opened ${count(opened, 'time')}`, note, warn, asked && `asked for ${count(asked, 'time')}`, live && 'working here now',
        ].filter(Boolean).join(', ');
        return (
          <button
            key={spot.id}
            type="button"
            className="usr-cell"
            role="treeitem"
            aria-label={says}
            aria-level={one.depth}
            aria-posinset={one.place}
            aria-setsize={one.of}
            aria-expanded={spot.children.length > 0 ? true : undefined}
            aria-selected={picks ? level !== null : false}
            aria-disabled={(picks && spot.closed) || undefined}
            tabIndex={at === spot.id ? 0 : -1}
            title={spot.label.length > 24 ? spot.label : undefined}
            data-id={spot.id}
            data-lit={level ?? undefined}
            data-full={(level && opened > 0) || undefined}
            data-menu={menuOn === spot.id || undefined}
            data-top={one.depth === 1 || undefined}
            data-leaf={spot.children.length === 0 || undefined}
            style={where(one)}
            onFocus={() => setAt(spot.id)}
            onClick={(e) => {
              const box = e.currentTarget.getBoundingClientRect();
              // A key press has no place of its own.
              press(e.detail === 0 ? box.left + 12 : e.clientX, e.detail === 0 ? box.top + 28 : e.clientY);
            }}
            onContextMenu={(e) => {
              if (picks) return;
              e.preventDefault();
              e.stopPropagation();
              press(e.clientX, e.clientY);
            }}
          >
            <span className="usr-cell-name">{(spot.shut || spot.closed) && <Lock size={12} aria-hidden />}<b>{spot.label}</b>{live && <i className="usr-dot" />}</span>
            {note && <small>{note}</small>}
            {warn && <small className="usr-warn"><Diamond size={11} aria-hidden /><span>{warn}</span></small>}
            {asked && <small className="live attention"><Diamond size={11} aria-hidden /><span>Asked for {count(asked, 'time')}</span></small>}
            {opened > 0 && level && <span className="usr-times">{opened.toLocaleString('en')}</span>}
          </button>
        );
      })}
    </div>
  );
}
