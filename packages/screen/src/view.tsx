// The screen of a computer, on this one or on a phone.

import { Act, say } from '@node-black/ui';
import { after, type Holding, KeyRow, NOTHING_HELD, type Special } from '@node-black/terminal/keys';
import { type RefObject, useEffect, useImperativeHandle, useRef, useState, useSyncExternalStore } from 'react';
import { drawsOn } from './draw.ts';
import { faster, fingers } from './fingers.ts';
import { keyFor, made, pastes, steps } from './keys.ts';
import { dotAt, follow, inside, type Look, whole, zoom } from './place.ts';
import { LONGEST_COPY, type Session, type Shape } from './session.ts';
import './screen.css';

const coarse = () => matchMedia('(pointer: coarse)').matches;
const hereIsMac = () => /Mac|iPhone|iPad/.test(navigator.platform);
/** The connection may be gone for this long before anybody hears of it. */
const QUIET = 1_500;
/** What stands in the field that a phone types into, so that there is something to
 * delete. */
const KEPT = '  ';
const DIRECT = 'nbk-screen-direct';
const SPECIAL: Readonly<Record<Special, string>> = { Escape: 'Escape', Tab: 'Tab', Up: 'ArrowUp', Down: 'ArrowDown', Left: 'ArrowLeft', Right: 'ArrowRight', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown', Delete: 'Delete' };

export interface ScreenHandle {
  /** One dot of it is one of this screen, or all of it is in sight. */
  actual(on: boolean): void;
  keyboard(): void;
  /** Presses some keys together, such as those that the browser keeps for itself. */
  press(keys: readonly string[]): void;
  full(): void;
}

export interface ScreenViewProps {
  session: Session;
  /** What it is, for somebody who cannot see it. */
  label: string;
  handle?: RefObject<ScreenHandle | null>;
}

const byteLength = (text: string) => new TextEncoder().encode(text).length;

export function ScreenView({ session, label, handle }: ScreenViewProps) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const pointer = useRef<HTMLDivElement>(null);
  const typing = useRef<HTMLTextAreaElement>(null);
  const phase = useSyncExternalStore(session.subscribe, session.now);
  const [touch] = useState(coarse);
  const held = useRef<Holding>(NOTHING_HELD);
  const [holding, setHolding] = useState(NOTHING_HELD);
  const hold = (to: Holding) => { held.current = to; setHolding(to); };
  const api = useRef<ScreenHandle | null>(null);
  useImperativeHandle(handle, () => ({
    actual: (on) => api.current?.actual(on), keyboard: () => api.current?.keyboard(), press: (keys) => api.current?.press(keys), full: () => api.current?.full(),
  }));

  /** Presses a key with what is held on the row of keys. */
  const press = (keys: readonly string[]) => {
    const { ctrl, alt } = held.current;
    const all = [...(ctrl === 'no' ? [] : ['Control']), ...(alt === 'no' ? [] : ['Alt']), ...keys];
    for (const key of all) session.tell({ key: { key, down: true } });
    for (const key of all.toReversed()) session.tell({ key: { key, down: false } });
    if (held.current !== NOTHING_HELD) hold(after(held.current));
  };
  const type = (text: string) => {
    if (text === '') return;
    if ([...text].length === 1 && (held.current.ctrl !== 'no' || held.current.alt !== 'no')) press([text]);
    else session.tell({ text });
  };
  const paste = (text: string) => {
    if (text === '') return;
    if (byteLength(text) > LONGEST_COPY) return void say('That is too long for the clipboard of that computer. Send it as a file.');
    if (!session.about?.clipboard) return void session.tell({ text });
    session.tell({ copied: text });
    session.tell({ key: { key: 'v', down: true } });
    session.tell({ key: { key: 'v', down: false } });
  };
  const does = useRef({ press, type, paste });
  does.current = { press, type, paste };

  useEffect(() => {
    const [el, drawn, arrow, field] = [box.current, canvas.current, pointer.current, typing.current];
    if (!el || !drawn || !arrow || !field) return;
    const stop = new AbortController();
    const { signal } = stop;
    const mac = hereIsMac();
    const there = () => ({ width: drawn.width, height: drawn.height });
    const here = () => ({ width: el.clientWidth, height: el.clientHeight });
    let look: Look = { scale: 1, x: 0, y: 0 };
    /** Whether all of it is in sight, also when the window gets another size. */
    let fits = true;
    let at = { x: 0, y: 0 };
    let hot = { x: 0, y: 0 };
    const control = () => session.about?.control === true;

    const place = () => {
      const { scale, x, y } = look;
      drawn.style.transform = `translate(${-x * scale}px, ${-y * scale}px) scale(${scale})`;
      drawn.style.imageRendering = scale >= 2 ? 'pixelated' : 'auto';
      const size = Math.max(0.75, Math.min(1.5, scale));
      arrow.style.transform = `translate(${(at.x - x) * scale - hot.x * size}px, ${(at.y - y) * scale - hot.y * size}px) scale(${size})`;
    };
    const settle = () => {
      if (el.clientWidth === 0 || drawn.width === 0) return;
      look = fits ? whole(there(), here()) : inside(look, there(), here());
      place();
    };
    // What was copied over there. A browser may only take it while somebody presses
    // something, so what it refuses waits for that.
    let waits: string | undefined;
    const keep = () => {
      const text = waits;
      if (text !== undefined) navigator.clipboard?.writeText(text).then(() => { if (waits === text) waits = undefined; }, () => {});
    };
    for (const press of ['pointerup', 'touchend', 'keydown'] as const) el.addEventListener(press, keep, { signal });
    const draw = drawsOn(drawn);
    let size = '';
    session.show({
      async draw(picture) {
        await draw(picture);
        const now = `${picture.width}x${picture.height}`;
        if (now === size) return;
        [size, fits] = [now, true];
        settle();
      },
      pointer: (x, y) => { at = { x, y }; place(); },
      shape: (shape: Shape | null) => {
        arrow.hidden = shape === null;
        const url = shape && `url(data:image/png;base64,${shape.png})`;
        hot = shape ?? { x: 0, y: 0 };
        arrow.style.cssText += shape ? `;background:${url} no-repeat;width:${shape.w}px;height:${shape.h}px` : '';
        // Somebody with a mouse sees their own pointer, and it looks like that one.
        el.style.cursor = !control() ? 'default' : shape ? `${url} ${shape.x} ${shape.y}, default` : 'none';
        place();
      },
      copied: (text) => {
        waits = text;
        keep();
      },
    });

    const watch = new ResizeObserver(settle);
    watch.observe(el);

    // A mouse.
    const spot = (e: MouseEvent) => {
      const { left, top } = el.getBoundingClientRect();
      return { x: e.clientX - left, y: e.clientY - top };
    };
    let frame = 0;
    const go = (to: { x: number; y: number }) => {
      const { width, height } = there();
      at = { x: Math.min(width - 1, Math.max(0, to.x)), y: Math.min(height - 1, Math.max(0, to.y)) };
      place();
      frame ||= requestAnimationFrame(() => { frame = 0; session.tell({ move: { x: Math.round(at.x), y: Math.round(at.y) } }); });
    };
    /** Before a button goes down, the pointer has to be there. */
    const arrive = () => {
      cancelAnimationFrame(frame);
      frame = 0;
      session.tell({ move: { x: Math.round(at.x), y: Math.round(at.y) } });
    };
    const BUTTONS = ['left', 'middle', 'right'] as const;
    if (!coarse()) {
      el.addEventListener('pointermove', (e) => { if (control()) go(dotAt(look, spot(e))); }, { signal });
      el.addEventListener('pointerdown', (e) => {
        el.focus();
        const button = BUTTONS[e.button];
        if (!control() || !button) return;
        el.setPointerCapture(e.pointerId);
        go(dotAt(look, spot(e)));
        arrive();
        session.tell({ button: { button, down: true } });
      }, { signal });
      el.addEventListener('pointerup', (e) => {
        const button = BUTTONS[e.button];
        if (!control() || !button) return;
        arrive();
        session.tell({ button: { button, down: false } });
      }, { signal });
    }
    el.addEventListener('contextmenu', (e) => e.preventDefault(), { signal });
    let left = { x: 0, y: 0 };
    const wheel = (x: number, y: number, mode: number) => {
      const turned = steps(left, { x, y, mode });
      ({ left } = turned);
      if (turned.x !== 0 || turned.y !== 0) session.tell({ wheel: { x: turned.x, y: turned.y } });
    };
    el.addEventListener('wheel', (e) => {
      e.preventDefault();
      // Pinching on a trackpad.
      if (e.ctrlKey) {
        fits = false;
        look = zoom(look, Math.exp(-e.deltaY / 120), spot(e), there(), here());
        place();
      } else if (control()) wheel(e.deltaX, e.deltaY, e.deltaMode);
    }, { signal, passive: false });

    // A keyboard.
    const key = (e: KeyboardEvent, down: boolean) => {
      if (!control() || !session.about) return;
      const sign = made(e, e.getModifierState('AltGraph'), mac);
      if (sign !== undefined) {
        e.preventDefault();
        e.stopPropagation();
        if (!down) return;
        session.tell({ release: {} });
        session.tell({ text: sign });
        return;
      }
      // The browser says what is pasted, and only if it hears of the key.
      if (pastes(e, mac)) return;
      const it = keyFor(e, mac, session.about.system);
      e.stopPropagation();
      if (it === undefined) return;
      e.preventDefault();
      if (e.repeat && !['Shift', 'Control', 'Alt', 'Meta'].includes(it)) session.tell({ key: { key: it, down: false } });
      if (!e.repeat || it.length === 1 || !['Shift', 'Control', 'Alt', 'Meta'].includes(it)) session.tell({ key: { key: it, down } });
      // A Mac says nothing of other keys that go up while Command is held.
      if (!down && e.key === 'Meta') session.tell({ release: {} });
    };
    el.addEventListener('keydown', (e) => { if (e.target === el) key(e, true); }, { signal });
    el.addEventListener('keyup', (e) => { if (e.target === el) key(e, false); }, { signal });
    el.addEventListener('blur', () => { if (control()) session.tell({ release: {} }); }, { signal });
    addEventListener('paste', (e) => {
      if (document.activeElement !== el && document.activeElement !== field) return;
      e.preventDefault();
      if (control()) does.current.paste(e.clipboardData?.getData('text/plain') ?? '');
    }, { signal });

    // Fingers.
    const letGo = coarse() ? fingers(el, {
      move: (x, y) => {
        if (!control()) {
          // There is only looking around.
          look = inside({ ...look, x: look.x - x / look.scale, y: look.y - y / look.scale }, there(), here());
          return place();
        }
        go({ x: at.x + faster(x) / look.scale, y: at.y + faster(y) / look.scale });
        look = follow(look, at, there(), here());
        place();
      },
      tap: (button, where) => {
        if (!control()) return;
        if (localStorage.getItem(DIRECT) === 'yes') go(dotAt(look, where));
        arrive();
        session.tell({ button: { button, down: true } });
        session.tell({ button: { button, down: false } });
      },
      hold: (down) => {
        if (!control()) return;
        arrive();
        session.tell({ button: { button: 'left', down } });
      },
      scroll: (x, y) => { if (control()) wheel(x * 2, y * 2, 0); },
      pinch: (by, around) => {
        fits = false;
        look = zoom(look, by, around, there(), here());
        place();
      },
    }) : () => {};
    const clear = () => { field.value = KEPT; field.setSelectionRange(KEPT.length, KEPT.length); };
    clear();
    field.addEventListener('input', (e) => {
      // A word that is still being put together, as in Japanese.
      if ((e as InputEvent).isComposing) return;
      const { value } = field;
      if (value.length < KEPT.length) does.current.press(['Backspace']);
      else if (/\n/.test(value)) does.current.press(['Enter']);
      else does.current.type(value.slice(KEPT.length));
      clear();
    }, { signal });
    field.addEventListener('compositionend', () => { does.current.type(field.value.slice(KEPT.length)); clear(); }, { signal });
    field.addEventListener('keydown', (e) => e.stopPropagation(), { signal });

    api.current = {
      actual: (on) => {
        fits = !on;
        if (on) look = follow({ ...look, scale: 1 / devicePixelRatio }, at, there(), here());
        settle();
      },
      keyboard: () => (document.activeElement === field ? field.blur() : field.focus()),
      press: (keys) => does.current.press(keys),
      full: () => { void (document.fullscreenElement ? document.exitFullscreen() : el.requestFullscreen?.()); el.focus(); },
    };
    const wake = () => { if (!document.hidden) session.wake(); };
    addEventListener('online', wake, { signal });
    document.addEventListener('visibilitychange', wake, { signal });
    if (!coarse()) el.focus();
    return () => {
      stop.abort();
      letGo();
      watch.disconnect();
      cancelAnimationFrame(frame);
      api.current = null;
    };
  }, [session]);

  const looks = session.about?.control === false;
  return (
    <div className="sc">
      <div ref={box} className="sc-box" role="application" aria-label={label} tabIndex={0} data-phase={phase.at}>
        <canvas ref={canvas} width={0} height={0} />
        <div ref={pointer} className="sc-pointer" data-always={touch || looks || undefined} aria-hidden />
        <textarea ref={typing} className="sc-typing" aria-label={`Type on ${label}`} autoCapitalize="off" autoComplete="off" autoCorrect="off" spellCheck={false} tabIndex={-1} />
      </div>
      <Notice session={session} />
      {touch && !looks && phase.at === 'open' && (
        <KeyRow
          holding={holding} onHold={hold} onKey={(one) => press([SPECIAL[one]])} onType={type}
          onPaste={() => { navigator.clipboard.readText().then(paste, () => say('This browser does not let us read the clipboard')); }}
          onKeyboard={() => api.current?.keyboard()}
        />
      )}
    </div>
  );
}

