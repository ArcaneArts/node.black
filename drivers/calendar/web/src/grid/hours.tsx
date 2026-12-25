// Days beside each other with the hours down the side, scrolling without an end
// both ways. Only what is in sight is drawn.

import { ChevronDown, ChevronUp } from 'lucide-react';
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { DAY, type DayNumber, HOUR, partsOf, toDate, weekday, type ZoneClock } from '../days.ts';
import { daysOf, isLong, type Placed } from '../events.ts';
import { type Bar, layBars, layDay } from '../layout.ts';
import { Event, type Look, timeOf } from './block.tsx';
import { type Held, nudge, type Spot, type Times, useDrag } from './drag.ts';
import './grid.css';

/** Ten years to either side. */
const REACH = 3650;
const LINE = 24;
const HEAD = 52;
/** How many lines of whole days are in sight before somebody asks for more. */
const FEW = 3;
const NAMES = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

export interface GridProps {
  events: readonly Placed[];
  /** The day at the left, or the week at the top. */
  day: DayNumber;
  /** What the clock says now, for whoever looks. */
  now: number;
  hour12: boolean;
  chosen: string | null;
  makes: boolean;
  /** Somebody scrolled to another day. */
  onDay: (day: DayNumber) => void;
  onOpen: (one: Placed, box: DOMRect) => void;
  onMake: (times: Times, box: DOMRect | null) => void;
  onMove: (one: Placed, times: Times) => void;
  onMenu: (one: Placed, at: { x: number; y: number }) => void;
  /** Pressed the name of a day. */
  onGo: (day: DayNumber) => void;
}

/** Something that is held, as if it were there already. */
export const ghost = (held: Held): Placed => ({
  ...(held.one ?? { uid: 'new', title: 'New event', tint: 'blue', light: false, moves: false, calendar: { name: '' } as Placed['calendar'], seen: { id: '', title: '', start: 0, end: 0, busy: true } }),
  from: held.from, to: held.to, days: held.days,
});

