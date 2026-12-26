// Everything that can be done, declared once. A button, a menu entry, a swipe,
// a key and a line in the command bar are all drawn from the same action.

import { ArrowRight, Ellipsis } from 'lucide-react';
import { type ReactNode, useEffect, useRef } from 'react';
import './acts.css';
import { held } from './store.ts';
import { closeMenu, openMenu } from './menu.tsx';
import type { Shade } from './colors.ts';
import type { At, Icon } from './types.ts';

/** Something that can be done to a `T`. */
export interface Action<T = void> {
  /** Unique and permanent, such as `file.rename`. */
  id: string;
  /** Two words at most, starting with what happens: `Rename`, `Copy link`. */
  label: string | ((on: T) => string);
  icon?: Icon | undefined;
  /** Such as `F2`, `Enter`, `Backspace` or `Mod+K`. Mod is Command on a Mac. */
  keys?: string | undefined;
  /** The same thing, said to the command line. */
  command?: string | ((on: T) => string) | undefined;
  /** False where it makes no sense at all. It is left out. */
  fits?: ((on: T) => boolean) | undefined;
  /** Why this person cannot do it now. It stays, dimmed, with the reason. */
  not?: ((on: T) => string | undefined) | undefined;
  /** For something that is on or off. It is drawn as a switch. */
  on?: ((on: T) => boolean) | undefined;
  /** Of the entries next to it only one is on at a time, such as the views of a
   * calendar. It has a check mark then, because switches look as if several
   * could be on. */
  alone?: true | undefined;
  /** What opens beside the entry in a menu. Where there is no room for that, as on a
   * phone, and in the command bar, `does` is done, so that has to offer the same. */
  more?: ((on: T) => Further) | undefined;
  does: (on: T) => void;
}

/** What is in a menu beside a menu. */
export interface Further {
  /** The colors to choose from, in a row. Null is no color, and undefined that several
   * things differ. */
  shades?: { value: Shade | null | undefined; onPick: (shade: Shade | null) => void } | undefined;
  acts: readonly Omit<Ready, 'more'>[];
}

/** What a menu holds, in order. `-` leaves a gap between groups. */
export type Acts<T = void> = readonly (Action<T> | '-')[];

/** Declares the actions for one kind of thing. Write the ones people use most
 * first, and what removes something last, after a gap. */
export function acts<T>() {
  return <const A extends Record<string, Omit<Action<T>, 'id'>>>(prefix: string, all: A): { [K in keyof A]: Action<T> } =>
    Object.fromEntries(Object.entries(all).map(([name, one]) => [name, { ...one, id: `${prefix}.${name}` }])) as { [K in keyof A]: Action<T> };
}

/** An action with what it is done to already filled in. */
export interface Ready {
  id: string;
  label: string;
  icon: Icon | undefined;
  keys: string | undefined;
  command: string | undefined;
  not: string | undefined;
  on: boolean | undefined;
  alone?: true | undefined;
  more?: (() => Further) | undefined;
  does: () => void;
}

export function ready<T>(action: Action<T>, on: T): Ready | null {
  if (action.fits && !action.fits(on)) return null;
  return {
    id: action.id,
    label: typeof action.label === 'function' ? action.label(on) : action.label,
    icon: action.icon,
    keys: action.keys,
    command: typeof action.command === 'function' ? action.command(on) : action.command,
    not: action.not?.(on),
    on: action.on?.(on),
    alone: action.alone,
    more: action.more && (() => action.more!(on)),
    does: () => action.does(on),
  };
}

/** The entries that fit, without gaps at the ends or beside each other. */
export function readyAll<T>(all: Acts<T>, on: T): (Ready | '-')[] {
  const out: (Ready | '-')[] = [];
  for (const one of all) {
    const next = one === '-' ? '-' : ready(one, on);
    if (next && !(next === '-' && (out.length === 0 || out.at(-1) === '-'))) out.push(next);
  }
  if (out.at(-1) === '-') out.pop();
  return out;
}

