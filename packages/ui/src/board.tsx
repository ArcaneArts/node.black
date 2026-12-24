import { Plus } from 'lucide-react';
import { type KeyboardEvent, type PointerEvent, type ReactNode, useLayoutEffect, useRef, useState } from 'react';
import './board.css';
import { type Acts, readyAll } from './acts.tsx';
import { Faces, Status, Tag } from './marks.tsx';
import { openMenu, useMenuOn } from './menu.tsx';
import type { Live, Tint } from './types.ts';
import { isCalm } from './width.ts';

export interface Card {
  id: string;
  name: string;
  note?: ReactNode;
  live?: Live | undefined;
  who?: readonly string[] | undefined;
  tags?: readonly { name: string; tint?: Tint }[] | undefined;
  /** Fills the top of the card, edge to edge. */
  cover?: ReactNode;
}

export interface Lane<T> {
  id: string;
  name: string;
  tint?: Tint | undefined;
  cards: readonly T[];
  /** Why nothing can be put here. It stays, dimmed, while something is moved. */
  not?: string | undefined;
}

/** Where the lifted card would land. */
interface Spot {
  lane: string;
  before: string | null;
}

interface Lifted {
  id: string;
  /** From the pointer to the corner of the card. */
  dx: number;
  dy: number;
  width: number;
  height: number;
  x: number;
  y: number;
  keys: boolean;
}

/** Things in lanes, such as tasks by status. They are dragged with a mouse,
 * after a short hold with a finger, or with Space and the arrow keys. */