// inside a canvas: days beside each other with their hours
export function Hours({ events, day, count, now, hour12, chosen, makes, zones, onDay, onOpen, onMake, onMove, onMenu, onGo }: GridProps & {
  count: number;
  /** The clocks down the side. The first is the one events are placed by. */
  zones: readonly ZoneClock[];
}) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const [hour, setHour] = useState(48);
  const [all, setAll] = useState(false);
  const base = useRef(day - REACH).current;
  const side = 52 * zones.length;
  const wide = Math.max(40, (size.width - side) / count);
  /** The first day that is in sight, at least in part. */
  const [first, setFirst] = useState(day);
  const quiet = useRef<ReturnType<typeof setTimeout>>(undefined);
  const wanted = useRef(day);
  /** It scrolls by itself, and is not there yet. */
  const going = useRef(false);
  const byHand = () => {
    going.current = false;
  };

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setSize({ width: el.clientWidth, height: el.clientHeight });
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);

  // Where it opens: at the day, with the morning or the hour before now in sight.
  const opened = useRef(false);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || size.width === 0) return;
    el.scrollLeft = (wanted.current - base) * wide;
    if (!opened.current) {
      const today = Math.floor(now / DAY);
      const at = today >= day && today < day + count ? Math.max(0, (now % DAY) / HOUR - 1.5) : 7.5;
      el.scrollTop = at * hour;
      opened.current = true;
    }
    // Only when the size of a day changes.
    // eslint-disable-next-line
  }, [wide, size.width === 0]);

  // Asked to go somewhere else.
  useEffect(() => {
    const el = box.current;
    if (!el || wanted.current === day || size.width === 0) return;
    const near = Math.abs(day - wanted.current) <= count * 2;
    wanted.current = day;
    going.current = true;
    clearTimeout(quiet.current);
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollTo({ left: (day - base) * wide, behavior: near && !calm ? 'smooth' : 'instant' });
  }, [day, wide, count, base, size.width]);

  const onScroll = useCallback(() => {
    const el = box.current;
    if (!el || wide === 0) return;
    const at = el.scrollLeft / wide + base;
    setFirst(Math.floor(at + 0.001));
    clearTimeout(quiet.current);
    quiet.current = setTimeout(() => {
      if (el.dataset.holds) return;
      if (going.current) {
        // A busy computer stopped halfway. Where that is was nobody's choice.
        going.current = false;
        const left = (wanted.current - base) * wide;
        if (Math.abs(el.scrollLeft - left) > 1) el.scrollTo({ left, behavior: 'instant' });
        return;
      }
      const nearest = Math.round(el.scrollLeft / wide) + base;
      const off = Math.abs(el.scrollLeft - (nearest - base) * wide);
      if (off > 1) el.scrollTo({ left: (nearest - base) * wide, behavior: 'smooth' });
      if (nearest !== wanted.current) {
        wanted.current = nearest;
        onDay(nearest);
      }
    }, 140);
  }, [wide, base, onDay]);
  useEffect(() => () => clearTimeout(quiet.current), []);

  const { short, long, find } = useMemo(() => {
    const byDay = new Map<DayNumber, Placed[]>();
    const over: Placed[] = [];
    for (const one of events) {
      if (isLong(one)) {
        over.push(one);
        continue;
      }
      const [from, to] = daysOf(one);
      for (let at = from; at <= to; at += 1) {
        const there = byDay.get(at);
        if (there) there.push(one);
        else byDay.set(at, [one]);
      }
    }
    const names = new Map(events.map((one) => [one.uid, one]));
    return { short: byDay, long: over, find: (uid: string) => names.get(uid) };
  }, [events]);

  // Bars are laid out over two months at a time, so they keep their line while
  // somebody scrolls.
  const chunk = Math.floor((first - base) / 28) * 28 + base - 28;
  const bars = useMemo(() => layBars(long, chunk, 28 * 4), [long, chunk]);
  const inSight = bars.filter((bar) => bar.from + chunk < first + count + 1 && bar.from + bar.long + chunk > first);
  // The day that is only half in sight does not make room for itself yet.
  const deep = inSight.filter((bar) => bar.from + chunk < first + count).reduce((most, bar) => Math.max(most, bar.row + 1), 0);
  const lines = all ? deep : Math.min(deep, FEW);
  const top = HEAD + Math.max(1, lines) * LINE + 6;

  const spot = useCallback((x: number, y: number): Spot => {
    const el = box.current;
    if (!el) return { day, minute: null };
    const rect = el.getBoundingClientRect();
    const at = Math.floor((el.scrollLeft + x - rect.left - side) / wide) + base;
    const down = y - rect.top;
    if (down < top) return { day: at, minute: null };
    return { day: at, minute: Math.min(1439, Math.max(0, ((el.scrollTop + down - top) / hour) * 60)) };
  }, [day, side, wide, base, top, hour]);

  const { held } = useDrag({
    box, spot, find, makes,
    onDone: (done, rect) => (done.one ? onMove(done.one, done) : onMake(done, rect)),
    onTap: (one, at, rect) => {
      if (one) return onOpen(one, rect);
      // A press on nothing closes what is open, and does no more.
      if (chosen !== null || !makes) return onOpen(null as never, rect);
      void at;
    },
    onMenu,
  });
  const moving = useMemo(() => (held ? ghost(held) : null), [held]);
  const movingLong = moving !== null && isLong(moving);

  // Enter on something that has the focus. A pointer has done its work already.
  const onPress = (event: React.MouseEvent) => {
    const block = event.detail === 0 ? (event.target as HTMLElement).closest<HTMLElement>('[data-uid]') : null;
    const one = block && find(block.dataset.uid ?? '');
    if (one) onOpen(one, block.getBoundingClientRect());
  };
  const onKeyDown = (event: React.KeyboardEvent) => {
    const uid = (event.target as HTMLElement).closest<HTMLElement>('[data-uid]')?.dataset.uid;
    const one = uid === undefined ? undefined : find(uid);
    const times = one && nudge(event, one);
    if (!one || !times) return;
    event.preventDefault();
    onMove(one, times);
  };

  // Larger and smaller hours, the way a trackpad zooms.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey) return;
      event.preventDefault();
      setHour((was) => {
        const next = Math.min(140, Math.max(30, was * Math.exp(-event.deltaY / 200)));
        const under = event.clientY - el.getBoundingClientRect().top - top;
        el.scrollTop = ((el.scrollTop + under) / was) * next - under;
        return next;
      });
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [top]);

  const today = Math.floor(now / DAY);
  const shown = Array.from({ length: count + 2 }, (_, i) => first + i);
  const lookOf = (one: Placed): Look => ({ chosen: chosen === one.uid, left: moving?.uid === one.uid, held: false, hour12 });
  const draw = (bar: Bar, look: Look) => (
    <Event
      key={look.held ? 'held' : bar.one.uid} one={bar.one} bar before={bar.before} after={bar.after} look={look}
      style={{ left: (bar.from + chunk - base) * wide + 1, width: bar.long * wide - 5, top: HEAD + bar.row * LINE, height: LINE - 2 }}
    />
  );
  const heldBar = moving && movingLong ? layBars([moving], chunk, 28 * 4)[0] : undefined;
  return (
    <div ref={box} className="cal-hours" onScroll={onScroll} onWheel={byHand} onPointerDown={byHand} onTouchStart={byHand} onKeyDown={onKeyDown} onClick={onPress} style={{ '--side': `${side}px`, '--hour': `${hour}px` } as React.CSSProperties}>
      <div className="cal-wide" style={{ width: side + REACH * 2 * wide, height: top + hour * 24 }}>
        <div className="cal-head" style={{ height: top }}>
          <div className="cal-corner" data-still>
            {zones.length > 1 && zones.map((zone) => <small key={zone.name}>{zone.name.split('/').pop()?.replaceAll('_', ' ')}</small>)}
            {deep > FEW && (
              <button type="button" aria-expanded={all} aria-label={all ? 'Show less' : `Show ${deep - FEW} more`} onClick={() => setAll((was) => !was)}>
                {all ? <ChevronUp size={14} /> : <ChevronDown size={14} />}
              </button>
            )}
          </div>
          <div className="cal-over">
            {shown.map((at) => (
              <button key={at} type="button" data-still className="cal-day-name" data-today={at === today || undefined} data-past={at < today || undefined} style={{ left: (at - base) * wide, width: wide }} onClick={() => onGo(at)} aria-label={new Date(at * DAY).toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' })}>
                <span>{NAMES[weekday(at)]}</span><b>{partsOf(at).day}</b>
              </button>
            ))}
            {inSight.filter((bar) => bar.row < lines).map((bar) => draw(bar, lookOf(bar.one)))}
            {!all && deep > FEW && shown.map((at) => {
              const more = inSight.filter((bar) => bar.row >= lines && bar.from + chunk <= at && at < bar.from + chunk + bar.long).length;
              return more > 0 && <button key={`more${at}`} type="button" data-still className="cal-more" style={{ left: (at - base) * wide, width: wide, top: HEAD + (lines - 1) * LINE + LINE }} onClick={() => setAll(true)}>{more} more</button>;
            })}
            {heldBar && draw(heldBar, { chosen: true, left: false, held: true, hour12 })}
          </div>
        </div>
        <Side zones={zones} day={first} hour={hour} top={top} hour12={hour12} now={now} width={side} />
        {shown.map((at) => (
          <Column
            key={at} day={at} left={side + (at - base) * wide} width={wide} top={top} hour={hour} events={short.get(at)} hour12={hour12}
            chosen={chosen} now={at === today ? now : null}
            held={moving && !movingLong && at >= Math.floor(moving.from / DAY) && at * DAY < moving.to ? moving : null}
            left_={moving?.uid ?? null}
          />
        ))}
      </div>
    </div>
  );
}

