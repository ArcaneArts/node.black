// What somebody does with an event in a grid besides dragging it: keys while it
// has the focus, and its menu.

import type { KeyboardEvent, MouseEvent, PointerEvent } from 'react';
import type { Placed } from '../events.ts';
import { nudge, type Times } from './drag.ts';

/** Give the result to the element that scrolls. */
export function hands({ find, byHand, onOpen, onMove, onMenu, onRemove }: {
  find: (uid: string) => Placed | undefined;
  /** A pointer came down. */
  byHand: () => void;
  onOpen: (one: Placed, box: DOMRect) => void;
  onMove: (one: Placed, times: Times) => void;
  onMenu: (one: Placed, at: { x: number; y: number }) => void;
  onRemove: (one: Placed) => void;
}): { onClick: (event: MouseEvent) => void; onKeyDown: (event: KeyboardEvent) => void; onPointerDown: (event: PointerEvent) => void; onContextMenu: (event: MouseEvent) => void } {
  const under = (target: EventTarget): { one: Placed; box: DOMRect } | null => {
    const block = (target as HTMLElement).closest<HTMLElement>('[data-uid]');
    const one = block && find(block.dataset.uid ?? '');
    return one ? { one, box: block.getBoundingClientRect() } : null;
  };
  return {
    // Enter on something that has the focus. A pointer has done its work already.
    onClick: (event) => {
      const it = event.detail === 0 ? under(event.target) : null;
      if (it) onOpen(it.one, it.box);
    },
    onKeyDown: (event) => {
      const it = under(event.target);
      if (!it) return;
      const times = nudge(event, it.one);
      if (times) onMove(it.one, times);
      else if (event.key === 'Backspace' || event.key === 'Delete') onRemove(it.one);
      else if (event.key === 'ContextMenu' || event.key === 'F10' && event.shiftKey) onMenu(it.one, { x: it.box.left + 24, y: Math.min(it.box.bottom, it.box.top + 40) });
      else return;
      event.preventDefault();
      event.stopPropagation();
    },
    // The page around this has a menu of its own, which also opens for a finger
    // that holds. In here holding makes an event or lifts one.
    onPointerDown: (event) => {
      byHand();
      if (event.pointerType !== 'mouse') event.stopPropagation();
    },
    onContextMenu: (event) => {
      const byFinger = (event.nativeEvent as globalThis.PointerEvent).pointerType === 'touch';
      if (byFinger) event.preventDefault();
      if (byFinger || under(event.target)) event.stopPropagation();
    },
  };
}
