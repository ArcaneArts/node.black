import { ChevronLeft, ChevronRight, Minimize2 } from 'lucide-react';
import { type CSSProperties, type PointerEvent, type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react';
import './picture.css';
import { isFromEdge } from './swipe.tsx';
import { useHost } from './host.tsx';
import { FaceAt } from './marks.tsx';
import { isCalm, useWidth } from './width.ts';
import { type Point, useZoom, type Zoom } from './zoom.ts';

/** A comment on a spot. `x` and `y` go from 0 to 1. */
export interface Pin extends Point {
  id: string;
  who: string;
  /** Its first words. */
  text: string;
}

/** What the fingers, or the mouse, are doing right now. */
type Hand =
  | { does: 'swipe'; from: Point; dx: number; on: boolean }
  | { does: 'pan'; from: Point; base: Zoom }
  | { does: 'pinch'; from: Point; apart: number; base: Zoom };

/** One picture, as large as there is room, with the comments on it. It zooms
 * with a wheel, two fingers, two taps or the keyboard. On a phone the next one
 * follows the finger. */
export function Picture({ src, name, instead, onInstead, pins = [], chosen = null, onChoose, placing = false, draft = null, onPlace, before, after, onStep, start }: {
  /** Its address. Another version of the same picture keeps the same part in
   * sight. */
  src: string;
  name: string;
  /** What to show if this browser cannot draw the first one, such as a photo in a
   * format of one maker. */
  instead?: string | undefined;
  /** That is what happened. */
  onInstead?: () => void;
  pins?: readonly Pin[];
  chosen?: string | null;
  onChoose?: (id: string) => void;
  /** Waits for a press on the spot somebody means. */
  placing?: boolean;
  /** Where a comment that is not written yet will go. */
  draft?: Point | null;
  /** The spot, or null if they changed their mind. */
  onPlace?: (spot: Point | null) => void;
  /** The addresses of the ones beside it. */
  before?: string | undefined;
  after?: string | undefined;
  onStep?: (by: 1 | -1) => void;
  /** Zoomed in on this spot at first. */
  start?: Point;
}) {
  const { person } = useHost();
  const view = useRef<HTMLDivElement>(null);
  const strip = useRef<HTMLDivElement>(null);
  const { zoom, now, set, carry, middle, reveal, whole } = useZoom(view, strip);
  const fingers = useRef(new Map<number, Point>());
  const hand = useRef<Hand | null>(null);
  /** The press that is ending moved something, so it is not a click. */
  const dragged = useRef(false);
  const tapped = useRef({ x: 0, y: 0, at: 0 });
  const finger = useRef(false);
  const [near, setNear] = useState(false);
  const [shape, setShape] = useState<{ ratio: number; width: number } | null>(null);
  const [broken, setBroken] = useState(false);
  /** The one that could not be drawn. */
  const [undrawn, setUndrawn] = useState<string | null>(null);
  const from = instead !== undefined && undrawn === src ? instead : src;
  const frame = useRef<HTMLDivElement>(null);
  const inside = zoom.s > 1;
  const [pixels, setPixels] = useState(0);
  // The strip is the unzoomed fit. Its CSS width can stay the same when
  // the window moves between displays of different densities.
  useLayoutEffect(() => {
    const box = strip.current;
    if (!box) return;
    const measure = () => setPixels(box.getBoundingClientRect().width * devicePixelRatio);
    const size = new ResizeObserver(measure);
    size.observe(box);
    let density: MediaQueryList;
    const watch = () => {
      measure();
      density = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
      density.addEventListener('change', watch, { once: true });
    };
    watch();
    return () => {
      size.disconnect();
      density.removeEventListener('change', watch);
    };
  }, []);

  const inOrOut = (at: Point) => (now.current.s > 1 ? whole() : carry(now.current, 2.5, at, at, true));
  const slide = (to: string, quick = false) => {
    if (!strip.current) return;
    strip.current.style.transition = quick || isCalm() ? 'none' : 'translate 260ms var(--ease)';
    strip.current.style.translate = to;
  };

  const down = (e: PointerEvent) => {
    if (!shape || e.button !== 0) return;
    const at = { x: e.clientX, y: e.clientY };
    finger.current = e.pointerType === 'touch';
    if (e.isPrimary) {
      fingers.current.clear();
      dragged.current = false;
    }
    fingers.current.set(e.pointerId, at);
    const [a, b] = [...fingers.current.values()];
    // Two fingers, or a finger that points at a spot, do not open the menu.
    if (b || placing) e.stopPropagation();
    if (a && b) {
      slide('0 0', true);
      dragged.current = true;
      for (const id of fingers.current.keys()) view.current?.setPointerCapture(id);
      hand.current = { does: 'pinch', from: halfway(a, b), apart: Math.max(1, distance(a, b)), base: now.current };
    } else if (now.current.s > 1) hand.current = { does: 'pan', from: at, base: now.current };
    else if (e.pointerType !== 'mouse' && !isFromEdge(e) && !placing && (before || after)) {
      hand.current = { does: 'swipe', from: at, dx: 0, on: false };
      setNear(true);
    }
  };
  const move = (e: PointerEvent) => {
    if (!fingers.current.has(e.pointerId)) return;
    const at = { x: e.clientX, y: e.clientY };
    fingers.current.set(e.pointerId, at);
    const doing = hand.current;
    if (doing?.does === 'pinch') {
      const [a, b] = [...fingers.current.values()];
      if (a && b) carry(doing.base, (doing.base.s * distance(a, b)) / doing.apart, doing.from, halfway(a, b));
    } else if (doing?.does === 'pan') {
      if (!dragged.current && distance(doing.from, at) > 4) {
        dragged.current = true;
        view.current?.setPointerCapture(e.pointerId);
      }
      if (dragged.current) carry(doing.base, doing.base.s, doing.from, at);
    } else if (doing?.does === 'swipe') {
      doing.dx = at.x - doing.from.x;
      if (!doing.on && Math.abs(doing.dx) > 10 && Math.abs(doing.dx) > Math.abs(at.y - doing.from.y)) {
        doing.on = true;
        dragged.current = true;
        view.current?.setPointerCapture(e.pointerId);
      }
      if (doing.on) slide(`${doing.dx * ((doing.dx > 0 ? before : after) ? 1 : 0.25)}px 0`, true);
    }
  };
  const up = (e: PointerEvent) => {
    fingers.current.delete(e.pointerId);
    const doing = hand.current;
    const [left] = [...fingers.current.values()];
    // One finger of two was lifted, and the other goes on moving it.
    hand.current = left ? { does: 'pan', from: left, base: now.current } : null;
    if (doing?.does === 'swipe' && doing.on) {
      const by = doing.dx > 0 ? -1 : 1;
      if (e.type === 'pointerup' && Math.abs(doing.dx) > 60 && (by === 1 ? after : before)) {
        slide(`calc(${-by} * (100cqw + 16px)) 0`);
        setTimeout(() => onStep?.(by), isCalm() ? 0 : 220);
      } else slide('0 0');
    }
    if (e.type !== 'pointerup' || e.pointerType === 'mouse' || dragged.current || placing || onPin(e.target)) return;
    const at = { x: e.clientX, y: e.clientY };
    const twice = e.timeStamp - tapped.current.at < 320 && distance(tapped.current, at) < 36;
    tapped.current = { ...at, at: twice ? 0 : e.timeStamp };
    if (twice) inOrOut(at);
  };

  const step = useRef(onStep);
  step.current = onStep;
  // React listens to the wheel without being able to stop the page from
  // moving, so these are added by hand.
  const ready = shape !== null;
  useEffect(() => {
    const el = view.current;
    if (!el || !ready) return;
    const wheel = (e: WheelEvent) => {
      const at = { x: e.clientX, y: e.clientY };
      // Browsers report a pinch on a trackpad as the wheel with Control held.
      if (e.ctrlKey) carry(now.current, now.current.s * Math.exp(-Math.max(-30, Math.min(30, e.deltaY)) * 0.012), at, at);
      else if (now.current.s > 1) set({ ...now.current, x: now.current.x - e.deltaX, y: now.current.y - e.deltaY, smooth: false });
      else return;
      e.preventDefault();
    };
    // Safari has its own events for the trackpad.
    let base = now.current;
    const pinch = (e: Event) => {
      const { scale = 1, clientX = 0, clientY = 0 } = e as Event & { scale?: number; clientX?: number; clientY?: number };
      e.preventDefault();
      if (fingers.current.size > 0) return;
      if (e.type === 'gesturestart') base = now.current;
      else carry(base, base.s * scale, { x: clientX, y: clientY }, { x: clientX, y: clientY });
    };
    const keys = (e: globalThis.KeyboardEvent) => {
      const on = e.target instanceof HTMLElement ? e.target : null;
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || on?.closest('textarea, input, [contenteditable=true], [role=menu]')) return;
      // Another dialog than the one it is in has the keyboard.
      const inside = on?.closest('[role=dialog]') ?? null;
      if (inside && inside !== over) return;
      const { s, x, y } = now.current;
      const far = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key];
      if (e.key === '+' || e.key === '=') carry(now.current, s * 1.5, middle(), middle(), true);
      else if (e.key === '-') carry(now.current, s / 1.5, middle(), middle(), true);
      else if (e.key === '0' || (e.key === 'Escape' && s > 1)) whole();
      else if (far && s > 1) set({ s, x: x + (far[0] ?? 0) * 90, y: y + (far[1] ?? 0) * 90, smooth: true });
      // Zoomed out, the arrow keys go to the next picture.
      else if (far?.[0] && step.current) step.current(far[0] > 0 ? -1 : 1);
      else return;
      e.preventDefault();
    };
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('gesturestart', pinch);
    el.addEventListener('gesturechange', pinch);
    // In a quick look its keys come first, and those of the quick look after.
    const over = el.closest<HTMLElement>('[role=dialog]');
    const from: HTMLElement | Window = over ?? window;
    from.addEventListener('keydown', keys as EventListener);
    return () => {
      el.removeEventListener('wheel', wheel);
      el.removeEventListener('gesturestart', pinch);
      el.removeEventListener('gesturechange', pinch);
      from.removeEventListener('keydown', keys as EventListener);
    };
  }, [ready]);

  useLayoutEffect(() => {
    const box = strip.current?.getBoundingClientRect();
    if (start && box && ready) carry(now.current, 2.5, { x: box.left + box.width * start.x, y: box.top + box.height * start.y }, middle());
  }, [ready]);

  // A comment chosen from the list may be outside the window.
  useEffect(() => {
    const pin = pins.find((one) => one.id === chosen);
    if (pin) reveal(pin);
  }, [chosen]);

  /** Where a spot is now. Pins are not inside the picture, so they keep their
   * size when it grows. */
  const spotAt = ({ x, y }: Point): CSSProperties => ({ left: along(x, zoom.s, zoom.x), top: along(y, zoom.s, zoom.y) });
  const hint = placing && <span className="nb-picture-hint nb-glass">{innerWidth < 700 ? 'Tap' : 'Click'} the spot you mean</span>;

  return (
    <div
      ref={view}
      className="nb-picture"
      data-zoomed={inside || undefined}
      data-smooth={zoom.smooth || undefined}
      data-waiting={(!shape && !broken) || undefined}
      data-broken={broken || undefined}
      onDoubleClick={(e) => {
        // Two taps are counted above, since not every browser reports them.
        if (!finger.current && shape && !placing && !onPin(e.target)) inOrOut({ x: e.clientX, y: e.clientY });
      }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      <div className="nb-picture-strip" ref={strip} style={{ '--ratio': shape?.ratio ?? 1.5 } as CSSProperties}>
        {near && !inside && before && <div className="nb-picture-frame" data-side="before"><img src={before} alt="" /></div>}
        <div
          ref={frame}
          className="nb-picture-frame"
          role="img"
          aria-label={name}
          aria-busy={(!shape && !broken) || undefined}
          style={inside ? { transform: `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.s})` } : undefined}
        >
          <img
            src={from} alt="" draggable={false} decoding="async"
            data-pixels={shape && !/\.svgz?$/i.test(name) && pixels * zoom.s > shape.width || undefined}
            onLoad={({ currentTarget: { naturalWidth: w, naturalHeight: h } }) => { setBroken(false); setShape(w && h ? { ratio: w / h, width: w } : { ratio: 1.5, width: 1200 }); }}
            onError={() => {
              if (instead === undefined || from === instead) return setBroken(true);
              setUndrawn(src);
              onInstead?.();
            }}
          />
        </div>
        {near && !inside && after && <div className="nb-picture-frame" data-side="after"><img src={after} alt="" /></div>}
        {shape && pins.map((one) => (
          <button
            key={one.id} type="button" className="nb-pin" data-pin={one.id} data-on={chosen === one.id || undefined} style={spotAt(one)}
            aria-label={`${person(one.who).name}: ${one.text}`}
            onClick={() => !dragged.current && onChoose?.(one.id)}
          >
            <FaceAt who={one.who} px={26} />
          </button>
        ))}
        {draft && <span className="nb-pin" data-draft style={spotAt(draft)} aria-hidden><i /></span>}
        {placing && shape && (
          <Placing
            frame={frame} start={draft ?? { x: 0.5, y: 0.5 }} spotAt={spotAt} dragged={() => dragged.current} onMove={reveal} onPlace={(spot) => onPlace?.(spot)}
            style={{ ...spotAt({ x: 0, y: 0 }), width: `${zoom.s * 100}%`, height: `${zoom.s * 100}%` }}
          />
        )}
        {!inside && hint}
        {broken && <span className="nb-picture-hint nb-glass" role="status">This picture cannot be shown</span>}
      </div>
      {inside && hint}
      {inside && (
        <button type="button" className="nb-picture-out nb-glass" aria-label={`Zoomed in ${times(zoom.s)}. Show the whole picture`} title="Show the whole picture" onClick={whole}>
          {times(zoom.s)}<Minimize2 size={14} aria-hidden />
        </button>
      )}
    </div>
  );
}

