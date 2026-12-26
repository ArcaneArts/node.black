// A look at one thing without going to its page: Space on a row, as on a Mac. It
// lies over the page, grows out of the row and goes back into it. The list behind it
// goes on: the arrow keys do there what they always do, and what is chosen there is
// what is shown here.

import { ChevronLeft, ChevronRight, Eye, X } from 'lucide-react';
import { createContext, type ReactNode, type RefObject, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import './quick.css';
import { type Action, ActMenu, type Acts, pressIn } from './acts.tsx';
import { pullable } from './dialog.tsx';
import { asDialog } from './enter.ts';
import { useHost } from './host.tsx';
import { type Lead, LeadMark, Status } from './marks.tsx';
import { held } from './store.ts';
import type { Live } from './types.ts';
import { isCalm, PHONE } from './width.ts';

/** What a list needs to know of a key. */
export type Pressed = Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey'>;

/** What a list lends to the quick look that is open over it. */
export interface Lent {
  /** What is chosen in the list. */
  id: string | null;
  /** That one, drawn with a `QuickLook`. Null once it is gone, which closes it. */
  shown: ReactNode;
  before: boolean;
  after: boolean;
  step: (by: 1 | -1) => void;
  /** Which of several that were chosen, counted from 0. */
  among?: { at: number; of: number } | undefined;
  /** An arrow key, for the list to do with it what it does by itself. */
  keys: (e: Pressed) => void;
  /** Where the row is, if it is in sight. */
  spot: () => DOMRect | null;
  /** Gives the keys back to the list. */
  back: () => void;
}

interface Open {
  /** Which list it is over. */
  list: symbol;
  /** Another number each time it opens. */
  round: number;
  lent: RefObject<Lent>;
  /** On its way back into the row. */
  going: boolean;
}

const open = held<Open | null>(null);
let rounds = 0;
/** Takes away the step for Back that stands for it. */
let leave: (() => void) | undefined;

/** Nothing behind it can be reached while it is there. */
function shut(on: boolean): void {
  for (const one of document.querySelectorAll('.nb-shell')) one.toggleAttribute('inert', on);
}

/** `still` where something else has moved it away already, or the page goes too. */
function close(still = false): void {
  const was = open.get();
  if (!was) return;
  leave?.();
  leave = undefined;
  // Without a frame nothing would say that it is done.
  if (still || isCalm() || !document.querySelector('.nb-quick')) {
    open.set(() => null);
    shut(false);
    was.lent.current.back();
  } else if (!was.going) open.set(() => ({ ...was, going: true }));
}

/** Takes a quick look away at once, for something that goes on in the page behind it,
 * such as typing another name. */
export const closeLook = (): void => close(true);

/** For a list. What it gives here is what the quick look shows, for as long as that is
 * open. */
export function useQuick(lent: Lent): { look: () => boolean; isOpen: () => boolean } {
  const { over } = useHost();
  const [list] = useState(() => Symbol('list'));
  const now = useRef(lent);
  now.current = lent;
  const mine = open.useOf((one) => one?.list === list && !one.going);
  /** The list may hear of what is chosen a moment after it opened. */
  const seen = useRef(false);
  // The host is somewhere else on the page, and has to hear of what changed.
  useLayoutEffect(() => {
    if (!mine) return;
    if (lent.shown === null) return seen.current || lent.id !== null ? close() : undefined;
    seen.current = true;
    open.set((was) => was && { ...was });
  }, [mine, lent.id, lent.shown === null, lent.before, lent.after, lent.among?.at, lent.among?.of]);
  // The page went away.
  useEffect(() => () => { if (open.get()?.list === list) close(true); }, [list]);
  return {
    look: () => {
      const was = open.get();
      // One at a time, and nothing opens another on top of it.
      if (was && !was.going) return false;
      rounds += 1;
      seen.current = false;
      open.set(() => ({ list, round: rounds, lent: now, going: false }));
      leave = over?.(() => { leave = undefined; close(true); });
      return true;
    },
    isOpen: () => open.get()?.list === list,
  };
}

/** What stands in the menu of a thing, right after what opens it. Where nothing else can
 * be done there is no menu, except for a finger, which has no Space. */
export function withLook<T>(acts: Acts<T>, does: (on: T) => void, finger: boolean): Acts<T> {
  if (acts.length === 0 && !finger) return acts;
  const look: Action<T> = { id: 'quick', label: 'Quick look', icon: Eye, keys: 'Space', fits: () => open.get()?.going !== false, does };
  const at = acts.findIndex((one) => one !== '-' && /(^|\.)open$/.test(one.id)) + 1;
  return [...acts.slice(0, at), look, ...acts.slice(at)];
}

/** The same for a short list, where the row with the focus is the chosen one. */
export function useQuickRows<R extends { id: string }>(box: RefObject<HTMLElement | null>, rows: readonly R[], quick: ((row: R) => ReactNode) | undefined, [name, main]: readonly [attribute: string, main: string]): {
  /** The one that is looked at. */
  at: string | null;
  look: (row: R) => void;
  /** For the keys of the list. True if it did something. */
  onKey: (e: Pressed & { target: EventTarget; repeat: boolean }) => boolean;
} {
  const [at, setAt] = useState<string | null>(null);
  const all = quick && at !== null ? rows.filter((one) => quick(one) !== undefined) : [];
  const i = all.findIndex((one) => one.id === at);
  const one = all[i];
  const rowOf = (id: string | null) => (id === null ? null : box.current?.querySelector<HTMLElement>(`[${name}="${CSS.escape(id)}"]`));
  const step = (by: number) => {
    const next = all[Math.max(0, Math.min(all.length - 1, i + by))];
    if (!next) return;
    setAt(next.id);
    rowOf(next.id)?.scrollIntoView({ block: 'nearest' });
  };
  const quickly = useQuick({
    id: at, shown: one && quick ? quick(one) : null, before: i > 0, after: i < all.length - 1, step,
    keys: ({ key }) => step({ ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[key] ?? 0),
    spot: () => rowOf(at)?.getBoundingClientRect() ?? null,
    back: () => {
      const row = rowOf(at);
      (row?.matches(main) ? row : row?.querySelector<HTMLElement>(main))?.focus({ preventScroll: true });
      setAt(null);
    },
  });
  const look = (row: R) => {
    if (quickly.look()) setAt(row.id);
  };
  return {
    at, look,
    onKey: (e) => {
      if (!quick || e.key !== ' ' || e.repeat || e.metaKey || e.ctrlKey || e.altKey || e.shiftKey || !(e.target instanceof Element) || !e.target.matches(main)) return false;
      const id = e.target.closest(`[${name}]`)?.getAttribute(name);
      const row = rows.find((each) => each.id === id);
      if (!row || quick(row) === undefined) return false;
      look(row);
      return true;
    },
  };
}

interface Around {
  lent: Lent;
  going: boolean;
  /** Where the page inside puts its own controls. */
  tools: HTMLElement | null;
  setTools: (at: HTMLElement | null) => void;
}
const Frame = createContext<Around | null>(null);

/** Draws whatever a list lends. `Ui` has it already. */
export function QuickHost() {
  const now = open.use();
  const [tools, setTools] = useState<HTMLElement | null>(null);
  // While it goes back, the list may already be about something else.
  const last = useRef<Lent | null>(null);
  if (now && !now.going) {
    const { lent: list } = now;
    // What it does is asked of the list as it is by then, such as with another folder
    // open in it.
    last.current = { ...list.current, step: (by) => list.current.step(by), keys: (e) => list.current.keys(e), spot: () => list.current.spot(), back: () => list.current.back() };
  }
  // Whoever signs out takes it along.
  useEffect(() => () => close(true), []);
  const lent = last.current;
  const around = useMemo(() => lent && { lent, going: now?.going ?? false, tools, setTools }, [lent, now?.going, tools]);
  if (!now || !lent || !around || lent.shown === null) return null;
  return <Frame key={now.round} value={around}>{lent.shown}</Frame>;
}

/** Keys that belong to what has the focus: a field, a button, a player. */
const TAKES = 'button, summary, video, audio, [role=button], [role=switch], [role=checkbox], [role^=menuitem]';
const TYPES = 'input, textarea, select, [contenteditable=true]';
const MOVES = `${TYPES}, video, audio, [role=slider], [role=tablist], [role=toolbar], [role=grid], [role=treegrid], [role=listbox], [role=radiogroup], [role=menu]`;
const FOCUS = 'a[href], button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), summary, iframe, video[controls], audio[controls], [contenteditable=true], [tabindex]:not([tabindex="-1"])';

/** The frame of a quick look: what the thing is, and what can be done with it. What
 * is in it stands in a `QuickPage`. A list draws this for the chosen one, with its
 * `quick`. */
export function QuickLook<T>({ name, lead, note, live, does, acts, on, children }: {
  name: string;
  lead?: Lead | undefined;
  /** What it is and how large: `Picture, 8.4 MB` */
  note?: string | undefined;
  live?: Live | undefined;
  /** What people do most, such as `<Act do={open} on={it} />`. The rest is behind the
   * three dots. */
  does?: ReactNode;
  /** Everything that can be done with it. Their keys work here too. */
  acts?: Acts<T>;
  on: T;
  children: ReactNode;
}) {
  const around = useContext(Frame);
  const panel = useRef<HTMLDivElement>(null);
  const put = useCallback((el: HTMLDivElement | null) => {
    panel.current = el;
    const end = asDialog(el);
    return () => {
      panel.current = null;
      end?.();
    };
  }, []);
  const latest = useRef({ around, acts, on });
  latest.current = { around, acts, on };
  const id = around?.lent.id ?? null;
  const going = around?.going ?? false;
  /** Somebody has gone on from the first one. */
  const went = useRef({ from: id, on: false });
  if (id !== went.current.from) went.current = { from: id, on: true };

  // It has the keys, and nothing behind it can be reached.
  useLayoutEffect(() => {
    if (going) return;
    panel.current?.focus({ preventScroll: true });
    shut(true);
    return () => shut(false);
  }, [going]);

  useLayoutEffect(() => {
    const it = panel.current;
    if (!it || isCalm()) return;
    const from = latest.current.around?.lent.spot() ?? null;
    if (!going) return void grow(it, from).play();
    for (const one of it.querySelectorAll<HTMLMediaElement>('video, audio')) one.pause();
    latest.current.around?.lent.back();
    const moving = grow(it, from, true);
    let here = true;
    const end = () => { if (here) open.set((was) => (was?.going ? null : was)); };
    moving.finished.then(end, end);
    return () => { here = false; moving.cancel(); };
  }, [going]);

  useEffect(() => {
    const it = panel.current;
    if (!it) return;
    // A player that was gone through is gone, and so is whatever had the focus in it.
    if (!it.contains(document.activeElement) && !document.querySelector('.nb-menu, .nb-dialog')) it.focus({ preventScroll: true });
    it.removeAttribute('data-over');
    // Whatever scrolls in there, right under the bar.
    const scrolled = (e: Event) => {
      const what = e.target;
      if (what instanceof HTMLElement && what.getBoundingClientRect().top < it.getBoundingClientRect().top + 40) it.toggleAttribute('data-over', what.scrollTop > 1);
    };
    it.addEventListener('scroll', scrolled, { capture: true, passive: true });
    return () => it.removeEventListener('scroll', scrolled, { capture: true });
  }, [id]);

  useEffect(() => {
    if (going) return;
    const listen = (e: KeyboardEvent) => {
      const { around: now, acts: all, on: it } = latest.current;
      const box = panel.current;
      const at = e.target instanceof Element ? e.target : null;
      // A menu or a dialog above it has the keyboard.
      if (!now || !box || e.defaultPrevented || e.isComposing || (at && at !== document.body && !box.contains(at))) return;
      const plain = !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey;
      const typing = at?.closest(TYPES) != null;
      if (e.key === 'Escape') close();
      else if (e.key === 'Tab') {
        // Safari leaves buttons out, and would go on behind it.
        const all = [...box.querySelectorAll<HTMLElement>(FOCUS)].filter((one) => one.offsetWidth > 0);
        const now = all.findIndex((one) => one === at);
        (e.shiftKey ? all.at(now < 0 ? -1 : now - 1) : all[(now + 1) % all.length])?.focus();
      } else if (typing) return;
      else if (e.key === ' ' && plain && !at?.closest(TAKES)) {
        // It was held down since it opened.
        if (!e.repeat) close();
      } else if (e.key.startsWith('Arrow') && plain && !at?.closest(MOVES)) now.lent.keys(e);
      else if (['PageDown', 'PageUp', 'Home', 'End'].includes(e.key) && plain && !at?.closest(MOVES)) scrollIn(box, e.key);
      else if (!(at?.closest('a[href], button') && e.key === 'Enter') && all && pressIn(e, all, it)) { /* It did something. */ } else return;
      e.preventDefault();
    };
    // A click in a frame gives it the keys, and nobody out here would hear Space again.
    // The wheel and what was selected work without them.
    const lost = () => setTimeout(() => {
      const box = panel.current;
      if (document.activeElement instanceof HTMLIFrameElement && box?.contains(document.activeElement)) box.focus({ preventScroll: true });
    });
    addEventListener('keydown', listen);
    addEventListener('blur', lost);
    return () => {
      removeEventListener('keydown', listen);
      removeEventListener('blur', lost);
    };
  }, [going]);

  useEffect(() => {
    const it = panel.current;
    if (!it) return;
    // A picture that is zoomed in is moved by the finger.
    return pullable(it, () => close(true), () => it.querySelector('.nb-picture[data-zoomed]') === null);
  }, []);

  if (!around) return null;
  const { lent } = around;
  const { among } = lent;
  return createPortal(
    <>
      <div className="nb-quick-wash" data-going={going || undefined} onClick={() => close()} />
      <div ref={put} className="nb-quick" role="dialog" aria-modal aria-label={`Quick look at ${name}`} tabIndex={-1} data-going={going || undefined}>
        <span className="nb-grab" aria-hidden />
        <header className="nb-quick-bar">
          <div className="nb-feather" aria-hidden><i /><i /><i /></div>
          {lead && <LeadMark lead={lead} size={22} />}
          <div className="nb-quick-name">
            <h2 title={name.length > 50 ? name : undefined}>{name}</h2>
            {(live || note) && <small>{live ? <Status live={live} /> : note}</small>}
          </div>
          <div className="nb-quick-tools" ref={around.setTools} />
          {(lent.before || lent.after) && (
            <span className="nb-steps">
              <button type="button" className="nb-act" data-kind="icon" aria-label="Previous" title="Previous" disabled={!lent.before} onClick={() => lent.step(-1)}><ChevronLeft size={18} /></button>
              {among && <span>{(among.at + 1).toLocaleString('en')} of {among.of.toLocaleString('en')}</span>}
              <button type="button" className="nb-act" data-kind="icon" aria-label="Next" title="Next" disabled={!lent.after} onClick={() => lent.step(1)}><ChevronRight size={18} /></button>
            </span>
          )}
          <div className="nb-quick-does">
            {does}
            {acts && <ActMenu acts={acts} on={on} about={name} />}
            <button type="button" className="nb-act" data-kind="icon" aria-label="Close" title="Close  Space" onClick={() => close()}><X size={18} /></button>
          </div>
        </header>
        {/* The name of the dialog is only read once, when it opens. */}
        <span className="nb-hidden" role="status">{went.current.on && [name, note].filter(Boolean).join(', ')}</span>
        {children}
      </div>
    </>,
    document.body,
  );
}

/** What is inside a quick look. It scrolls under the bar. */
export function QuickPage({ room = 'normal', tools, foot, children }: {
  /** `reading` for text. `full` for something that fills the frame and scrolls by
   * itself, and `under` if that also goes on below the bar: then it leaves room for it
   * at its top, with `var(--under)`. */
  room?: 'normal' | 'reading' | 'full' | 'under';
  /** One or two controls for the bar, such as those of a player. */
  tools?: ReactNode;
  /** What stays in sight at the bottom, such as the buttons of an editor. */
  foot?: ReactNode;
  children: ReactNode;
}) {
  const around = useContext(Frame);
  const own = room === 'full' || room === 'under';
  return (
    <>
      {around?.tools && tools && createPortal(tools, around.tools)}
      {/* The parts of a page look here as they do on a screen. */}
      <div className="nb-screen nb-quick-page" data-room={own ? 'full' : room} data-under={room === 'under' || undefined}>
        <div className="nb-screen-main"><div className="nb-scroll" data-scroll data-head={room === 'under' ? 0 : 62}>{children}</div></div>
      </div>
      {foot && <footer className="nb-quick-foot">{foot}</footer>}
    </>
  );
}

function scrollIn(box: HTMLElement, key: string): void {
  const all = [...box.querySelectorAll<HTMLElement>('.nb-quick-page, .nb-quick-page *')];
  const it = all.find((one) => one.scrollHeight > one.clientHeight + 4 && /auto|scroll/.test(getComputedStyle(one).overflowY));
  if (!it) return;
  const page = it.clientHeight - 100;
  const top = { PageDown: it.scrollTop + page, PageUp: it.scrollTop - page, Home: 0, End: it.scrollHeight }[key] ?? 0;
  it.scrollTo({ top, behavior: isCalm() ? 'instant' : 'smooth' });
}

/** Out of a row and back into it. On a phone it comes from below. */
function grow(panel: HTMLElement, from: DOMRect | null, back = false): Animation {
  const how: KeyframeAnimationOptions = { duration: back ? 240 : 360, easing: 'cubic-bezier(0.16, 1, 0.3, 1)', fill: back ? 'forwards' : 'backwards' };
  const between = (small: Keyframe, large: Keyframe) => panel.animate(back ? [large, small] : [small, large], how);
  if (matchMedia(PHONE).matches) return between({ translate: '0 100%' }, { translate: '0 0' });
  if (!from) return between({ opacity: 0, scale: 0.97, translate: '0 12px' }, { opacity: 1, scale: 1, translate: '0 0' });
  // Where it is without what moves it right now.
  const { offsetLeft: left, offsetTop: top, offsetWidth: wide, offsetHeight: high } = panel;
  const s = Math.min(1, from.width / wide);
  return between(
    { transformOrigin: '0 0', transform: `translate(${from.left - left}px, ${from.top - top}px) scale(${s})`, clipPath: `inset(0px 0px ${Math.max(0, high - from.height / s)}px 0px round ${10 / s}px)`, opacity: 0 },
    // Its shadow lies outside.
    { transformOrigin: '0 0', transform: 'translate(0px, 0px) scale(1)', clipPath: 'inset(-90px -90px -90px -90px round 18px)', opacity: 1 },
  );
}