function Notice({ session }: { session: Session }) {
  const phase = useSyncExternalStore(session.subscribe, session.now);
  const lacks = useSyncExternalStore(session.subscribe, () => session.about?.lacks);
  const [read, setRead] = useState<string>();
  const [late, setLate] = useState(false);
  const since = phase.at === 'lost' ? phase.since : undefined;
  useEffect(() => {
    setLate(false);
    if (since === undefined) return;
    const timer = setTimeout(() => setLate(true), Math.max(0, since + QUIET - Date.now()));
    return () => clearTimeout(timer);
  }, [since]);
  if (phase.at === 'opening') return <p className="sc-notice" role="status">Whoever sits there sees that you look.</p>;
  if (phase.at === 'lost' && late) return <p className="sc-notice" role="status">The connection is gone. Trying again.</p>;
  if (phase.at === 'over') return <div className="sc-notice" role="status"><p>{phase.why.slice(0, 1).toUpperCase() + phase.why.slice(1)}</p><Act do={{ label: 'Try again', does: () => session.again() }} /></div>;
  if (typeof lacks === 'string' && lacks !== read) return <div className="sc-notice" role="status"><p>{lacks}</p><Act do={{ label: 'Go on', does: () => setRead(lacks) }} /></div>;
  return null;
}

/** Whether a tap presses where it is, and not where the pointer is. */
export const isDirect = (): boolean => localStorage.getItem(DIRECT) === 'yes';
export const setDirect = (on: boolean): void => { if (on) localStorage.setItem(DIRECT, 'yes'); else localStorage.removeItem(DIRECT); };
