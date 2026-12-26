// How a screen comes in: whatever is in sight fades up, one after the other, in the
// order it is read. Every screen has it, and none has to do anything for it.
//
// Only when it loads. That is when it is new on the page, when somebody went
// somewhere else on it (`travel`), and when something takes the place of a
// `Loading`. Never by scrolling, by typing, because one more came to a list, or while
// somebody goes through one with the arrow keys.
//
// How long it takes stands in base.css, for this and for what a style sheet moves.
//
// A canvas can say more about what is in it, with `data-enter`:
//   one     comes in as one, however much is in it
//   each    every child comes in by itself, such as the lines of a text
//   parts   only what is marked `one` in it comes in, such as events in a grid
//   still   nothing in it does

import { isCalm } from './width.ts';

/** More than this do not move by themselves. Then some of them go together. */
const MANY = 40;
/** What comes this soon after the first of it still belongs to the same screen. */
const SOON = 300;
/** Higher than this, a box is looked into, and does not come in as one. */
const LOW = 72;
/** With more children than this, the ones in sight are searched and not counted. */
const LONG = 64;

const STILL = '.nb-bar, .nb-edge, .nb-foot, .nb-footed-foot, .nb-float, .nb-pull, .nb-loading, .nb-hidden, .nb-thread-down, [data-next], [data-enter=still]';
/** One of many. If others are there already, it came later than the screen. */
const ITEM = '[role=listitem], [role=row], [role=option], [role=rowgroup] > *, [role=log] > *, [data-enter=one], [data-enter=each] > *, article';
const LIST = '[role=list], [role=treegrid], [role=grid], [role=rowgroup], [role=listbox], [role=log], [data-enter=each]';
const WAITS = '.nb-loading, [aria-busy=true]';
const BOXES = new Set(['DIV', 'SECTION', 'MAIN', 'FORM', 'FIELDSET', 'UL', 'OL', 'DL', 'TABLE', 'TBODY', 'ASIDE', 'NAV']);

interface Edge { top: number; right: number; bottom: number; left: number }
interface Part {
  el: Element;
  top: number;
  left: number;
  /** A line of a card. They come as one, and none of them moves, or there would be
   * gaps between them. */
  card?: 'first' | 'more' | undefined;
}
interface Entrance {
  /** Somebody went somewhere, and this may be a part of where they are now. */
  again: () => void;
  end: () => void;
  gone: () => void;
}

const entrances = new Map<Element, Entrance>();
/** What is on its way right now. */
const moving = new Map<Element, Animation>();
/** Nothing comes in twice. */
const came = new WeakSet<Element>();
/** A finger has moved the page here already, and nothing on it moves again. */
let moved = false;
let since = 0;
/** When somebody last pressed a key that leads through a list or writes, or 0 if they
 * have pressed something since, with the mouse, a finger or Enter. */
let keyAt = 0;
/** Somebody goes through a list with the keys, and what they look at just changes. */
const goesThrough = (): boolean => keyAt > since;

/** When somebody last went somewhere. */
export const arrivedAt = (): number => since;

/** Somebody goes to another page. Call it right before the page changes. */
export function arrive(still: boolean): void {
  moved = still;
  since = performance.now();
  for (const one of entrances.values()) still ? one.end() : one.again();
}

/** What the element is around. A dialog has a way of its own to come in, so only what it
 * had to wait for does. What stands beside a page changes while the page stays. */
type Kind = 'screen' | 'beside' | 'dialog';
const around = (kind: Kind) => (el: HTMLElement | null) => {
  if (!el) return;
  const one = enter(el, kind);
  entrances.set(el, one);
  return () => {
    one.gone();
    entrances.delete(el);
  };
};
/** The `ref` of the element around a screen, of a panel beside it, and of a dialog. */
export const [asScreen, asBeside, asDialog] = [around('screen'), around('beside'), around('dialog')];