const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.userAgent);
const SIGNS: Record<string, string> = {
  Mod: isMac ? '⌘' : 'Ctrl+', Shift: isMac ? '⇧' : 'Shift+', Alt: isMac ? '⌥' : 'Alt+', Enter: '↵', Backspace: '⌫', Escape: 'Esc',
  ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→', Space: 'Space',
};
/** `Mod+Shift+K` the way it is printed on the keyboard. */
export const keySigns = (keys: string): string => keys.split('+').map((one) => SIGNS[one] ?? one.toUpperCase()).join('');

export function pressed(e: Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey'>, keys: string): boolean {
  const parts = keys.split('+');
  const key = parts.at(-1) ?? '';
  const mod = isMac ? e.metaKey : e.ctrlKey;
  const same = e.key.toLowerCase() === (key === 'Space' ? ' ' : key.toLowerCase()) || (key === 'Backspace' && e.key === 'Delete');
  return same && mod === parts.includes('Mod') && e.shiftKey === parts.includes('Shift') && e.altKey === parts.includes('Alt') && (isMac ? !e.ctrlKey : !e.metaKey);
}

/** Does whichever action has these keys. True if there was one. */
export function pressIn<T>(e: Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey'>, all: Acts<T>, on: T): boolean {
  for (const one of all) {
    if (one === '-' || !one.keys || !pressed(e, one.keys)) continue;
    const now = ready(one, on);
    if (!now || now.not !== undefined) continue;
    now.does();
    return true;
  }
  return false;
}

/** What the screen in front offers, for the command bar. */
export const offered = held<{ key: symbol; about: string | undefined; all: (Ready | '-')[] }[]>([]);

/** Whether the screen in front does something with this key right now. */
export const isOffered = (e: Pick<KeyboardEvent, 'key' | 'metaKey' | 'ctrlKey' | 'shiftKey' | 'altKey'>): boolean =>
  offered.get().some(({ all }) => all.some((one) => one !== '-' && one.keys !== undefined && one.not === undefined && pressed(e, one.keys)));

export const isTyping = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement && target.closest('input:not([type=range], [type=checkbox]), textarea, select, [contenteditable=true], [role=menu], [role=dialog]') !== null;

/** Lets a screen's actions be used by key and found in the command bar.
 * `Screen` does this by itself. */
export function useOffer<T>(all: Acts<T>, on: T, about?: string): void {
  const now = useRef({ all, on });
  now.current = { all, on };
  useEffect(() => {
    const key = Symbol('offer');
    offered.set((was) => [...was, { key, about, get all() { return readyAll(now.current.all, now.current.on); } }]);
    const listen = (e: KeyboardEvent) => {
      // An arrow with Alt writes nothing, so it also works from a field.
      const writes = !e.metaKey && !e.ctrlKey && !(e.altKey && e.key.startsWith('Arrow'));
      if (e.defaultPrevented || (isTyping(e.target) && writes)) return;
      // A dialog or a menu in front has the keyboard.
      if (document.querySelector('[role=dialog], [role=menu]')) return;
      if (pressIn(e, now.current.all, now.current.on)) e.preventDefault();
    };
    addEventListener('keydown', listen);
    return () => {
      offered.set((was) => was.filter((one) => one.key !== key));
      removeEventListener('keydown', listen);
    };
  }, [about]);
}

/** Written on the spot, for something only one screen does. */
export type Once = Omit<Action<void>, 'id'> & { id?: string };

interface Drawn {
  /** The one thing this screen is for. At most one on a screen. */
  main?: boolean;
  /** Only its icon, for a bar. Its name is shown on hover. */
  quiet?: boolean;
  /** Only words, inside a line of text or at the end of a notice. */
  plain?: boolean;
  /** Something is on its way, so it cannot be pressed twice. */
  busy?: boolean;
  /** Sends the form it is in. */
  submits?: boolean;
}

