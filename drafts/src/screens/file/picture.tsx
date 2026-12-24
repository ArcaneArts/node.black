import { Minimize2 } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, memo, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { size } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { Art } from '../../shared/art.tsx';
import { Face, Where } from '../../shared/marks.tsx';
import { type At, useHold } from '../../shared/menu.tsx';
import { growsPicture } from '../../shared/router.ts';
import type { Look, Thread } from './data.ts';
import { type Point, useZoom, type Zoom } from './zoom.ts';

const calm = matchMedia('(prefers-reduced-motion: reduce)');

/** What the fingers, or the mouse, are doing right now. */
type Hand =
  | { does: 'swipe'; from: Point; dx: number; on: boolean }
  | { does: 'pan'; from: Point; base: Zoom }
  | { does: 'pinch'; from: Point; apart: number; base: Zoom };

/** A picture with the comments on it. It can be zoomed and moved around, and
 * on a phone the whole one follows the finger to the next. */
export function Picture({ item, look, threads, chosen, draft, placing, loading, zoomed, before, after, onChoose, onPlace, onMenu, onStep }: {
  item: Item;
  look: Look;
  threads: Thread[];
  chosen: string | null;
  /** Where a comment that is not written yet will go. */
  draft: Point | null;
  /** Waiting for a press on the spot someone means. */
  placing: boolean;
  loading: boolean;
  /** Where to start zoomed in, for the picture of how that looks. */
  zoomed?: Point | undefined;
  before?: Item | undefined;
  after?: Item | undefined;
  onChoose: (id: string) => void;
  onPlace: (spot: Point | null) => void;
  onMenu: (at: At) => void;
  onStep: (by: 1 | -1) => void;
}) {
  const { ended, ...hold } = useHold((at) => !placing && onMenu(at));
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
  const inside = zoom.s > 1;

  const inOrOut = (at: Point) => (now.current.s > 1 ? whole() : carry(now.current, 2.5, at, at, true));

  const slide = (to: string, quick = false) => {
    if (!strip.current) return;
    strip.current.style.transition = quick || calm.matches ? 'none' : 'translate 260ms var(--ease)';
    strip.current.style.translate = to;
  };
  const down = (e: PointerEvent) => {
    if (loading || e.button !== 0) return;
    const at = { x: e.clientX, y: e.clientY };
    finger.current = e.pointerType === 'touch';
    if (e.isPrimary) {
      fingers.current.clear();
      dragged.current = false;
    }
    fingers.current.set(e.pointerId, at);
    const [a, b] = [...fingers.current.values()];
    if (a && b) {
      hold.onPointerUp();
      slide('0 0', true);
      dragged.current = true;
      for (const id of fingers.current.keys()) view.current?.setPointerCapture(id);
      hand.current = { does: 'pinch', from: halfway(a, b), apart: Math.max(1, distance(a, b)), base: now.current };
      return;
    }
    hold.onPointerDown(e);
    if (now.current.s > 1) hand.current = { does: 'pan', from: at, base: now.current };
    else if (e.pointerType !== 'mouse' && !placing && (before || after)) {
      hand.current = { does: 'swipe', from: at, dx: 0, on: false };
      setNear(true);
    }
  };
  const move = (e: PointerEvent) => {
    hold.onPointerMove(e);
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
    hold.onPointerUp();
    fingers.current.delete(e.pointerId);
    const doing = hand.current;
    const [left] = [...fingers.current.values()];
    // One finger of two was lifted, and the other goes on moving it.
    hand.current = left ? { does: 'pan', from: left, base: now.current } : null;
    if (doing?.does === 'swipe' && doing.on) {
      const by = doing.dx > 0 ? -1 : 1;
      if (e.type === 'pointerup' && Math.abs(doing.dx) > 60 && (by === 1 ? after : before)) {
        slide(`calc(${-by} * (100% + 16px)) 0`);
        setTimeout(() => onStep(by), calm.matches ? 0 : 220);
      } else slide('0 0');
    }
    if (e.type !== 'pointerup' || e.pointerType === 'mouse' || dragged.current || placing || onPin(e.target)) return;
    const at = { x: e.clientX, y: e.clientY };
    const twice = e.timeStamp - tapped.current.at < 320 && distance(tapped.current, at) < 36;
    tapped.current = { ...at, at: twice ? 0 : e.timeStamp };
    if (twice) inOrOut(at);
  };

  // React listens to the wheel without being able to stop the page from
  // moving, so these are added by hand.
  useEffect(() => {
    const el = view.current;
    if (!el || loading) return;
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
      if (e.metaKey || e.ctrlKey || e.altKey || on?.closest('textarea, input:not([type=range]), [role=menu], [role=dialog]')) return;
      const { s, x, y } = now.current;
      const far = { ArrowLeft: [1, 0], ArrowRight: [-1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[e.key];
      if (e.key === '+' || e.key === '=') carry(now.current, s * 1.5, middle(), middle(), true);
      else if (e.key === '-') carry(now.current, s / 1.5, middle(), middle(), true);
      else if (e.key === '0' || (e.key === 'Escape' && s > 1)) whole();
      else if (far && s > 1 && !on?.closest('input')) set({ s, x: x + (far[0] ?? 0) * 90, y: y + (far[1] ?? 0) * 90, smooth: true });
      else return;
      e.preventDefault();
    };
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('gesturestart', pinch);
    el.addEventListener('gesturechange', pinch);
    addEventListener('keydown', keys);
    return () => {
      el.removeEventListener('wheel', wheel);
      el.removeEventListener('gesturestart', pinch);
      el.removeEventListener('gesturechange', pinch);
      removeEventListener('keydown', keys);
    };
  }, [loading]);

  useLayoutEffect(() => {
    const box = strip.current?.getBoundingClientRect();
    if (!zoomed || !box) return;
    const at = { x: box.left + box.width * zoomed.x, y: box.top + box.height * zoomed.y };
    carry(now.current, 2.5, at, middle());
  }, []);

  // A comment chosen from the list may be outside the window.
  useEffect(() => {
    const place = threads.find((one) => one.id === chosen)?.place;
    if (place && 'x' in place) reveal(place);
  }, [chosen]);

  /** Where a spot is now. Pins are not inside the picture, so they keep their
   * size when it grows. */
  const spotAt = ({ x, y }: Point): CSSProperties => ({ left: along(x, zoom.s, zoom.x), top: along(y, zoom.s, zoom.y) });

  const hint = placing && <span className="file-hint glass">{innerWidth < 700 ? 'Tap' : 'Click'} the spot you mean</span>;
  return (
    <div
      ref={view}
      className="file-picture"
      data-zoomed={inside || undefined}
      data-smooth={zoom.smooth || undefined}
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onMenu({ x: e.clientX, y: e.clientY }); }}
      onDoubleClick={(e) => {
        // Two taps are counted above, since not every browser reports them.
        if (!finger.current && !loading && !placing && !onPin(e.target)) inOrOut({ x: e.clientX, y: e.clientY });
      }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      <div className="file-strip" ref={strip}>
        {near && !inside && before && <div className="file-frame before"><Art seed={before.seed} /></div>}
        <div
          className="file-frame"
          role="img"
          aria-label={item.name}
          style={{ ...growsPicture(item.id), ...(inside && { transform: `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.s})` }) }}
        >
          <Drawn look={look} blurred={loading} />
        </div>
        {near && !inside && after && <div className="file-frame after"><Art seed={after.seed} /></div>}
        {!loading && threads.map((thread) => thread.place && 'x' in thread.place && (
          <button
            key={thread.id}
            type="button"
            className="file-pin"
            data-thread={thread.id}
            data-on={chosen === thread.id || undefined}
            style={spotAt(thread.place)}
            aria-label={`${user(thread.remarks[0]?.who ?? '').name}: ${thread.remarks[0]?.text}`}
            onClick={() => !ended() && !dragged.current && onChoose(thread.id)}
          >
            <Face id={thread.remarks[0]?.who ?? ''} size={26} />
          </button>
        ))}
        {draft && <span className="file-pin draft" style={spotAt(draft)} aria-hidden><i /></span>}
        {placing && (
          <Placing
            start={draft ?? { x: 0.5, y: 0.5 }}
            spotAt={spotAt}
            style={{ ...spotAt({ x: 0, y: 0 }), width: `${zoom.s * 100}%`, height: `${zoom.s * 100}%` }}
            dragged={() => dragged.current}
            onMove={reveal}
            onPlace={onPlace}
          />
        )}
        {!inside && hint}
        {loading && (
          <span className="file-getting glass" role="status">
            <Where sync="online" progress={0.37} />Getting {size(item.bytes * 0.37)} of {size(item.bytes)}
          </span>
        )}
      </div>
      {inside && hint}
      {inside && (
        <button type="button" className="file-zoom glass" aria-label={`Zoomed in ${times(zoom.s)}. Show the whole picture`} title="Show the whole picture" onClick={whole}>
          {times(zoom.s)}<Minimize2 size={14} aria-hidden />
        </button>
      )}
    </div>
  );
}