/** How far something is from where it will be, for whoever measures it now. */
export function shiftOf(el: Element): number {
  let far = 0;
  if (moving.size === 0) return far;
  for (let at: Element | null = el; at && !at.matches('[data-scroll]'); at = at.parentElement) {
    if (moving.has(at)) far += Number.parseFloat(getComputedStyle(at).translate.split(' ')[1] ?? '') || 0;
  }
  return far;
}

function enter(root: HTMLElement, kind: Kind): Entrance {
  /** Nothing of it is there yet, so all of it is new. */
  let whole = kind !== 'dialog';
  /** Until then, all that is new belongs to it. */
  let until = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waits: Element[] = [];
  let wave = { from: 0, many: 0 };
  /** A grid that goes on without an end draws a little more than there is to see. That
   * is new as well once somebody goes there. */
  let stood: Set<Element> | null = null;
  /** Below something that is not there yet. It would jump once that comes, so it stays
   * out of sight for a moment, and then comes in after it. */
  let below: { one: Part; hides: Animation }[] = [];

  const watch = new MutationObserver((all) => look(all));
  /** What was held back, wherever it stands now. */
  const free = (): Part[] => below.splice(0).flatMap(({ one, hides }) => {
    hides.cancel();
    const { top, left } = one.el.getBoundingClientRect();
    return one.el.isConnected ? [{ ...one, top, left }] : [];
  });
  const end = () => {
    watch.disconnect();
    clearTimeout(timer);
    free();
    waits = [];
    whole = false;
  };
  const endSoon = () => {
    until = performance.now() + SOON;
    clearTimeout(timer);
    timer = setTimeout(() => {
      play(free(), wave);
      if (waits.length === 0) end();
    }, SOON);
  };
  const look = (all: readonly MutationRecord[]) => {
    // What it waited for is here, however long that took.
    const arrived = waits.some((one) => !root.contains(one) || !one.matches(WAITS));
    waits = [...root.querySelectorAll(WAITS)].filter((one) => within(one, root));
    if (whole || arrived || performance.now() < until) {
      const { innerWidth: right, innerHeight: bottom } = window;
      const drawn = stood && gridsIn(root).flatMap((grid) => marked(grid, { top: 0, left: 0, right, bottom })).filter(({ el }) => !stood?.has(el));
      stood = null;
      const found = whole ? partsIn(root, [root]) : partsIn(root, added(all, root), drawn ?? []);
      const parts = [...found, ...free()].sort(asRead);
      if (parts.length > 0) {
        const holes = whole || performance.now() < until ? waits.filter((one) => one.matches('.nb-loading')).map((one) => one.getBoundingClientRect()) : [];
        const isBelow = ({ el, top, left }: Part) => holes.some((hole) => hole.height > 0 && top >= hole.top && left < hole.right && el.getBoundingClientRect().right > hole.left);
        const now: Part[] = [];
        for (const one of parts) {
          if (!isBelow(one)) {
            now.push(one);
            continue;
          }
          const hides = one.el.animate([{ opacity: 0 }, { opacity: 0 }], { duration: SOON });
          hides.pause();
          below.push({ one, hides });
        }
        play(now, wave);
        if (whole) endSoon();
        whole = false;
      }
    }
    if (!whole && waits.length === 0 && performance.now() >= until) end();
  };
  const begin = () => {
    listen();
    if (moved || goesThrough() || isCalm()) return false;
    watch.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ['aria-busy'] });
    return true;
  };
  // Once everything around it has drawn too, and before anybody sees it.
  if (begin()) queueMicrotask(() => { if (whole || kind === 'dialog') look([]); });
  /** What the panel has shown. If nothing of that is left, it is about something else. */
  const known = new WeakSet<Element>();
  const turn = () => {
    const now = [...root.children].filter((one) => !one.matches('[data-next]'));
    const isNew = now.length > 0 && !now.some((one) => known.has(one));
    for (const one of now) known.add(one);
    if (!isNew) return false;
    end();
    wave = { from: 0, many: 0 };
    return begin();
  };
  const turns = new MutationObserver(() => {
    if (!turn()) return;
    whole = true;
    look([]);
  });
  if (kind === 'beside') {
    for (const one of root.children) known.add(one);
    turns.observe(root, { childList: true });
  }
  return {
    end,
    gone: () => {
      end();
      turns.disconnect();
    },
    again: () => {
      wave = { from: 0, many: 0 };
      free();
      if (kind === 'dialog' || !begin()) return;
      stood = new Set();
      for (const grid of gridsIn(root)) {
        const sight = { top: 0, left: 0, right: innerWidth, bottom: innerHeight };
        const seen = new Set(marked(grid, sight).map(({ el }) => el));
        for (const one of grid.querySelectorAll('[data-enter=one]')) seen.has(one) ? stood.add(one) : came.delete(one);
      }
      waits = [...root.querySelectorAll(WAITS)];
      endSoon();
    },
  };
}