/** Does something. It finds its words, icon and keys in the action. */
export function Act<T = void>(props: Drawn & ({ do: Action<T>; on: T } | { do: Once; on?: undefined })) {
  const { main = false, quiet = false, plain = false, busy = false, submits = false } = props;
  const now = props.on === undefined ? ready({ id: 'once', ...props.do } as Action<void>, undefined) : ready(props.do as Action<T>, props.on);
  if (!now) return null;
  const { label, icon: Shape, not, on, keys, does } = now;
  const kind = quiet ? 'icon' : plain ? 'plain' : 'button';
  const title = not ?? (quiet ? (keys ? `${label}  ${keySigns(keys)}` : label) : undefined);
  return (
    <button
      type={submits ? 'submit' : 'button'}
      className="nb-act"
      data-kind={kind}
      data-main={main || undefined}
      data-busy={busy || undefined}
      aria-pressed={on}
      aria-label={quiet ? label : undefined}
      title={title}
      disabled={not !== undefined || busy}
      onClick={submits ? undefined : () => does()}
    >
      {Shape && Shape !== ArrowRight && <Shape size={quiet ? 18 : 16} aria-hidden />}
      {!quiet && <span>{label}</span>}
      {/* An arrow points at where it goes. */}
      {Shape === ArrowRight && <Shape size={quiet ? 18 : 16} aria-hidden />}
    </button>
  );
}

export const under = (el: Element): At => {
  const spot = el.getBoundingClientRect();
  return { x: spot.left, y: spot.bottom };
};

/** A button that opens a list of actions: the three dots, or one with a name,
 * such as Add. */
export function ActMenu<T>({ acts: all, on, about, label, icon: Shape = Ellipsis, main = false }: {
  acts: Acts<T>;
  on: T;
  /** What the menu is about, such as the name of a file. */
  about: string;
  /** Left out for the three dots. */
  label?: string;
  icon?: Icon;
  main?: boolean;
}) {
  const open = useRef(false);
  const choices = readyAll(all, on);
  if (choices.length === 0) return null;
  return (
    <button
      type="button"
      className="nb-act"
      data-kind={label ? 'button' : 'icon'}
      data-main={main || undefined}
      aria-label={label ?? `More for ${about.slice(0, 60)}`}
      aria-haspopup="menu"
      onClick={(e) => {
        e.stopPropagation();
        open.current = true;
        openMenu({ at: under(e.currentTarget), about, acts: all, on, onClose: () => { open.current = false; } });
      }}
      onDoubleClick={(e) => e.stopPropagation()}
    >
      <Shape size={label ? 16 : 18} aria-hidden />
      {label && <span>{label}</span>}
    </button>
  );
}

/** The three dots, for a component that opens its own menu. */
export function More({ about, onPress }: { about: string; onPress: (at: At) => void }) {
  return (
    <button type="button" className="nb-act" data-kind="icon" aria-label={`More for ${about.slice(0, 60)}`} aria-haspopup="menu" onClick={(e) => { e.stopPropagation(); onPress(under(e.currentTarget)); }} onDoubleClick={(e) => e.stopPropagation()}>
      <Ellipsis size={18} aria-hidden />
    </button>
  );
}

/** Actions beside each other. They share the width on a phone. */
export function ActRow({ children }: { children: ReactNode }) {
  return <div className="nb-act-row">{children}</div>;
}

/** Icons in a line that belong together, such as the marks in an editor. */
export function Toolbar<T>({ label, acts: all, on }: { label: string; acts: Acts<T>; on: T }) {
  return (
    <div
      className="nb-toolbar"
      role="toolbar"
      aria-label={label}
      onKeyDown={(e) => {
        const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
        if (!step) return;
        const buttons = [...e.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled)')];
        const at = buttons.findIndex((one) => one === document.activeElement);
        buttons[(at + step + buttons.length) % buttons.length]?.focus();
        e.preventDefault();
      }}
    >
      {all.map((one, i) => (one === '-' ? <i key={`gap${i}`} aria-hidden /> : <Act key={one.id} do={one as Action<unknown>} on={on as unknown} quiet />))}
    </div>
  );
}

export { closeMenu, openMenu };
