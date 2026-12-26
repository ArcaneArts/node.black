// What somebody uses right now. A click says itself whether it was a finger, but
// Safari says so only in new versions, and not always. So this remembers what came
// down on the page last.

let last = 'mouse';
if (typeof window !== 'undefined') {
  addEventListener('pointerdown', (e) => { last = e.pointerType; }, { capture: true, passive: true });
  addEventListener('keydown', () => { last = 'key'; }, { capture: true, passive: true });
}

/** For a click or a menu that opens: whether it came from a finger or a pen. */
export const byFinger = (): boolean => last === 'touch' || last === 'pen';
