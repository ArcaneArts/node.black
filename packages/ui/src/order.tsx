// Putting the rows of a list in another order, by a grip at the end of each. It
// follows a mouse or a finger at once, and the arrow keys move it one by one.

import { GripVertical } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode, type RefObject, useLayoutEffect, useRef, useState } from 'react';
import { scrollerOf } from './lines.ts';

/** `before` is the ID of the row it now stands in front of, or null for the end. A
 * promise that fails puts it back. */
export type OnPlace<R> = (row: R, before: string | null) => void | Promise<unknown>;

interface Drag {
  id: string;
  from: number;
  to: number;
  /** How far it is from where it was. */
  by: number;
  start: number;
  scrolled: number;
  /** Where the middle of each row was, and how much room one takes. */
  middles: readonly number[];
  room: number;
}

export interface Ordered<R> {
  rows: readonly R[];
  /** For the element of a row. */
  styleOf: (id: string) => CSSProperties | undefined;
  grip: (row: R) => ReactNode;
  /** For whoever cannot see it. */
  said: ReactNode;
}

export function useOrder<R extends { id: string; name: string }>(given: readonly R[], box: RefObject<HTMLElement | null>, onPlace: OnPlace<R> | undefined): Ordered<R> {
  const [drag, drawDrag] = useState<Drag | null>(null);
  const now = useRef<Drag | null>(null);
  const setDrag = (to: Drag | null) => {
    now.current = to;
    drawDrag(to);
  };
  // Where somebody put them counts until the list itself says something new.
  const was = given.map((one) => one.id).join(' ');
  const [placed, setPlaced] = useState<{ was: string; ids: readonly string[] } | null>(null);
  const rows = placed?.was === was ? placed.ids.flatMap((id) => given.find((one) => one.id === id) ?? []) : given;
  const [said, setSaid] = useState('');
  const focus = useRef<string | null>(null);
  useLayoutEffect(() => {
    if (focus.current === null) return;
    box.current?.querySelector<HTMLElement>(`[data-row="${CSS.escape(focus.current)}"] .nb-row-grip`)?.focus();
    focus.current = null;
  });

  const place = (id: string, to: number) => {
    const from = rows.findIndex((one) => one.id === id);
    const row = rows[from];
    if (!row || !onPlace || to === from || to < 0 || to >= rows.length) return;
    const ids = rows.map((one) => one.id).filter((one) => one !== id);
    ids.splice(to, 0, id);
    setPlaced({ was, ids });
    setSaid(`${row.name} is ${to + 1} of ${rows.length}`);
    Promise.resolve(onPlace(row, ids[to + 1] ?? null)).catch(() => setPlaced(null));
  };
  const down = (e: PointerEvent<HTMLElement>, id: string) => {
    if (e.button !== 0) return;
    // Holding it still is not asking for the menu of the row.
    e.stopPropagation();
    const all = [...(box.current?.querySelectorAll<HTMLElement>(':scope > [data-row]') ?? [])].map((one) => one.getBoundingClientRect());
    const from = rows.findIndex((one) => one.id === id);
    const mine = all[from];
    if (!mine) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    navigator.vibrate?.(8);
    setDrag({ id, from, to: from, by: 0, start: e.clientY, scrolled: scrollerOf(box.current)?.scrollTop ?? 0, middles: all.map((one) => one.top + one.height / 2), room: mine.height + 1 });
  };
  const follow = (e: PointerEvent<HTMLElement>, held: Drag, scrolls: boolean): Drag => {
    const outer = scrollerOf(box.current);
    const edge = outer?.getBoundingClientRect();
    // Near an end of the page it scrolls along, but only where the hand is going.
    if (outer && edge && scrolls) {
      if (e.clientY > edge.bottom - 60 && e.clientY > held.start) outer.scrollTop += 14;
      if (e.clientY < edge.top + 90 && e.clientY < held.start) outer.scrollTop -= 14;
    }
    const by = e.clientY - held.start + (outer?.scrollTop ?? 0) - held.scrolled;
    const middle = (held.middles[held.from] ?? 0) + by;
    const to = held.middles.filter((one, i) => i !== held.from && one < middle).length;
    return { ...held, by, to };
  };
  const move = (e: PointerEvent<HTMLElement>) => {
    if (now.current) setDrag(follow(e, now.current, true));
  };
  const up = (e?: PointerEvent<HTMLElement>) => {
    const held = now.current;
    setDrag(null);
    // Where they let go, because a browser may leave out the last bit of the way.
    if (held && e) place(held.id, follow(e, held, false).to);
  };
  const keys = (e: KeyboardEvent<HTMLElement>, id: string) => {
    if (e.key === 'Escape' && now.current) return up();
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (!step) return;
    e.preventDefault();
    focus.current = id;
    place(id, rows.findIndex((one) => one.id === id) + step);
  };
  return {
    rows,
    styleOf: (id) => {
      if (!drag) return undefined;
      const at = rows.findIndex((one) => one.id === id);
      if (at === drag.from) return { translate: `0 ${drag.by}px`, zIndex: 2, position: 'relative' };
      const shift = at > drag.from && at <= drag.to ? -drag.room : at < drag.from && at >= drag.to ? drag.room : 0;
      return { translate: `0 ${shift}px`, transition: 'translate 220ms var(--ease)' };
    },
    grip: (row) => onPlace && (
      <button
        type="button" className="nb-act nb-row-grip" data-kind="icon" aria-label={`Move ${row.name}`} title="Drag, or use the arrow keys"
        onPointerDown={(e) => down(e, row.id)} onPointerMove={move} onPointerUp={up} onPointerCancel={() => up()} onKeyDown={(e) => keys(e, row.id)}
      ><GripVertical size={16} aria-hidden /></button>
    ),
    said: onPlace && <p className="nb-hidden" role="status">{said}</p>,
  };
}