const distance = (a: Point, b: Point) => Math.hypot(a.x - b.x, a.y - b.y);
const halfway = (a: Point, b: Point): Point => ({ x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 });
const onPin = (target: EventTarget) => target instanceof Element && target.closest('.file-pin, .file-zoom') !== null;
const times = (s: number) => `${s.toFixed(1).replace('.0', '')}×`;
const along = (part: number, s: number, moved: number) => (s === 1 ? `${part * 100}%` : `calc(${50 + (part - 0.5) * 100 * s}% + ${moved}px)`);

/** One version of a picture. */
const Drawn = memo(function Drawn({ look, blurred }: { look: Look; blurred: boolean }) {
  return (
    <>
      <Art
        seed={look.seed}
        style={{
          filter: blurred ? 'blur(22px)' : look.dull ? 'saturate(0.5) brightness(0.86)' : undefined,
          transform: blurred ? 'scale(1.2)' : look.crooked ? 'rotate(-3.2deg) scale(1.13)' : undefined,
        }}
      />
      {look.dust && !blurred && <i className="file-dust" />}
    </>
  );
});

/** Takes the press that says where. The arrow keys move the spot too. It lies
 * exactly over the picture, however large that is. */
function Placing({ start, style, spotAt, dragged, onMove, onPlace }: {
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
  useEffect(() => layer.current?.focus({ preventScroll: true }), []);
  const keys = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 0.1 : 0.02;
    const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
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
  return (
    <>
      <button
        ref={layer}
        type="button"
        className="file-placing"
        style={style}
        aria-label="Press the spot you mean, or move it with the arrow keys and press Enter"
        onKeyDown={keys}
        onClick={(e) => {
          if (e.detail === 0 || dragged()) return;
          const box = e.currentTarget.getBoundingClientRect();
          onPlace({ x: (e.clientX - box.left) / box.width, y: (e.clientY - box.top) / box.height });
        }}
      />
      {keyed && <span className="file-pin draft" style={{ ...spotAt(spot), zIndex: 5 }}><i /></span>}
    </>
  );
}
