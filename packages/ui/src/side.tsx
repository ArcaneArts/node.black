// One group of places in the sidebar. Some can be put in order, by dragging one or
// with the keyboard.

import { ChevronDown, ChevronUp } from 'lucide-react';
import { type KeyboardEvent, type PointerEvent, useLayoutEffect, useRef, useState } from 'react';
import { More, readyAll } from './acts.tsx';
import { useLink } from './host.tsx';
import { Count, LeadMark, SyncMark } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import type { Place, PlaceGroup } from './shell.tsx';
import type { At } from './types.ts';

/** How far the mouse goes before it is dragging and not pressing. */
const FAR = 4;

interface Drag {
  id: string;
  from: number;
  to: number;
  /** How far it is from where it was. */
  by: number;
  /** From one place to the next. */
  step: number;
}

export function SideGroup({ group: { name, places, acts = [], onMove, more }, at }: { group: PlaceGroup; at: string }) {
  const box = useRef<HTMLDivElement>(null);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [said, setSaid] = useState('');
  /** The place that moved by key, which keeps the keyboard. */
  const moved = useRef<string | null>(null);
  const order = places.map((one) => one.id).join(' ');
  useLayoutEffect(() => {
    const id = moved.current;
    moved.current = null;
    if (id) box.current?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id)}"] > a`)?.focus();
  }, [order]);
  const byKey = (e: KeyboardEvent, one: Place, i: number) => {
    const to = i + (e.key === 'ArrowUp' ? -1 : 1);
    if (!onMove || !e.altKey || !['ArrowUp', 'ArrowDown'].includes(e.key)) return;
    // On a page, the same keys go to the folder above, or to the next talk.
    e.preventDefault();
    e.stopPropagation();
    if (to < 0 || to >= places.length) return;
    moved.current = one.id;
    setSaid(`${one.name} is ${to + 1} of ${places.length}`);
    onMove(one.id, to);
  };
  const shift = (i: number): number | undefined => {
    if (!drag) return undefined;
    if (i === drag.from) return drag.by;
    if (i > drag.from && i <= drag.to) return -drag.step;
    if (i < drag.from && i >= drag.to) return drag.step;
    return 0;
  };
  return (
    <div ref={box} className="nb-side-group" data-dragging={drag ? '' : undefined}>
      {name && <h2>{name}</h2>}
      {places.map((one, i) => (
        <PlaceRow
          key={one.id} place={one} acts={acts} current={at === one.id} shift={shift(i)} held={drag?.id === one.id}
          onKeyDown={onMove && ((e) => byKey(e, one, i))}
          onDrag={onMove && places.length > 1 ? (by, step) => setDrag({ id: one.id, from: i, by, step, to: Math.max(0, Math.min(places.length - 1, i + Math.round(by / step))) }) : undefined}
          onDrop={(counts) => {
            if (counts && drag && drag.to !== drag.from) onMove?.(drag.id, drag.to);
            setDrag(null);
          }}
        />
      ))}
      {more && <button type="button" className="nb-place nb-place-more" onClick={more.does}>{more.less ? <ChevronUp size={17} strokeWidth={1.6} aria-hidden /> : <ChevronDown size={17} strokeWidth={1.6} aria-hidden />}<span>{more.less ? 'Show fewer' : 'Show more'}</span></button>}
      {onMove && <span className="nb-hidden" role="status">{said}</span>}
    </div>
  );
}

function PlaceRow({ place, acts, current, shift, held, onKeyDown, onDrag, onDrop }: {
  place: Place;
  acts: NonNullable<PlaceGroup['acts']>;
  current: boolean;
  shift: number | undefined;
  held: boolean;
  onKeyDown: ((e: KeyboardEvent) => void) | undefined;
  onDrag: ((by: number, step: number) => void) | undefined;
  onDrop: (counts: boolean) => void;
}) {
  const link = useLink();
  const [menu, setMenu] = useState(false);
  const has = readyAll(acts, place).length > 0;
  const open = (from: At) => {
    setMenu(true);
    openMenu({ at: from, about: place.name, acts, on: place, onClose: () => setMenu(false) });
  };
  const { ended, on } = useMenuOn(has ? open : undefined);
  const grip = useRef<{ y: number; step: number; far: boolean } | null>(null);
  /** Letting go of something is no press on it. */
  const dropped = useRef(false);
  const inner = (
    <>
      <LeadMark lead={place} size={place.face ? 14 : 17} />
      <span title={place.name.length > 22 ? place.name : undefined}>{place.name}</span>
      {place.count !== undefined && <Count of={place.count} loud={place.loud ?? false} />}
      {place.sync && <SyncMark sync={place.sync} />}
    </>
  );
  const { onClick, ...to } = link(place.to);
  const news = (place.loud && place.count !== 0) || undefined;
  if (!has && !onDrag) return <a className="nb-place" {...to} onClick={onClick} aria-current={current ? 'page' : undefined} data-news={news}>{inner}</a>;
  const pulls = onDrag && {
    onPointerDown: (e: PointerEvent<HTMLAnchorElement>) => {
      // A finger that holds it opens the menu, which has the same in words.
      if (e.button !== 0 || e.pointerType === 'touch') return;
      const row = e.currentTarget.parentElement as HTMLElement;
      const next = (row.nextElementSibling ?? row.previousElementSibling) as HTMLElement | null;
      grip.current = { y: e.clientY, step: next ? Math.abs(next.offsetTop - row.offsetTop) || row.offsetHeight : row.offsetHeight, far: false };
      e.currentTarget.setPointerCapture(e.pointerId);
    },
    onPointerMove: (e: PointerEvent) => {
      const { current: it } = grip;
      if (!it) return;
      const by = e.clientY - it.y;
      if (!it.far && Math.abs(by) < FAR) return;
      it.far = true;
      onDrag(by, it.step);
    },
    onPointerUp: () => {
      dropped.current = grip.current?.far === true;
      grip.current = null;
      if (dropped.current) onDrop(true);
    },
    onPointerCancel: () => { grip.current = null; onDrop(false); },
  };
  return (
    <div className="nb-place-row" data-id={place.id} data-menu={menu || undefined} data-held={held || undefined} style={shift === undefined ? undefined : { translate: `0 ${shift}px` }} {...on}>
      <a
        className="nb-place" {...to} aria-current={current ? 'page' : undefined} data-news={news} draggable={false}
        {...(onKeyDown && { onKeyDown, 'aria-keyshortcuts': 'Alt+ArrowUp Alt+ArrowDown' })} {...pulls}
        onClick={(e) => {
          if (dropped.current || ended()) {
            dropped.current = false;
            e.preventDefault();
            return;
          }
          onClick?.(e);
        }}
      >
        {inner}
      </a>
      {has && <More about={place.name} onPress={open} />}
    </div>
  );
}