/** Whether something belongs to this screen, and not to one inside of it. */
function within(el: Element, root: Element): boolean {
  let at: Element | null = el;
  while (at && !entrances.has(at)) at = at.parentElement;
  return at === root;
}

/** The outermost of what is new. */
function added(all: readonly MutationRecord[], root: Element): Element[] {
  const fresh = new Set<Element>();
  for (const one of all) for (const node of one.addedNodes) if (node instanceof Element && root.contains(node)) fresh.add(node);
  return [...fresh].filter((el) => {
    const { parentElement: up } = el;
    if (!up || !within(up, root) || up.closest(`${STILL}, ${ITEM}`)) return false;
    for (let at: Element | null = up; at && at !== root; at = at.parentElement) if (fresh.has(at) || came.has(at)) return false;
    return !el.matches(ITEM) || ![...up.children].some((one) => one !== el && !fresh.has(one) && one.matches(ITEM));
  });
}

const gridsIn = (root: Element): Element[] => [...root.querySelectorAll('[data-enter=parts]')].filter((one) => within(one, root));
/** What is marked in a grid, as far as it is in sight. */
const marked = (grid: Element, sight: Edge): Part[] => {
  const edge = cut(sight, grid.getBoundingClientRect());
  return [...grid.querySelectorAll('[data-enter=one]')].flatMap((el) => {
    const { top, right, bottom, left, width } = el.getBoundingClientRect();
    return width > 0 && meets({ top, right, bottom, left }, edge) ? [{ el, top, left }] : [];
  });
};

/** What comes in by itself, of what is in sight. */
function partsIn(root: Element, from: readonly Element[], also: readonly Part[] = []): Part[] {
  const out = also.filter(({ el }) => !came.has(el));
  const has = new Set(out.map(({ el }) => el));
  const window: Edge = { top: 0, left: 0, right: innerWidth, bottom: innerHeight };
  const take = (el: Element, spot: Edge) => {
    if (came.has(el) || has.has(el)) return;
    const isCard = el.matches('[data-enter=each] > *') && (isPainted(el) || isPainted(el, '::after'));
    // An empty line of a text is nothing to wait for.
    if (!isCard && !el.textContent && !el.matches(':not(div), :has(:not(br))')) return;
    has.add(el);
    const last = out.at(-1);
    out.push({ el, top: spot.top, left: spot.left, card: !isCard ? undefined : last?.card && last.el === el.previousElementSibling ? 'more' : 'first' });
  };

  const visit = (el: Element, sight: Edge): void => {
    if (came.has(el) || el.matches(STILL) || (el !== root && entrances.has(el))) return;
    const spot = el.getBoundingClientRect();
    const isThere = spot.width > 0 && spot.height > 0;
    if (isThere && !meets(spot, sight)) return;
    const says = el.getAttribute('data-enter');
    if (says === 'parts') {
      for (const one of marked(el, sight)) if (!came.has(one.el) && !has.has(one.el)) out.push(one);
      return;
    }
    if (isThere && el !== root && isWhole(el, spot)) return take(el, spot);
    const inside = el.matches('[data-scroll]') ? cut(sight, spot) : sight;
    for (const one of inSight(el, inside)) visit(one, inside);
  };
  for (const el of from) {
    const grid = el === root ? null : el.parentElement?.closest('[data-enter=parts]');
    if (!grid || !root.contains(grid)) visit(el, window);
    else for (const one of marked(grid, window)) if (el.contains(one.el) && !came.has(one.el) && !has.has(one.el)) out.push(one);
  }
  return fewer(out, root).sort(asRead);
}

