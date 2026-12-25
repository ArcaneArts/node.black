// Going back, the way each phone does it.

import { backStill } from '@node-black/app';

const EDGE = 24;

/** Android's Back closes an open menu or dialog first. `PhonePlugin.kt` asks here. */
export function closeOnBack(): void {
  Object.assign(window, { nbkBack: () => {
    if (!document.querySelector('[role=dialog], [role=alertdialog], [role=menu], [role=listbox]')) return false;
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    return true;
  } });
}

/** Dragging from the left edge. The page follows the finger and lets go either way. Android does
 * this by itself, and the web view of an iPhone does not for pages like ours. */
export function swipeBack(): void {
  let from = -1;
  let x = 0;
  /** Pixels a millisecond, over the last few moves. */
  let speed = 0;
  let at = 0;
  const page = () => document.getElementById('root')!;
  const settle = (to: string, then?: () => Promise<void>) => {
    const { style } = page();
    style.transition = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'none' : 'transform .2s cubic-bezier(.2, .8, .2, 1)';
    style.transform = to;
    setTimeout(() => void (async () => {
      // The page before it is drawn while this one is still out of sight.
      await then?.();
      style.transition = style.transform = '';
    })(), 200);
  };
  addEventListener('touchstart', (e) => {
    const [touch, more] = e.touches;
    // The first page has nothing behind it, and a menu or a dialog closes in its own way.
    if (!touch || more || touch.clientX > EDGE || !navigationBehind() || document.querySelector('[role=dialog], [role=menu]')) return;
    from = touch.clientX;
    [x, speed, at] = [0, 0, e.timeStamp];
    page().style.transition = 'none';
    e.preventDefault();
  }, { passive: false });
  addEventListener('touchmove', (e) => {
    const [touch] = e.touches;
    if (from < 0 || !touch) return;
    const now = Math.max(0, touch.clientX - from);
    speed = speed * 0.4 + ((now - x) / Math.max(1, e.timeStamp - at)) * 0.6;
    [x, at] = [now, e.timeStamp];
    page().style.transform = `translateX(${x}px)`;
    e.preventDefault();
  }, { passive: false });
  const end = () => {
    if (from < 0) return;
    from = -1;
    if (x > innerWidth * 0.35 || speed > 0.5) settle('translateX(100%)', backStill);
    else settle('');
  };
  addEventListener('touchend', end);
  // The system took the touch for something of its own.
  addEventListener('touchcancel', () => {
    if (from >= 0) settle('');
    from = -1;
  });
}

/** Whether there is a page to go back to. `history.length` also counts what is ahead. */
function navigationBehind(): boolean {
  const { navigation } = window as { navigation?: { canGoBack: boolean } };
  return navigation ? navigation.canGoBack : history.length > 1;
}
