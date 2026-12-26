import { type RefObject, useEffect, useLayoutEffect, useState } from 'react';

const EXTRA = 8;

/** Whatever scrolls around an element. Screens, panels and dialogs mark it. */
export const scrollerOf = (el: Element | null | undefined): HTMLElement | null => el?.closest<HTMLElement>('[data-scroll]') ?? null;

/** The last line that starts at or above a place, where lines are not equal. */
export function lineAt(tops: ArrayLike<number>, y: number): number {
  let [low, high] = [0, Math.max(0, tops.length - 1)];
  while (low < high) {
    const middle = Math.ceil((low + high) / 2);
    if ((tops[middle] ?? 0) <= y) low = middle;
    else high = middle - 1;
  }
  return low;
}

/** Which lines are in view, for a box of lines inside a scroller. They are
 * equally high, unless `tops` says where each one starts. */
export function useLines(box: RefObject<HTMLElement | null>, height: number, tops?: ArrayLike<number>): { from: number; to: number } {
  const [view, setView] = useState({ from: 0, to: 40 });
  useLayoutEffect(() => {
    const inner = box.current;
    const outer = scrollerOf(inner);
    if (!inner || height <= 0) return;
    const look = () => {
      const edge = outer?.getBoundingClientRect() ?? { top: 0 };
      const above = edge.top - inner.getBoundingClientRect().top;
      const below = above + (outer?.clientHeight ?? innerHeight);
      const from = Math.max(0, (tops ? lineAt(tops, above) : Math.floor(above / height)) - EXTRA);
      const to = Math.max(from, (tops ? lineAt(tops, below) + 1 : Math.ceil(below / height)) + EXTRA);
      setView((was) => (was.from === from && was.to === to ? was : { from, to }));
    };
    look();
    outer?.addEventListener('scroll', look, { passive: true });
    const size = new ResizeObserver(look);
    if (outer) size.observe(outer);
    size.observe(inner);
    return () => {
      outer?.removeEventListener('scroll', look);
      size.disconnect();
    };
  }, [box, height, tops]);
  return view;
}

/** Scrolls just enough to see a line that starts at `at`, clear of the bars at
 * the top and bottom. */
export function showLine(inner: HTMLElement | null, at: number, height: number): void {
  const outer = scrollerOf(inner);
  if (!outer || !inner) return;
  const top = inner.getBoundingClientRect().top - outer.getBoundingClientRect().top + outer.scrollTop + at;
  const head = Number(outer.dataset.head ?? 0) + 10;
  const foot = Number(outer.dataset.foot ?? 0) + 16;
  if (top < outer.scrollTop + head) outer.scrollTop = at < height ? 0 : top - head;
  else if (top + height > outer.scrollTop + outer.clientHeight - foot) outer.scrollTop = top + height - outer.clientHeight + foot;
}

/** The width of an element, kept up to date. 0 until it has been drawn. */
export function useWidthOf(box: RefObject<HTMLElement | null>, again: unknown = null): number {
  const [width, setWidth] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const look = () => setWidth(el.clientWidth);
    look();
    const size = new ResizeObserver(look);
    size.observe(el);
    return () => size.disconnect();
  }, [box, again]);
  return width;
}

/** A bar that stands over what scrolls, and is not in it. The wheel goes on to what is
 * below, unless that is `still`, and the scrollbar keeps its place beside the bar. A
 * bar that can be higher or lower `tells` the scroller by the name of a property. */
export function useBar(bar: RefObject<HTMLElement | null>, scroller: RefObject<HTMLElement | null>, { still = false, tells }: { still?: boolean; tells?: `--${string}` } = {}): void {
  useLayoutEffect(() => {
    const [at, outer] = [bar.current, scroller.current];
    if (!at || !outer) return;
    const look = () => {
      if (tells) outer.style.setProperty(tells, `${at.offsetHeight}px`);
      at.style.setProperty('--scrollbar', `${outer.offsetWidth - outer.clientWidth}px`);
    };
    look();
    const size = new ResizeObserver(look);
    size.observe(outer);
    if (tells) size.observe(at);
    const wheel = (e: WheelEvent) => {
      // With Control it makes the page larger.
      if (still || e.defaultPrevented || e.ctrlKey) return;
      outer.scrollTop += e.deltaY * (e.deltaMode === 1 ? 20 : e.deltaMode === 2 ? outer.clientHeight : 1);
    };
    at.addEventListener('wheel', wheel, { passive: true });
    return () => {
      size.disconnect();
      at.removeEventListener('wheel', wheel);
    };
  }, [bar, scroller, still, tells]);
}

/** Marks a bar's parent while something is under it, so it only blurs then. */
export function useUnder(scroller: RefObject<HTMLElement | null>, again: unknown = null): void {
  useEffect(() => {
    const outer = scroller.current;
    const parent = outer?.parentElement;
    if (!outer || !parent) return;
    const look = () => {
      parent.toggleAttribute('data-over', outer.scrollTop > 1);
      parent.toggleAttribute('data-under', outer.scrollTop + outer.clientHeight < outer.scrollHeight - 1);
    };
    look();
    outer.addEventListener('scroll', look, { passive: true });
    const size = new ResizeObserver(look);
    size.observe(outer);
    const all = () => {
      for (const one of outer.children) size.observe(one);
    };
    all();
    // What is loading is taller than what comes in its place, or lower.
    const others = new MutationObserver(all);
    others.observe(outer, { childList: true });
    return () => {
      outer.removeEventListener('scroll', look);
      size.disconnect();
      others.disconnect();
    };
  }, [scroller, again]);
}
