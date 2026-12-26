// The one menu. Right-click, touch and hold, the menu key and the three dots
// all open it, with the same entries in the same order.

import { Check, ChevronRight } from 'lucide-react';
import { DropdownMenu } from 'radix-ui';
import { type KeyboardEvent, type MouseEvent, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './menu.css';
import './appearance.css';
import { type Acts, type Further, keySigns, type Ready, readyAll } from './acts.tsx';
import { PRESETS, sameShade } from './colors.ts';
import { shadeStyle } from './marks.tsx';
import { held } from './store.ts';
import type { At } from './types.ts';
import { PHONE, useMedia } from './width.ts';

interface Open {
  at: At;
  about: string;
  choices: () => (Ready | '-')[];
  onClose?: (() => void) | undefined;
}

const shown = held<Open | null>(null);

/** Opens the menu for a thing. Components do this. A screen rarely needs to. */
export function openMenu<T>({ at, about, acts, on, onClose }: { at: At; about: string; acts: Acts<T>; on: T; onClose?: () => void }): void {
  if (readyAll(acts, on).length === 0) return;
  shown.set(() => ({ at, about, choices: () => readyAll(acts, on), onClose }));
}
export function closeMenu(): void {
  const was = shown.get();
  shown.set(() => null);
  was?.onClose?.();
}

/** Where it begins. On a phone its lines are tall, and from the middle of the page
 * there is not enough room for all of them on either side. Then it moves up, so that
 * nobody has to find out that there is more. */
function topOf(y: number, choices: readonly (Ready | '-')[]): number {
  if (!matchMedia('(max-width: 699px)').matches) return y;
  const tall = choices.reduce((sum, one) => sum + (one === '-' ? 7 : 46), 62);
  return tall <= Math.max(y, innerHeight - y) ? y : Math.max(0, Math.min(y, innerHeight - tall));
}

/** The menu beside an entry. `choose` does something once all of it is gone. */
function Beside({ of: { shades, acts: all }, about, choose }: { of: Further; about: string; choose: (does: () => void) => void }) {
  const on = shades && (shades.value === null ? 'none' : PRESETS.find((one) => sameShade(one.shade, shades.value))?.id);
  const step = (e: KeyboardEvent<HTMLElement>) => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    const dots = [...e.currentTarget.querySelectorAll<HTMLElement>('[role^=menuitem]')];
    if (!by) return;
    const next = dots[dots.indexOf(document.activeElement as HTMLElement) + by];
    // Left of the first one is the way back, as in every menu.
    if (!next && by < 0) return;
    e.preventDefault();
    e.stopPropagation();
    next?.focus();
  };
  return (
    <DropdownMenu.SubContent className="nb-menu nb-glass" aria-label={about} sideOffset={4} alignOffset={-5} collisionPadding={12} loop>
      {shades && (
        <DropdownMenu.RadioGroup value={on ?? ''} className="nb-shades" aria-label="Color" onKeyDown={step}>
          {PRESETS.map(({ id, name, shade }) => <DropdownMenu.RadioItem key={id} value={id} aria-label={name} title={name} data-shade="" style={shadeStyle(shade)} onSelect={() => choose(() => shades.onPick(shade))}><i aria-hidden /></DropdownMenu.RadioItem>)}
        </DropdownMenu.RadioGroup>
      )}
      {all.map(({ id, label, icon: Shape, not, does }) => (
        <DropdownMenu.Item key={id} disabled={not !== undefined} onSelect={() => choose(does)}>
          {Shape ? <Shape size={16} strokeWidth={1.7} aria-hidden /> : <i aria-hidden />}
          <span>{label}</span>
          {not && <kbd data-why>{not}</kbd>}
        </DropdownMenu.Item>
      ))}
    </DropdownMenu.SubContent>
  );
}

