import { type CSSProperties, type PointerEvent, type ReactNode, useRef, useState } from 'react';
import { type Acts, ready } from './acts.tsx';

const FAR = 76;
/** On a phone, a finger from here goes back a page. */
const EDGE = 24;

/** Whether a finger comes from the left edge, which belongs to the phone. */
export const isFromEdge = (e: { pointerType: string; clientX: number }): boolean => e.pointerType !== 'mouse' && e.clientX < EDGE;

/** A finger that pulls a row aside does one of its actions. */
export function useSwipe<T>(ways: { left?: string; right?: string } | undefined, acts: Acts<T>, on: T, cancelHold: () => void) {
  const [dx, draw] = useState(0);
  /** Where the finger is, even if the row has not been drawn there yet. */
  const now = useRef(0);
  const setDx = (to: number) => {
    now.current = to;
    draw(to);
  };
  const hand = useRef<{ x: number; y: number; going: boolean } | null>(null);
  const moved = useRef(false);
  const actionFor = (by: number) => {
    const id = by < 0 ? ways?.left : by > 0 ? ways?.right : undefined;
    const found = id ? acts.find((one) => one !== '-' && one.id === id) : undefined;
    const now = found && found !== '-' ? ready(found, on) : null;
    return now && now.not === undefined ? now : null;
  };
  const shown = dx === 0 ? null : actionFor(dx);
  const Shape = shown?.icon;
  const behind: { side: 'left' | 'right'; far: boolean; icon: ReactNode; label: string } | null = shown
    ? { side: dx > 0 ? 'left' : 'right', far: Math.abs(dx) > FAR, icon: Shape && <Shape size={20} aria-hidden />, label: shown.label }
    : null;
  type Handlers = Record<'onPointerDown' | 'onPointerMove' | 'onPointerUp' | 'onPointerCancel', (e: PointerEvent) => void>;

  return {
    behind,
    style: (dx === 0 ? {} : { translate: `${dx}px 0`, transition: 'none' }) satisfies CSSProperties,
    /** True once, for the tap that ends a swipe. */
    ended: () => {
      const was = moved.current;
      moved.current = false;
      return was;
    },
    /** Adds to the handlers a row already has. */
    on: (first: Pick<Handlers, 'onPointerDown' | 'onPointerMove'> & { onPointerUp: () => void; onPointerCancel: () => void }): Partial<Handlers> => (ways === undefined ? {} : {
      onPointerDown: (e) => {
        first.onPointerDown(e);
        moved.current = false;
        hand.current = e.pointerType === 'mouse' || isFromEdge(e) ? null : { x: e.clientX, y: e.clientY, going: false };
      },
      onPointerMove: (e) => {
        first.onPointerMove(e);
        const start = hand.current;
        if (!start) return;
        const by = e.clientX - start.x;
        if (!start.going) {
          if (Math.abs(e.clientY - start.y) > 10) hand.current = null;
          else if (Math.abs(by) > 12 && actionFor(by)) {
            start.going = true;
            moved.current = true;
            cancelHold();
            e.currentTarget.setPointerCapture(e.pointerId);
          }
        }
        if (start.going) {
          const next = actionFor(by) ? by : 0;
          if (Math.abs(next) > FAR !== Math.abs(now.current) > FAR) navigator.vibrate?.(6);
          setDx(next);
        }
      },
      onPointerUp: () => {
        first.onPointerUp();
        hand.current = null;
        const by = now.current;
        setDx(0);
        if (Math.abs(by) > FAR) actionFor(by)?.does();
      },
      onPointerCancel: () => {
        first.onPointerCancel();
        hand.current = null;
        setDx(0);
      },
    }),
  };
}
