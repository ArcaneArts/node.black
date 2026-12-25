import { Canvas, count, Status, useWords } from '@node-black/ui';
import { Lock } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, useMemo, useRef, useState } from 'react';
import './users.css';
import type { Level } from '@node-black/client';
import { flat, leaves, type Spot } from './reach.ts';

/** How one folder looks: dark, lit, or lit and filled. */
export interface Lit {
  level: Level | null;
  opened?: number;
  /** Given at this very folder. */
  given?: { level: Level; until: number | null } | undefined;
  /** Something about this folder that needs a decision. */
  warn?: string | undefined;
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
const where = ({ spot, depth, row, rows }: Cell) => ({ gridRow: `${row} / span ${rows}`, gridColumn: spot.children.length > 0 ? `${depth}` : `${depth} / -1`, '--row': row }) as CSSProperties;

/** The map without words, small enough for a tile. How much of it is lit is how
 * much the thing can reach. */
// inside a canvas: the small maps in ways.tsx
export function Glyph({ map, look }: { map: Spot; look: (id: string) => Lit }) {
  const all = useMemo(() => cells(map), [map]);
  return (
    <span className="usr-map" data-small aria-hidden>
      {all.map((one) => {
        const { level, opened = 0 } = look(one.spot.id);
        return <i key={one.spot.id} className="usr-cell" data-lit={level ?? undefined} data-full={(level && opened > 0) || undefined} style={where(one)} />;
      })}
    </span>
  );
}

const WORD: Record<Level, string> = { read: 'Read', write: 'Write', admin: 'Admin' };

/** Every folder in its place: a folder is a block, and what is inside it sits
 * to its right. */
export function Reach({ map, look, label, picks = false, onPress }: {
  map: Spot;
  look: (id: string) => Lit;
  label: string;
  /** Pressing a folder lights it or puts it out, instead of asking what to do. */
  picks?: boolean;
  onPress: (spot: Spot, at: { x: number; y: number }) => void;
}) {
  const { day } = useWords();
  const all = useMemo(() => cells(map), [map]);
  const order = useMemo(() => flat(map), [map]);
  const [at, setAt] = useState(map.id);
  const box = useRef<HTMLDivElement>(null);
  const here = order.some((one) => one.id === at) ? at : map.id;
  const go = (to: Spot | undefined) => {
    if (!to) return;
    setAt(to.id);
    box.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(to.id)}"]`)?.focus();
  };
  const keys = (e: KeyboardEvent) => {
    const i = order.findIndex((one) => one.id === here);
    const now = order[i];
    if (!now) return;
    if (e.key === 'ArrowDown') go(order[i + 1]);
    else if (e.key === 'ArrowUp') go(order[i - 1]);
    else if (e.key === 'ArrowRight') go(now.children[0]);
    else if (e.key === 'ArrowLeft') go(order.find((one) => one.children.includes(now)));
    else if (e.key === 'Home') go(order[0]);
    else if (e.key === 'End') go(order.at(-1));
    else return;
    e.preventDefault();
  };
  return (
    <Canvas reason="A map of folders, where how much is lit is how much can be reached" label={label}>
      <div ref={box} className="usr-map" data-picks={picks || undefined} role="tree" aria-label={label} onKeyDown={keys}>
        {all.map((one) => {
          const { spot } = one;
          const { level, opened = 0, given, warn } = look(spot.id);
          const note = given && `${WORD[given.level]}${given.until ? ` until ${day(given.until)}` : ''}`;
          const says = [
            spot.name, spot.closed ? 'no access' : level ? (picks ? 'chosen' : `can ${level === 'read' ? 'open' : 'change'}`) : picks ? 'not chosen' : 'out of reach',
            opened > 0 && `opened ${count(opened, 'time')}`, note, warn, spot.more && `${spot.more} more are not shown`,
          ].filter(Boolean).join(', ');
          return (
            <button
              key={spot.id} type="button" className="usr-cell" role="treeitem" aria-label={says} aria-level={one.depth} aria-posinset={one.place} aria-setsize={one.of}
              aria-expanded={spot.children.length > 0 ? true : undefined} aria-selected={picks ? level !== null : false} aria-disabled={(picks && spot.closed) || undefined}
              tabIndex={here === spot.id ? 0 : -1} title={spot.name.length > 24 ? spot.name : undefined}
              data-id={spot.id} data-lit={level ?? undefined} data-full={(level && opened > 0) || undefined} data-leaf={spot.children.length === 0 || undefined} style={where(one)}
              onFocus={() => setAt(spot.id)}
              onClick={(e) => {
                const edge = e.currentTarget.getBoundingClientRect();
                // A key press has no place of its own.
                onPress(spot, e.detail === 0 ? { x: edge.left + 12, y: edge.top + 28 } : { x: e.clientX, y: e.clientY });
              }}
              onContextMenu={(e) => {
                if (picks) return;
                e.preventDefault();
                e.stopPropagation();
                onPress(spot, { x: e.clientX, y: e.clientY });
              }}
            >
              <span className="usr-cell-name">{(spot.shut || spot.closed) && <Lock size={12} aria-hidden />}<b>{spot.name}</b></span>
              {note && <small>{note}</small>}
              {spot.more !== undefined && <small>and {spot.more.toLocaleString('en')} more</small>}
              {warn && <Status live={{ tone: 'attention', text: warn }} />}
              {opened > 0 && level && <span className="usr-times">{opened.toLocaleString('en')}</span>}
            </button>
          );
        })}
      </div>
    </Canvas>
  );
}