/** The hours, for one clock or for two. */
// inside a canvas: the hours down the side
const Side = memo(function Side({ zones, day, hour, top, hour12, now, width }: { zones: readonly ZoneClock[]; day: DayNumber; hour: number; top: number; hour12: boolean; now: number; width: number }) {
  const [own] = zones;
  const name = (zone: ZoneClock, at: number): string => {
    if (zone === own || !own) return timeOf(at * HOUR, hour12);
    const there = zone.toClock(own.toMoment(day * DAY + at * HOUR));
    return timeOf(((there % DAY) + DAY) % DAY, hour12);
  };
  const near = (at: number) => Math.abs((now % DAY) / HOUR - at) < 0.3;
  return (
    <div className="cal-side" style={{ top, width, height: hour * 24 }} aria-hidden>
      {Array.from({ length: 23 }, (_, i) => i + 1).map((at) => (
        <div key={at} style={{ top: at * hour }} data-near={near(at) || undefined}>{zones.map((zone) => <small key={zone.name}>{name(zone, at)}</small>)}</div>
      ))}
    </div>
  );
});

const NONE: readonly Placed[] = [];

/** One day. It is drawn again only if something in it changes. */
// inside a canvas: one day and what stands in it
const Column = memo(function Column({ day, left, width, top, hour, events = NONE, hour12, chosen, now, held, left_ }: {
  day: DayNumber;
  left: number;
  width: number;
  top: number;
  hour: number;
  events?: readonly Placed[] | undefined;
  hour12: boolean;
  chosen: string | null;
  now: number | null;
  held: Placed | null;
  left_: string | null;
}) {
  const blocks = useMemo(() => layDay(events, day), [events, day]);
  const at = (minutes: number) => (minutes / 60) * hour;
  const ghosted = held && layDay([held], day)[0];
  return (
    <div className="cal-column" role="group" aria-label={toDate(day)} data-weekend={weekday(day) >= 5 || undefined} style={{ left, width, top, height: hour * 24 }}>
      {blocks.map((block) => (
        <Event
          key={block.one.uid} one={block.one} long={block.bottom - block.top} thin={block.width * width < 64} before={block.before} after={block.after}
          style={{ top: at(block.top) + 1, height: at(block.bottom - block.top) - 2, left: `calc(${block.left * 100}% + 1px)`, width: `calc(${block.width * 100}% - 4px)` }}
          look={{ chosen: chosen === block.one.uid, left: left_ === block.one.uid, held: false, hour12 }}
        />
      ))}
      {ghosted && (
        <Event
          one={ghosted.one} long={ghosted.bottom - ghosted.top} before={ghosted.before} after={ghosted.after}
          style={{ top: at(ghosted.top) + 1, height: at(ghosted.bottom - ghosted.top) - 2, left: 1, width: 'calc(100% - 4px)' }}
          look={{ chosen: true, left: false, held: true, hour12 }}
        />
      )}
      {now !== null && <hr style={{ top: at((now % DAY) / 60_000) }} aria-hidden />}
    </div>
  );
});
