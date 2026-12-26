// The edge of what stands beside a page. It can be pulled, within strict limits, and
// the width is the same on every page and kept for this device.

import { type CSSProperties, type KeyboardEvent, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './edge.css';
import { held } from './store.ts';

/** How much a page needs beside a panel. `ROOMY` in `width.ts` leaves this much. */
const PAGE = 532;
/** In pixels. `way` is where the mouse goes to make it wider, and `room` is how wide it
 * may be in a box of that width. `screen.css` has the same limits. */
const SIDES = {
  panel: { normal: 336, least: 280, way: -1, room: (box: number) => Math.min(520, box - PAGE) },
  list: { normal: 264, least: 220, way: 1, room: (box: number) => Math.min(380, Math.max(264, box - PAGE - 336)) },
} as const;
type Side = keyof typeof SIDES;

const KEY = 'widths';
function read(): Partial<Record<Side, number>> {
  try {
    const it = JSON.parse(localStorage.getItem(KEY) ?? '{}') as Partial<Record<Side, unknown>> | null;
    return Object.fromEntries(Object.entries(it ?? {}).filter(([, wide]) => typeof wide === 'number' && Number.isFinite(wide)));
  } catch {
    return {};
  }
}
// Even asking whether there is a storage is refused in the frame of a small app, so that
// is asked in `read` too.
const kept = held(read());
function keep(side: Side, wide: number | undefined): void {
  const { [side]: _, ...rest } = kept.get();
  kept.set(() => (wide === undefined ? rest : { ...rest, [side]: wide }));
  try { localStorage.setItem(KEY, JSON.stringify(kept.get())); } catch { /* a private window */ }
}

/** For the box that has both in it. */
export function useWide(side: Side): CSSProperties {
  const wide = kept.use()[side];
  return wide === undefined ? {} : { [`--${side}-wide`]: `${wide}px` };
}

/** A press this soon after the last one puts it back. */
const TWICE = 400;
/** How far a key goes, and with Shift. */
const [STEP, FAR] = [16, 64];

/** Stands between the two in their box, right before a panel or after a list. */
export function Edge({ side, name }: { side: Side; name: string }) {
  const { normal, least, way, room } = SIDES[side];
  const line = useRef<HTMLDivElement>(null);
  const hold = useRef<{ x: number; from: number; moved: boolean } | null>(null);
  const last = useRef(0);
  const [now, setNow] = useState<{ wide: number; most: number }>({ wide: normal, most: normal });
  const box = () => line.current?.parentElement;
  const beside = () => (side === 'panel' ? line.current?.nextElementSibling : line.current?.previousElementSibling) as HTMLElement | null | undefined;
  const wide = () => beside()?.offsetWidth ?? normal;
  const most = () => Math.max(least, room(box()?.clientWidth ?? 0));
  useLayoutEffect(() => {
    const at = beside();
    if (!at) return;
    const look = () => { const next = { wide: wide(), most: most() }; setNow((was) => (was.wide === next.wide && was.most === next.most ? was : next)); };
    look();
    const size = new ResizeObserver(look);
    size.observe(at);
    const both = box();
    if (both) size.observe(both);
    return () => size.disconnect();
  }, [side]);
  const still = () => { hold.current = null; line.current?.removeAttribute('data-held'); document.documentElement.removeAttribute('data-resizing'); };
  // The page may go away under the hand.
  useEffect(() => () => document.documentElement.removeAttribute('data-resizing'), []);

  const put = (to: number) => {
    const next = Math.round(Math.min(most(), Math.max(least, to)));
    // The page is as wide as this right away. What React knows follows at the end.
    box()?.style.setProperty(`--${side}-wide`, `${next}px`);
    return next;
  };
  const back = () => { box()?.style.removeProperty(`--${side}-wide`); keep(side, undefined); };
  const down = (e: PointerEvent) => {
    if (e.button !== 0) return;
    // Or words are marked on the way.
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    hold.current = { x: e.clientX, from: wide(), moved: false };
    e.currentTarget.setAttribute('data-held', '');
    document.documentElement.setAttribute('data-resizing', '');
  };
  const move = (e: PointerEvent) => {
    const { current: it } = hold;
    if (!it) return;
    const by = (e.clientX - it.x) * way;
    if (!it.moved && Math.abs(by) < 3) return;
    it.moved = true;
    put(it.from + by);
  };
  const up = (e: PointerEvent) => {
    const { current: it } = hold;
    if (!it) return;
    still();
    if (it.moved) return keep(side, wide());
    if (e.type === 'pointerup' && e.timeStamp - last.current < TWICE) back();
    last.current = e.timeStamp;
  };
  const press = (e: KeyboardEvent) => {
    if (e.altKey || e.metaKey || e.ctrlKey) return;
    const step = (e.shiftKey ? FAR : STEP) * way;
    const to = { ArrowRight: wide() + step, ArrowLeft: wide() - step, Home: least, End: most() }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    e.stopPropagation();
    const next = put(to);
    keep(side, next);
    // Whoever hears it hears the new one.
    setNow({ wide: next, most: most() });
  };
  return (
    <div
      ref={line} className="nb-edge" role="separator" aria-orientation="vertical" tabIndex={0} aria-label={`Width of ${name}`}
      aria-valuemin={least} aria-valuemax={now.most} aria-valuenow={now.wide}
      onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onLostPointerCapture={up} onKeyDown={press}
    />
  );
}
