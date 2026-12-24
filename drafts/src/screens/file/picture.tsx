import { type KeyboardEvent, type PointerEvent, useEffect, useRef, useState } from 'react';
import { user } from '../../data/people.ts';
import { size } from '../../data/time.ts';
import type { Item } from '../../data/types.ts';
import { Art } from '../../shared/art.tsx';
import { Face, Where } from '../../shared/marks.tsx';
import { type At, useHold } from '../../shared/menu.tsx';
import { growsPicture } from '../../shared/router.ts';
import type { Look, Thread } from './data.ts';

type Spot = { x: number; y: number };

const calm = matchMedia('(prefers-reduced-motion: reduce)');

/** A picture with the comments on it. On a phone it follows the finger to the
 * one before or after. */
export function Picture({ item, look, threads, chosen, draft, placing, loading, before, after, onChoose, onPlace, onMenu, onStep }: {
  item: Item;
  look: Look;
  threads: Thread[];
  chosen: string | null;
  /** Where a comment that is not written yet will go. */
  draft: Spot | null;
  /** Waiting for a press on the spot someone means. */
  placing: boolean;
  loading: boolean;
  before?: Item | undefined;
  after?: Item | undefined;
  onChoose: (id: string) => void;
  onPlace: (spot: Spot | null) => void;
  onMenu: (at: At) => void;
  onStep: (by: 1 | -1) => void;
}) {
  const { ended, ...hold } = useHold((at) => !placing && onMenu(at));
  const strip = useRef<HTMLDivElement>(null);
  const from = useRef<{ x: number; y: number; dx: number; on: boolean } | null>(null);
  const [near, setNear] = useState(false);

  const slide = (to: string, quick = false) => {
    if (!strip.current) return;
    strip.current.style.transition = quick || calm.matches ? 'none' : 'translate 260ms var(--ease)';
    strip.current.style.translate = to;
  };
  const down = (e: PointerEvent) => {
    hold.onPointerDown(e);
    if (e.pointerType === 'mouse' || placing || !(before || after)) return;
    from.current = { x: e.clientX, y: e.clientY, dx: 0, on: false };
    setNear(true);
  };
  const move = (e: PointerEvent) => {
    hold.onPointerMove(e);
    const start = from.current;
    if (!start) return;
    start.dx = e.clientX - start.x;
    if (!start.on && Math.abs(start.dx) > 10 && Math.abs(start.dx) > Math.abs(e.clientY - start.y)) {
      start.on = true;
      e.currentTarget.setPointerCapture(e.pointerId);
    }
    if (start.on) slide(`${start.dx * ((start.dx > 0 ? before : after) ? 1 : 0.25)}px 0`, true);
  };
  const up = (e: PointerEvent) => {
    hold.onPointerUp();
    const start = from.current;
    from.current = null;
    if (!start?.on) return;
    const by = start.dx > 0 ? -1 : 1;
    if (e.type === 'pointerup' && Math.abs(start.dx) > 60 && (by === 1 ? after : before)) {
      slide(`calc(${-by} * (100% + 16px)) 0`);
      setTimeout(() => onStep(by), calm.matches ? 0 : 220);
    } else slide('0 0');
  };

  return (
    <div
      className="file-picture"
      onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onMenu({ x: e.clientX, y: e.clientY }); }}
      onPointerDown={down}
      onPointerMove={move}
      onPointerUp={up}
      onPointerCancel={up}
    >
      <div className="file-strip" ref={strip}>
        {near && before && <div className="file-frame before"><Art seed={before.seed} /></div>}
        <div className="file-frame" role="img" aria-label={item.name} style={growsPicture(item.id)}>
          <Drawn look={look} blurred={loading} />
        </div>
        {near && after && <div className="file-frame after"><Art seed={after.seed} /></div>}
        {!loading && threads.map((thread) => thread.place && 'x' in thread.place && (
          <button
            key={thread.id}
            type="button"
            className="file-pin"
            data-thread={thread.id}
            data-on={chosen === thread.id || undefined}
            style={{ left: `${thread.place.x * 100}%`, top: `${thread.place.y * 100}%` }}
            aria-label={`${user(thread.remarks[0]?.who ?? '').name}: ${thread.remarks[0]?.text}`}
            onClick={() => !ended() && onChoose(thread.id)}
          >
            <Face id={thread.remarks[0]?.who ?? ''} size={26} />
          </button>
        ))}
        {draft && <span className="file-pin draft" style={{ left: `${draft.x * 100}%`, top: `${draft.y * 100}%` }} aria-hidden><i /></span>}
        {placing && <Placing start={draft ?? { x: 0.5, y: 0.5 }} onPlace={onPlace} />}
      </div>
      {loading && (
        <span className="file-getting glass" role="status">
          <Where sync="online" progress={0.37} />Getting {size(item.bytes * 0.37)} of {size(item.bytes)}
        </span>
      )}
    </div>
  );
}

/** One version of a picture. */
function Drawn({ look, blurred }: { look: Look; blurred: boolean }) {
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
}

/** Takes the press that says where. The arrow keys move the spot too. */
function Placing({ start, onPlace }: { start: Spot; onPlace: (spot: Spot | null) => void }) {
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
      setKeyed(true);
      setSpot((now) => ({ x: Math.min(0.98, Math.max(0.02, now.x + (by[0] ?? 0))), y: Math.min(0.98, Math.max(0.05, now.y + (by[1] ?? 0))) }));
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };
  return (
    <button
      ref={layer}
      type="button"
      className="file-placing"
      aria-label="Press the spot you mean, or move it with the arrow keys and press Enter"
      onKeyDown={keys}
      onClick={(e) => {
        if (e.detail === 0) return;
        const box = e.currentTarget.getBoundingClientRect();
        onPlace({ x: (e.clientX - box.left) / box.width, y: (e.clientY - box.top) / box.height });
      }}
    >
      {keyed && <span className="file-pin draft" style={{ left: `${spot.x * 100}%`, top: `${spot.y * 100}%` }}><i /></span>}
      <span className="file-hint glass">{innerWidth < 700 ? 'Tap' : 'Click'} the spot you mean</span>
    </button>
  );
}