/** Draws the menu. `Ui` has it already. */
export function MenuHost() {
  const open = shown.use();
  const [over, setOver] = useState<string | null>(null);
  const from = useRef<Element | null>(null);
  const chosen = useRef<(() => void) | null>(null);
  // Keeps the entries while the menu fades out.
  const last = useRef<Open | null>(null);
  if (open) last.current = open;
  const isOpen = open !== null;
  const phone = useMedia(PHONE);
  // It is about something on a page that is not there any more.
  useEffect(() => closeMenu, []);
  useLayoutEffect(() => {
    if (isOpen) from.current = document.activeElement;
    setOver(null);
  }, [isOpen]);
  const now = open ?? last.current;
  const choices = now?.choices() ?? [];
  const command = choices.find((one): one is Ready => one !== '-' && one.id === over)?.command;
  const speaks = choices.some((one) => one !== '-' && one.command);
  return (
    <DropdownMenu.Root open={isOpen} onOpenChange={(to) => !to && closeMenu()}>
      <DropdownMenu.Trigger asChild>
        <span className="nb-menu-at" style={{ left: now?.at.x ?? 0, top: topOf(now?.at.y ?? 0, choices) }} aria-hidden tabIndex={-1} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <>
          {isOpen && <div className="nb-menu-wash" />}
          <DropdownMenu.Content
            className="nb-menu nb-glass"
            aria-label={now?.about}
            align="start"
            sideOffset={2}
            collisionPadding={12}
            loop
            onPointerLeave={() => setOver(null)}
            // Focus goes back first, so whatever was chosen can take it from
            // there and return it later.
            onCloseAutoFocus={(e) => {
              e.preventDefault();
              if (from.current instanceof HTMLElement) from.current.focus({ preventScroll: true });
              const does = chosen.current;
              chosen.current = null;
              does?.();
            }}
          >
            <div className="nb-menu-about">{now?.about}</div>
            {choices.map((one, i) => {
              if (one === '-') return <DropdownMenu.Separator key={`gap${i}`} className="nb-menu-gap" />;
              const { id, label, icon: Shape, does, keys, on, alone, not, more } = one;
              const inner = (
                <>
                  {Shape ? <Shape size={16} strokeWidth={1.7} aria-hidden /> : <i aria-hidden />}
                  <span>{label}</span>
                  {(not ?? keys) && <kbd data-why={not !== undefined || undefined}>{not ?? (keys && keySigns(keys))}</kbd>}
                </>
              );
              if (more && !phone && not === undefined) {
                return (
                  <DropdownMenu.Sub key={id}>
                    <DropdownMenu.SubTrigger onFocus={() => setOver(id)}>{inner}<ChevronRight size={15} aria-hidden /></DropdownMenu.SubTrigger>
                    <DropdownMenu.Portal><Beside of={more()} about={label} choose={(does) => { chosen.current = does; }} /></DropdownMenu.Portal>
                  </DropdownMenu.Sub>
                );
              }
              return on === undefined ? (
                <DropdownMenu.Item key={id} disabled={not !== undefined} onSelect={() => { chosen.current = does; }} onFocus={() => setOver(id)}>{inner}</DropdownMenu.Item>
              ) : (
                <DropdownMenu.CheckboxItem key={id} {...(alone && { role: 'menuitemradio' })} checked={on} disabled={not !== undefined} onSelect={does} onFocus={() => setOver(id)}>
                  {inner}
                  {alone ? <span className="nb-menu-picked" aria-hidden>{on && <Check size={16} />}</span> : <span className="nb-switch" data-on={on} aria-hidden />}
                </DropdownMenu.CheckboxItem>
              );
            })}
            {speaks && <div className="nb-menu-command" data-about={!command || undefined} aria-hidden>{command ?? now?.about}</div>}
          </DropdownMenu.Content>
        </>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** Fingers that already belong to a thing, so a hold on a row is not also a
 * hold on the page around it. */
const taken = new WeakSet<Event>();

const isInput = (it: Element) => it.closest('input, textarea, [contenteditable=true]') !== null;
/** Words that somebody can choose, such as to copy them. */
const isWords = (it: Element) => {
  const { userSelect, webkitUserSelect } = getComputedStyle(it);
  return (userSelect || webkitUserSelect) !== 'none' && [...it.childNodes].some((one) => one.nodeType === Node.TEXT_NODE && one.textContent?.trim());
};

/** Everything that opens the menu on one thing, and keeps the tap that ends a
 * hold from doing anything else. `page` is for a whole page: a finger that rests on
 * words there chooses them, and the phone brings its own menu for that. */
export function useMenuOn(open: ((at: At) => void) | undefined, { page = false } = {}) {
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const from = useRef<At | null>(null);
  const was = useRef(false);
  const chooses = useRef(false);
  const stop = () => clearTimeout(timer.current);
  return {
    /** True once, for the tap that ends a hold. */
    ended: () => {
      const now = was.current;
      was.current = false;
      return now;
    },
    stop,
    on: {
      // Nothing in it is chosen by a finger, or the phone puts its own menu over this one.
      'data-holds': open && !page ? '' : undefined,
      onPointerDown: (e: PointerEvent) => {
        was.current = false;
        chooses.current = false;
        if (!open || e.pointerType === 'mouse' || taken.has(e.nativeEvent)) return;
        chooses.current = e.target instanceof Element && (isInput(e.target) || (page && isWords(e.target)));
        if (chooses.current) return;
        taken.add(e.nativeEvent);
        const at = { x: e.clientX, y: e.clientY };
        from.current = at;
        stop();
        timer.current = setTimeout(() => {
          was.current = true;
          navigator.vibrate?.(8);
          open(at);
        }, 450);
      },
      onPointerMove: (e: PointerEvent) => {
        const at = from.current;
        if (at && Math.hypot(e.clientX - at.x, e.clientY - at.y) > 8) stop();
      },
      onPointerUp: stop,
      onPointerCancel: stop,
      onContextMenu: (e: MouseEvent) => {
        if (!open || chooses.current || (e.target instanceof Element && isInput(e.target))) return;
        e.preventDefault();
        e.stopPropagation();
        // The browser sends this for a hold as well.
        if (!was.current) open({ x: e.clientX, y: e.clientY });
      },
      onKeyDown: (e: KeyboardEvent) => {
        if (!open || e.defaultPrevented || !(e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey))) return;
        e.preventDefault();
        e.stopPropagation();
        const spot = e.currentTarget.getBoundingClientRect();
        open({ x: spot.left + 24, y: Math.min(spot.bottom, spot.top + 40) });
      },
    },
  };
}