const asRead = (a: Part, b: Part): number => Math.round(a.top / 8) - Math.round(b.top / 8) || a.left - b.left;

const meets = (one: Edge, sight: Edge): boolean => one.bottom > sight.top && one.top < sight.bottom && one.right > sight.left && one.left < sight.right;
const cut = (a: Edge, b: Edge): Edge => ({ top: Math.max(a.top, b.top), left: Math.max(a.left, b.left), right: Math.min(a.right, b.right), bottom: Math.min(a.bottom, b.bottom) });

/** The children in sight. A long text costs no more than a short one. */
function inSight(el: Element, sight: Edge): Iterable<Element> {
  const { children } = el;
  if (children.length <= LONG) return children;
  let [low, high] = [0, children.length];
  while (low < high) {
    const middle = (low + high) >> 1;
    if ((children[middle]?.getBoundingClientRect().bottom ?? 0) <= sight.top) low = middle + 1;
    else high = middle;
  }
  const out: Element[] = [];
  for (let i = low; i < children.length; i++) {
    const one = children[i];
    if (!one || one.getBoundingClientRect().top >= sight.bottom) break;
    out.push(one);
  }
  return out;
}

function isWhole(el: Element, spot: DOMRect): boolean {
  if (el.matches(LIST) || el.matches('.nb-footed, [data-scroll]')) return false;
  if (el.matches(ITEM) || el.matches('.nb-nothing, .nb-act-row') || !BOXES.has(el.tagName)) return true;
  if (spot.height <= LOW || el.childElementCount === 0) return true;
  // Words, or a card: what is in it would stand on nothing, or on an empty one.
  if ([...el.childNodes].some((one) => one.nodeType === Node.TEXT_NODE && one.nodeValue?.trim())) return true;
  return isPainted(el);
}

function isPainted(el: Element, part?: '::after'): boolean {
  const { backgroundColor, boxShadow, content } = getComputedStyle(el, part);
  if (part && content === 'none') return false;
  return boxShadow !== 'none' || !/^(?:transparent|rgba\(0, 0, 0, 0\))$/.test(backgroundColor);
}

/** Puts some together until there are few enough: the most crowded box first. */
function fewer(all: Part[], root: Element): Part[] {
  let parts = all;
  while (parts.length > MANY) {
    const by = new Map<Element, number>();
    for (const { el } of parts) {
      const up = el.parentElement;
      if (up && up !== root && !up.matches('[data-scroll]')) by.set(up, (by.get(up) ?? 0) + 1);
    }
    const [most, many] = [...by].reduce<[Element | null, number]>((a, b) => (b[1] > a[1] ? b : a), [null, 1]);
    if (!most || many < 2 || came.has(most)) return parts.slice(0, MANY);
    // In a grid either all rows go as one or none.
    const grid = most.closest('[data-enter=parts]');
    const rows = new Set(grid ? parts.flatMap(({ el }) => (grid.contains(el) && el.parentElement ? [el.parentElement] : [])) : [most]);
    parts = [
      ...parts.filter(({ el }) => (grid ? !grid.contains(el) : !most.contains(el))),
      ...[...rows].map((el) => ({ el, top: el.getBoundingClientRect().top, left: el.getBoundingClientRect().left })),
    ];
    if (grid) return parts;
  }
  return parts;
}