const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
const halfway = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
const onPin = (target: EventTarget) => target instanceof Element && target.closest('.nb-pin, .nb-picture-out') !== null;
const times = (s: number) => `${s.toFixed(1).replace('.0', '')}×`;
const along = (part: number, s: number, moved: number) => (s === 1 ? `${part * 100}%` : `calc(${50 + (part - 0.5) * 100 * s}% + ${moved}px)`);

/** Takes the press that says where. The arrow keys move the spot too. It lies
 * exactly over the picture, however large that is. */
function Placing({ frame, start, style, spotAt, dragged, onMove, onPlace }: {
  /** The picture as it is drawn. On its way to another size it is not where this
   * layer is. */
  frame: RefObject<HTMLElement | null>;
  start: Point;
  style: CSSProperties;
  spotAt: (spot: Point) => CSSProperties;
  dragged: () => boolean;
  onMove: (spot: Point) => void;
  onPlace: (spot: Point | null) => void;
}) {
  const [spot, setSpot] = useState(start);
  const [keyed, setKeyed] = useState(false);
  const layer = useRef<HTMLButtonElement>(null);
  const latest = useRef<(e: KeyboardEvent) => void>(() => {});
  /** What was under the finger when it came down. */
  const pressed = useRef<Point | null>(null);
  useEffect(() => {
    layer.current?.focus({ preventScroll: true });
    const listen = (e: KeyboardEvent) => latest.current(e);
    addEventListener('keydown', listen, true);
    return () => removeEventListener('keydown', listen, true);
  }, []);
  const keys = (e: KeyboardEvent) => {
    // Wherever the focus is, such as on a flyout that is still closing.
    if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey || (e.target instanceof Element && e.target.closest('input, textarea, [contenteditable=true], [role=menu]'))) return;
    const far = e.shiftKey ? 0.1 : 0.02;
    const by = { ArrowLeft: [-far, 0], ArrowRight: [far, 0], ArrowUp: [0, -far], ArrowDown: [0, far] }[e.key];
    if (e.key === 'Escape') onPlace(null);
    else if (e.key === 'Enter' || e.key === ' ') onPlace(spot);
    else if (by) {
      const next = { x: Math.min(0.98, Math.max(0.02, spot.x + (by[0] ?? 0))), y: Math.min(0.98, Math.max(0.05, spot.y + (by[1] ?? 0))) };
      setKeyed(true);
      setSpot(next);
      onMove(next);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };
  latest.current = keys;
  return (
    <>
      <button
        ref={layer}
        type="button"
        className="nb-placing"
        style={style}
        aria-label="Press the spot you mean, or move it with the arrow keys and press Enter"
        onPointerDown={(e) => {
          const box = frame.current?.getBoundingClientRect();
          const part = (at: number, size: number) => Math.min(1, Math.max(0, at / size));
          pressed.current = box ? { x: part(e.clientX - box.left, box.width), y: part(e.clientY - box.top, box.height) } : null;
        }}
        onClick={(e) => {
          if (e.detail !== 0 && !dragged() && pressed.current) onPlace(pressed.current);
        }}
      />
      {keyed && <span className="nb-pin" data-draft data-keyed style={spotAt(spot)}><i /></span>}
    </>
  );
}

/** Which one of several this is, and going to the next. In the `tools` of a
 * `Screen`. Not on a phone, where a finger does it. */
export function Steps({ at, of, what, onStep }: {
  /** Counted from 0. */
  at: number;
  /** How many there are, if that is known. */
  of: number | undefined;
  /** Such as `picture`. */
  what: string;
  onStep: (by: 1 | -1) => void;
}): ReactNode {
  if (useWidth() === 'phone') return null;
  return (
    <span className="nb-steps">
      <button type="button" className="nb-act" data-kind="icon" aria-label={`Previous ${what}`} disabled={at <= 0} onClick={() => onStep(-1)}><ChevronLeft size={18} /></button>
      {of !== undefined && <span>{(at + 1).toLocaleString('en')} of {of.toLocaleString('en')}</span>}
      <button type="button" className="nb-act" data-kind="icon" aria-label={`Next ${what}`} disabled={of !== undefined && at >= of - 1} onClick={() => onStep(1)}><ChevronRight size={18} /></button>
    </span>
  );
}