export function Board<T>({ label, lanes, draw, acts = [], onOpen, onMove, onAdd }: {
  label: string;
  lanes: readonly Lane<T>[];
  draw: (one: T) => Card;
  acts?: Acts<T>;
  onOpen: (one: T) => void;
  /** `before` is the ID of the card it now stands in front of, or null for the
   * end of the lane. */
  onMove?: (one: T, to: string, before: string | null) => void;
  onAdd?: (lane: string) => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [lifted, drawLifted] = useState<Lifted | null>(null);
  const [spot, drawSpot] = useState<Spot | null>(null);
  const [said, setSaid] = useState('');
  /** The same two, up to date before the next drawing. */
  const now = useRef<{ lifted: Lifted | null; spot: Spot | null }>({ lifted: null, spot: null });
  const setLifted = (to: Lifted | null) => {
    now.current.lifted = to;
    drawLifted(to);
  };
  const setSpot = (to: Spot | null) => {
    now.current.spot = to;
    drawSpot(to);
  };
  const wait = useRef<ReturnType<typeof setTimeout>>(undefined);
  const dropped = useRef(false);

  const cardOf = (id: string) => lanes.flatMap((lane) => lane.cards.map((one) => ({ lane, one, card: draw(one) }))).find(({ card }) => card.id === id);

  const lift = (el: HTMLElement, id: string, x: number, y: number, keys = false) => {
    const rect = el.getBoundingClientRect();
    const lane = cardOf(id)?.lane;
    if (!lane) return;
    const i = lane.cards.findIndex((one) => draw(one).id === id);
    const next = lane.cards[i + 1];
    setSpot({ lane: lane.id, before: next ? draw(next).id : null });
    setLifted({ id, dx: x - rect.left, dy: y - rect.top, width: rect.width, height: rect.height, x, y, keys });
    navigator.vibrate?.(8);
  };
  const drop = (keep: boolean) => {
    const { lifted: was, spot: to } = now.current;
    setLifted(null);
    setSpot(null);
    if (!was || !to) return;
    dropped.current = true;
    const found = cardOf(was.id);
    if (!keep || !found) return setSaid(`${found?.card.name ?? 'It'} stayed where it was`);
    const lane = lanes.find((one) => one.id === to.lane);
    const at = found.lane.cards.findIndex((one) => draw(one).id === was.id);
    const next = found.lane.cards[at + 1];
    if (lane?.id === found.lane.id && (next ? draw(next).id : null) === to.before) return;
    onMove?.(found.one, to.lane, to.before);
    setSaid(`${found.card.name} is in ${lane?.name}`);
  };

  /** Finds the place under a point: a lane, and the card it would stand before. */
  const aim = (x: number, y: number, id: string) => {
    const all = [...(box.current?.querySelectorAll<HTMLElement>('[data-lane]') ?? [])];
    const lane = all.find((one) => {
      const { left, right } = one.getBoundingClientRect();
      return x >= left - 8 && x <= right + 8;
    });
    if (!lane || lane.hasAttribute('data-not')) return;
    const cards = [...lane.querySelectorAll<HTMLElement>('[data-card]')].filter((one) => one.dataset.card !== id);
    const before = cards.find((one) => {
      const { top, height } = one.getBoundingClientRect();
      return y < top + height / 2;
    });
    const next = { lane: lane.dataset.lane ?? '', before: before?.dataset.card ?? null };
    const was = now.current.spot;
    if (!was || was.lane !== next.lane || was.before !== next.before) setSpot(next);
  };

  const hand = useRef<{ id: string; x: number; y: number; el: HTMLElement; mouse: boolean } | null>(null);
  const down = (e: PointerEvent<HTMLElement>, id: string) => {
    dropped.current = false;
    if (!onMove || e.button !== 0) return;
    const el = e.currentTarget;
    const { clientX: x, clientY: y, pointerId } = e;
    hand.current = { id, x, y, el, mouse: e.pointerType === 'mouse' };
    if (e.pointerType !== 'mouse') {
      clearTimeout(wait.current);
      wait.current = setTimeout(() => {
        el.setPointerCapture(pointerId);
        lift(el, id, x, y);
      }, 260);
    }
  };
  const move = (e: PointerEvent<HTMLElement>) => {
    const from = hand.current;
    if (!from) return;
    const far = Math.hypot(e.clientX - from.x, e.clientY - from.y);
    if (!now.current.lifted) {
      if (from.mouse && far > 5) {
        from.el.setPointerCapture(e.pointerId);
        lift(from.el, from.id, from.x, from.y);
      } else if (!from.mouse && far > 8) {
        clearTimeout(wait.current);
        hand.current = null;
      }
      return;
    }
    setLifted({ ...now.current.lifted, x: e.clientX, y: e.clientY });
    aim(e.clientX, e.clientY, from.id);
    // Near an edge the board moves along.
    const outer = box.current;
    const edge = outer?.getBoundingClientRect();
    if (outer && edge) outer.scrollLeft += e.clientX > edge.right - 44 ? 12 : e.clientX < edge.left + 44 ? -12 : 0;
  };
  const up = (keep: boolean) => {
    clearTimeout(wait.current);
    hand.current = null;
    if (now.current.lifted && !now.current.lifted.keys) drop(keep);
  };
  // While a card is held, a finger must not scroll the page.
  useLayoutEffect(() => {
    if (!lifted || lifted.keys) return;
    const stop = (e: TouchEvent) => e.preventDefault();
    document.addEventListener('touchmove', stop, { passive: false });
    return () => document.removeEventListener('touchmove', stop);
  }, [lifted !== null]);

  const keys = (e: KeyboardEvent<HTMLElement>, id: string) => {
    const held = now.current.lifted;
    if (!held) {
      if (e.key === ' ' && onMove) {
        const { left, top } = e.currentTarget.getBoundingClientRect();
        lift(e.currentTarget, id, left, top, true);
        setSaid(`${cardOf(id)?.card.name} is picked up. Move it with the arrow keys, Space puts it down, Escape puts it back.`);
      } else if (['ArrowDown', 'ArrowUp', 'ArrowLeft', 'ArrowRight'].includes(e.key)) {
        const lane = lanes.findIndex((one) => one.cards.some((each) => draw(each).id === id));
        const at = lanes[lane]?.cards.findIndex((one) => draw(one).id === id) ?? 0;
        const [x, y] = e.key === 'ArrowDown' ? [0, 1] : e.key === 'ArrowUp' ? [0, -1] : e.key === 'ArrowLeft' ? [-1, 0] : [1, 0];
        const to = lanes[lane + x]?.cards;
        const next = to?.[Math.min(at + y, Math.max(0, to.length - 1))];
        if (next) box.current?.querySelector<HTMLElement>(`[data-card="${CSS.escape(draw(next).id)}"]`)?.focus();
      } else return;
      e.preventDefault();
      return;
    }
    if (e.key === ' ' || e.key === 'Enter') drop(true);
    else if (e.key === 'Escape') drop(false);
    else if (e.key.startsWith('Arrow')) {
      const at = lanes.findIndex((one) => one.id === now.current.spot?.lane);
      const lane = lanes[at];
      const cards = (one: Lane<T> | undefined) => (one?.cards ?? []).map((each) => draw(each).id).filter((each) => each !== id);
      const inLane = cards(lane);
      const before = now.current.spot?.before ?? null;
      const i = before === null ? inLane.length : inLane.indexOf(before);
      if (e.key === 'ArrowDown') setSpot({ lane: lane?.id ?? '', before: inLane[i + 1] ?? null });
      if (e.key === 'ArrowUp') setSpot({ lane: lane?.id ?? '', before: inLane[Math.max(0, i - 1)] ?? null });
      if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
        const step = e.key === 'ArrowLeft' ? -1 : 1;
        let j = at + step;
        while (lanes[j]?.not !== undefined) j += step;
        const next = lanes[j];
        if (next) {
          setSpot({ lane: next.id, before: cards(next)[i] ?? null });
          setSaid(next.name);
        }
      }
    } else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const flying = lifted && !lifted.keys ? cardOf(lifted.id) : null;
  return (
    <div className="nb-board" role="group" aria-label={label} ref={box} data-lifting={lifted ? '' : undefined}>
      {lanes.map((lane) => {
        const gap = (before: string | null) => lifted && spot?.lane === lane.id && spot.before === before && <div key="gap" className="nb-board-gap" style={{ height: lifted.height }} />;
        return (
          <section key={lane.id} className="nb-lane" aria-label={lane.name} data-lane={lane.id} data-not={lane.not}>
            <header>
              {lane.tint && <i style={{ background: `var(--tint-${lane.tint})` }} aria-hidden />}
              <h2>{lane.name}</h2>
              <small>{lifted && lane.not ? lane.not : lane.cards.length}</small>
              {onAdd && !lane.not && <button type="button" className="nb-act" data-kind="icon" aria-label={`Add to ${lane.name}`} onClick={() => onAdd(lane.id)}><Plus size={16} /></button>}
            </header>
            <div className="nb-lane-cards">
              {lane.cards.map((one) => {
                const card = draw(one);
                return [
                  gap(card.id),
                  <CardView
                    key={card.id} card={card} on={one} acts={acts} lifted={lifted?.id === card.id}
                    onPress={() => (dropped.current ? undefined : onOpen(one))}
                    onPointerDown={(e) => down(e, card.id)} onPointerMove={move} onPointerUp={() => up(true)} onPointerCancel={() => up(false)}
                    onKeys={(e) => keys(e, card.id)}
                  />,
                ];
              })}
              {gap(null)}
            </div>
          </section>
        );
      })}
      {flying && lifted && (
        <div className="nb-card nb-card-flying" style={{ width: lifted.width, left: lifted.x - lifted.dx, top: lifted.y - lifted.dy, rotate: isCalm() ? undefined : '1.4deg' }} aria-hidden><Inner card={flying.card} /></div>
      )}
      <p className="nb-hidden" role="status">{said}</p>
    </div>
  );
}

function CardView<T>({ card, on, acts, lifted, onPress, onKeys, onPointerDown, onPointerMove, onPointerUp, onPointerCancel }: {
  card: Card;
  on: T;
  acts: Acts<T>;
  lifted: boolean;
  onPress: () => void;
  onKeys: (e: KeyboardEvent<HTMLElement>) => void;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void;
  onPointerMove: (e: PointerEvent<HTMLElement>) => void;
  onPointerUp: () => void;
  onPointerCancel: () => void;
}) {
  // A finger that holds a card lifts it, so its menu is behind the right
  // button and the menu key.
  const { on: menu } = useMenuOn(readyAll(acts, on).length > 0 ? (at) => openMenu({ at, about: card.name, acts, on }) : undefined);
  return (
    <div
      className="nb-card"
      role="button"
      tabIndex={0}
      aria-label={card.name}
      data-card={card.id}
      data-lifted={lifted || undefined}
      onContextMenu={menu.onContextMenu}
      onKeyDown={(e) => {
        menu.onKeyDown(e);
        if (e.defaultPrevented) return;
        onKeys(e);
        if (!e.defaultPrevented && e.key === 'Enter') onPress();
      }}
      onPointerDown={onPointerDown}
      onPointerMove={onPointerMove}
      onPointerUp={onPointerUp}
      onPointerCancel={onPointerCancel}
      onClick={onPress}
    >
      <Inner card={card} />
    </div>
  );
}

function Inner({ card }: { card: Card }) {
  return (
    <>
      {card.cover && <span className="nb-card-cover">{typeof card.cover === 'string' ? <img src={card.cover} alt="" draggable={false} /> : card.cover}</span>}
      <b>{card.name}</b>
      {card.live ? <Status live={card.live} /> : card.note && <small>{card.note}</small>}
      {((card.tags?.length ?? 0) > 0 || (card.who?.length ?? 0) > 0) && (
        <span className="nb-card-end">
          <span>{card.tags?.map((one) => <Tag key={one.name} tint={one.tint}>{one.name}</Tag>)}</span>
          {card.who && card.who.length > 0 && <Faces who={card.who} size="small" />}
        </span>
      )}
    </>
  );
}