function play(parts: readonly Part[], wave: { from: number; many: number }): void {
  if (parts.length === 0) return;
  const style = getComputedStyle(document.documentElement);
  const ms = (name: string) => {
    const said = style.getPropertyValue(name).trim();
    // What is built says `.3s` for 300ms.
    return Number.parseFloat(said) * (said.endsWith('ms') ? 1 : 1000) || 0;
  };
  const [duration, step, most, easing] = [ms('--enter'), ms('--enter-step'), ms('--enter-most'), style.getPropertyValue('--ease').trim()];
  // It stands still while a page is not drawn, and so does what is on its way.
  const now = Number(document.timeline.currentTime ?? 0);
  if (wave.many === 0 || now - wave.from > most) Object.assign(wave, { from: now, many: 0 });
  // What comes a moment later goes on where the rest is by now.
  const first = Math.max(0, step * wave.many - (now - wave.from));
  let at = -1;
  const focused = document.activeElement === document.body ? null : document.activeElement;
  for (const { el, card } of parts) {
    came.add(el);
    if (card !== 'more' || at < 0) {
      at += 1;
      wave.many += 1;
    }
    const delay = Math.min(most, first + step * at);
    if (focused && holds(focused, el)) continue;
    // It ends as whatever it is, such as half as strong, or moved by itself.
    const up: Keyframe[] = card ? [{ offset: 0, opacity: 0 }] : getComputedStyle(el).translate === 'none' ? [{ offset: 0, opacity: 0, translate: '0 10px' }] : [{ offset: 0, opacity: 0 }, { offset: 0, translate: '0 10px', composite: 'add' }];
    const one = el.animate(up, { duration, delay, easing, fill: 'backwards' });
    const done = () => { if (moving.get(el) === one) moving.delete(el); };
    one.addEventListener('finish', done);
    one.addEventListener('cancel', done);
    moving.set(el, one);
  }
}

/** Whether something is what somebody types or goes through right now. */
const holds = (focused: Element, el: Element): boolean => el.contains(focused) || (focused.contains(el) && !focused.matches('[role=dialog]'));

/** What somebody presses right now, as far as it is still on its way. */
let pressed: Animation[] = [];
let letsGo: ReturnType<typeof setTimeout> | undefined;
/** It is there at once, and stands where it is until they have let go. If it moved on,
 * they would let go beside a small button, and nothing would happen. */
function press(target: Element): void {
  letGo();
  for (const [el, one] of moving) {
    if (!el.contains(target) || !(one.effect instanceof KeyframeEffect)) continue;
    const { translate } = getComputedStyle(el);
    one.pause();
    one.effect.setKeyframes({ translate: [translate, translate] });
    pressed.push(one);
  }
}
function letGo(): void {
  clearTimeout(letsGo);
  for (const one of pressed.splice(0)) one.cancel();
}

let listens = false;
/** Whoever does something is past the loading. What comes after that is an answer
 * to them, and stands there at once. */
function listen(): void {
  if (listens) return;
  listens = true;
  const over = (e: Event) => {
    if (e instanceof KeyboardEvent) {
      if (['Shift', 'Meta', 'Control', 'Alt'].includes(e.key)) return;
      keyAt = ['Enter', ' '].includes(e.key) ? 0 : performance.now();
    } else if (e.type === 'pointerdown') {
      keyAt = 0;
      if (e.target instanceof Element) press(e.target);
    }
    for (const one of entrances.values()) one.end();
  };
  for (const type of ['pointerdown', 'keydown', 'wheel', 'touchmove']) addEventListener(type, over, { capture: true, passive: true });
  // A click comes after the finger is gone, and looks for what is there by then.
  const soon = (ms: number) => { clearTimeout(letsGo); letsGo = setTimeout(letGo, ms); };
  addEventListener('click', () => soon(0), { capture: true });
  for (const type of ['pointerup', 'pointercancel']) addEventListener(type, () => soon(400), { capture: true });
  // Nobody types into something that is still on its way.
  addEventListener('focusin', ({ target }) => {
    if (!(target instanceof Element)) return;
    for (const [el, one] of [...moving]) if (holds(target, el) && !pressed.includes(one)) one.cancel();
  }, { capture: true });
}
