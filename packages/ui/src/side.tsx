// One group of places in the sidebar. Some can be put in order, by dragging one or
// with the keyboard, and some open up like an accordion.

import { ChevronDown, ChevronUp } from 'lucide-react';
import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from 'react';
import './side.css';
import { type Acts, More, readyAll } from './acts.tsx';
import { useLink } from './host.tsx';
import { Count, LeadMark, SyncMark } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import { Naming, useNaming } from './naming.tsx';
import type { Place, PlaceGroup } from './shell.tsx';
import type { At } from './types.ts';

/** What stands below a place while it is open, such as each calendar below
 * Calendar. */
export interface Inside {
  /** Whether it is open. What was in it stays there until it has closed. */
  open: boolean;
  /** The first five of them are shown, and the rest behind "Show more". */
  places: readonly Place[];
  /** The one somebody is at. Left out while they are at all of them together. */
  at?: string | undefined;
  /** What can be done to one of them. */
  acts?: Acts<Place>;
}

/** How far the mouse goes before it is dragging and not pressing. */
const FAR = 4;
/** How many stand below a place at first. */
const FEW = 5;

interface Drag {
  id: string;
  from: number;
  to: number;
  /** How far it is from where it was. */
  by: number;
  /** From one place to the next. */
  step: number;
}

export function SideGroup({ group: { name, places, acts = [], onMove, more, few }, at }: { group: PlaceGroup; at: string }) {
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
    <div ref={box} className="nb-side-group" data-dragging={drag ? '' : undefined} onKeyDown={walk}>
      {name && <h2>{name}</h2>}
      {few ? <InsideOf inside={{ open: true, places, at, acts }} /> : places.map((one, i) => one.inside ? <Opens key={one.id} place={one} inside={one.inside} acts={acts} current={at === one.id} /> : (
        <PlaceRow
          key={one.id} place={one} acts={acts} current={at === one.id && 'page'} shift={shift(i)} held={drag?.id === one.id}
          onKeyDown={onMove && ((e) => byKey(e, one, i))}
          onDrag={onMove && places.length > 1 ? (by, step) => setDrag({ id: one.id, from: i, by, step, to: Math.max(0, Math.min(places.length - 1, i + Math.round(by / step))) }) : undefined}
          onDrop={(counts) => {
            if (counts && drag && drag.to !== drag.from) onMove?.(drag.id, drag.to);
            setDrag(null);
          }}
        />
      ))}
      {more && <MoreOf {...more} />}
      {onMove && <span className="nb-hidden" role="status">{said}</span>}
    </div>
  );
}

const MoreOf = ({ less, does }: { less: boolean; does: () => void }) => (
  <button type="button" className="nb-place nb-place-more" onClick={does}>{less ? <ChevronUp size={17} strokeWidth={1.6} aria-hidden /> : <ChevronDown size={17} strokeWidth={1.6} aria-hidden />}<span>{less ? 'Show fewer' : 'Show more'}</span></button>
);

/** Up and down go from one place to the next. Right goes into one that opens up,
 * or opens it by going there, and left goes back out. */
function walk(e: KeyboardEvent<HTMLElement>): void {
  if (e.defaultPrevented || e.altKey || e.metaKey || e.ctrlKey || e.shiftKey || !['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'].includes(e.key)) return;
  const now = (e.target as HTMLElement).closest<HTMLElement>('.nb-place');
  if (!now) return;
  // On a page, the same keys go to the next week or the next talk.
  e.preventDefault();
  e.stopPropagation();
  const outer = now.closest('.nb-fold')?.closest('.nb-opens')?.querySelector<HTMLElement>('.nb-place');
  if (e.key === 'ArrowLeft') return outer?.focus();
  if (e.key === 'ArrowRight') {
    const opens = now.getAttribute('aria-expanded');
    if (opens === 'false') now.click();
    if (opens === 'true') now.closest('.nb-opens')?.querySelector<HTMLElement>('.nb-fold .nb-place')?.focus();
    return;
  }
  const all = [...(now.closest('.nb-side') ?? e.currentTarget).querySelectorAll<HTMLElement>('.nb-side-group .nb-place')].filter((one) => !one.closest('[inert]'));
  all[all.indexOf(now) + (e.key === 'ArrowUp' ? -1 : 1)]?.focus();
}

