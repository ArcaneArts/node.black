import { type RefObject, useLayoutEffect, useState } from 'react';

const EXTRA = 8;

/** Which lines are in view, for a box of equal lines inside a scroller. */
export function useLines(scroller: RefObject<HTMLElement | null>, box: RefObject<HTMLElement | null>, height: number) {
  const [view, setView] = useState({ from: 0, to: 40 });
  useLayoutEffect(() => {
    const outer = scroller.current;
    const inner = box.current;
    if (!outer || !inner || height <= 0) return;
    const look = () => {
      const above = outer.getBoundingClientRect().top - inner.getBoundingClientRect().top;
      const from = Math.max(0, Math.floor(above / height) - EXTRA);
      const to = Math.max(from, Math.ceil((above + outer.clientHeight) / height) + EXTRA);
      setView((was) => (was.from === from && was.to === to ? was : { from, to }));
    };
    look();
    outer.addEventListener('scroll', look, { passive: true });
    const size = new ResizeObserver(look);
    size.observe(outer);
    size.observe(inner);
    return () => {
      outer.removeEventListener('scroll', look);
      size.disconnect();
    };
  }, [scroller, box, height]);
  return view;
}

/** Scrolls just enough to see a line, clear of the bar at the top. */
export function showLine(outer: HTMLElement | null, inner: HTMLElement | null, line: number, height: number) {
  if (!outer || !inner) return;
  const top = inner.getBoundingClientRect().top - outer.getBoundingClientRect().top + outer.scrollTop + line * height;
  const head = 74;
  const foot = innerWidth < 700 ? 90 : 16;
  if (top < outer.scrollTop + head) outer.scrollTop = line === 0 ? 0 : top - head;
  else if (top + height > outer.scrollTop + outer.clientHeight - foot) outer.scrollTop = top + height - outer.clientHeight + foot;
}