/** A place with others below it. */
function Opens({ place, inside, acts, current }: { place: Place; inside: Inside; acts: NonNullable<PlaceGroup['acts']>; current: boolean }) {
  const id = useId();
  const within = inside.open && inside.at !== undefined;
  // Each time it opens it begins anew, also while it was still closing.
  const turn = useRef({ open: false, number: 0 });
  if (inside.open && !turn.current.open) turn.current.number += 1;
  turn.current.open = inside.open;
  return (
    <div className="nb-opens">
      <PlaceRow place={place} acts={acts} current={within ? 'true' : current && 'page'} opens={{ id, open: inside.open }} />
      <Fold id={id} name={place.name} open={inside.open}><InsideOf key={turn.current.number} inside={inside} /></Fold>
    </div>
  );
}

function InsideOf({ inside: { places, at, acts = [] } }: { inside: Inside }) {
  const [asked, setAsked] = useState<{ all: boolean; at: string | undefined } | null>(null);
  // Somebody who is at the seventh sees where they are, unless they have just closed
  // the rest there.
  const isFar = places.findIndex((one) => one.id === at) >= FEW;
  const all = asked?.all || (isFar && (asked === null || asked.at !== at));
  const row = (one: Place) => <PlaceRow key={one.id} place={one} acts={acts} current={one.id === at && 'page'} named />;
  return (
    <>
      {places.slice(0, FEW).map(row)}
      {places.length > FEW && <Fold open={all}>{places.slice(FEW).map(row)}</Fold>}
      {places.length > FEW && <MoreOf less={all} does={() => setAsked({ all: !all, at })} />}
    </>
  );
}

/** Opens downward like an accordion: the room grows, and all that is in it shows up
 * with it. It closes the same way, and is empty after that. */
function Fold({ id, name, open, children }: { id?: string; name?: string; open: boolean; children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const last = useRef<ReactNode>(null);
  const [, setEmptied] = useState(0);
  if (open) last.current = children;
  useEffect(() => {
    if (open || last.current === null) return;
    let isOver = false;
    const empty = () => {
      if (isOver) return;
      last.current = null;
      setEmptied((was) => was + 1);
    };
    // Nothing moves for somebody who does not want that.
    void Promise.allSettled((box.current?.getAnimations() ?? []).map((one) => one.finished)).then(empty);
    return () => { isOver = true; };
  }, [open]);
  return (
    <div ref={box} id={id} className="nb-fold" data-open={open || undefined} inert={!open} {...(name !== undefined && { role: 'group', 'aria-label': name })}>
      <div>{open ? children : last.current}</div>
    </div>
  );
}

function PlaceRow({ place, acts, current, opens, named = false, shift, held = false, onKeyDown, onDrag, onDrop = () => {} }: {
  place: Place;
  acts: NonNullable<PlaceGroup['acts']>;
  /** `true` if somebody is at something below it. */
  current: 'page' | 'true' | false;
  opens?: { id: string; open: boolean };
  /** Its ID is that of a node, which can get another name right here. */
  named?: boolean;
  shift?: number | undefined;
  held?: boolean;
  onKeyDown?: ((e: KeyboardEvent) => void) | undefined;
  onDrag?: ((by: number, step: number) => void) | undefined;
  onDrop?: (counts: boolean) => void;
}) {
  const link = useLink();
  const naming = useNaming(named ? place.id : undefined, 'side');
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
  const marks = { 'aria-current': current || undefined, 'data-news': (place.loud && place.count !== 0) || undefined, ...(opens && { 'aria-expanded': opens.open, 'aria-controls': opens.id }) };
  if (naming) return <div className="nb-place"><LeadMark lead={place} size={place.face ? 14 : 17} /><Naming name={place.name} {...naming} /></div>;
  if (!has && !onDrag) return <a className="nb-place" {...to} onClick={onClick} {...marks}>{inner}</a>;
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
        className="nb-place" {...to} {...marks} draggable={false}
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
