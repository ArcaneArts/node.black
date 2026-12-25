// Weeks under each other, scrolling without an end. Only what is in sight is
// drawn.

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { DAY, type DayNumber, MINUTE, partsOf, weekday, weekNumber, weekOf } from '../days.ts';
import { daysOf, type Placed } from '../events.ts';
import { fitBars, layBars } from '../layout.ts';
import { Event, type Look } from './block.tsx';
import { nudge, type Spot, useDrag } from './drag.ts';
import { ghost, type GridProps } from './hours.tsx';
import './grid.css';

/** Ten years to either side. */
const REACH = 520;
/** From the first day in sight to one in the month that most of it is. */
export const MIDDLE = 17;
const LINE = 22;
const TOP = 32;
/** How many weeks are in sight. */
const weeks = 6;
const NAMES = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];
const MONTHS = ['January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'];

// inside a canvas: weeks that scroll without an end
export function Weeks({ events, day, now, hour12, chosen, makes, starts = 0, onDay, onOpen, onMake, onMove, onMenu, onGo }: GridProps & {
  /** The weekday a week starts on, 0 for Monday. */
  starts?: number;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: 0, height: 0 });
  const base = useRef(weekOf(day, starts) - REACH * 7).current;
  const high = Math.max(56, Math.floor((size.height - 34) / weeks));
  const wide = size.width / 7;
  const [first, setFirst] = useState(weekOf(day, starts));
  const wanted = useRef(weekOf(day, starts));
  /** It scrolls by itself, and is not there yet. */
  const going = useRef(false);
  const byHand = () => {
    going.current = false;
  };
  const quiet = useRef<ReturnType<typeof setTimeout>>(undefined);

  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const measure = () => setSize({ width: el.clientWidth, height: el.clientHeight });
    measure();
    const watch = new ResizeObserver(measure);
    watch.observe(el);
    return () => watch.disconnect();
  }, []);
  useLayoutEffect(() => {
    if (box.current && size.height > 0) box.current.scrollTop = ((wanted.current - base) / 7) * high;
  }, [high, size.height === 0]);
  useEffect(() => {
    const el = box.current;
    const week = weekOf(day, starts);
    if (!el || week === wanted.current || size.height === 0) return;
    const near = Math.abs(week - wanted.current) <= 7 * 12;
    wanted.current = week;
    going.current = true;
    clearTimeout(quiet.current);
    const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
    el.scrollTo({ top: ((week - base) / 7) * high, behavior: near && !calm ? 'smooth' : 'instant' });
  }, [day, starts, high, base, size.height]);

  const onScroll = useCallback(() => {
    const el = box.current;
    if (!el) return;
    setFirst(Math.floor(el.scrollTop / high + 0.001) * 7 + base);
    clearTimeout(quiet.current);
    quiet.current = setTimeout(() => {
      if (el.dataset.holds) return;
      if (going.current) {
        // A busy computer stopped halfway. Where that is was nobody's choice.
        going.current = false;
        const top = ((wanted.current - base) / 7) * high;
        if (Math.abs(el.scrollTop - top) > 1) el.scrollTo({ top, behavior: 'instant' });
        return;
      }
      const nearest = Math.round(el.scrollTop / high) * 7 + base;
      const off = Math.abs(el.scrollTop - ((nearest - base) / 7) * high);
      if (off > 1) el.scrollTo({ top: ((nearest - base) / 7) * high, behavior: 'smooth' });
      if (nearest !== wanted.current) {
        wanted.current = nearest;
        onDay(nearest);
      }
    }, 140);
  }, [high, base, onDay]);
  useEffect(() => () => clearTimeout(quiet.current), []);

  const { byWeek, find } = useMemo(() => {
    const all = new Map<DayNumber, Placed[]>();
    for (const one of events) {
      const [from, to] = daysOf(one);
      for (let week = weekOf(from, starts); week <= to; week += 7) {
        const there = all.get(week);
        if (there) there.push(one);
        else all.set(week, [one]);
      }
    }
    const names = new Map(events.map((one) => [one.uid, one]));
    return { byWeek: all, find: (uid: string) => names.get(uid) };
  }, [events, starts]);

  const spot = useCallback((x: number, y: number): Spot => {
    const el = box.current;
    if (!el) return { day, minute: null };
    const rect = el.getBoundingClientRect();
    const week = Math.floor((el.scrollTop + y - rect.top - 34) / high);
    const column = Math.min(6, Math.max(0, Math.floor((x - rect.left) / wide)));
    return { day: base + week * 7 + column, minute: null };
  }, [day, base, high, wide]);

  const { held } = useDrag({
    box, spot, find, makes,
    onDone: (done, rect) => {
      const { one } = done;
      if (!one) return onMake(done, rect);
      // Only the day changes here, never the time.
      onMove(one, { from: done.from, to: done.to, days: one.days });
    },
    onTap: (one, at, rect) => {
      if (one) return onOpen(one, rect);
      if (chosen !== null || !makes) return onOpen(null as never, rect);
      void at;
    },
    onMenu,
  });
  const moving = useMemo(() => (held ? { ...ghost(held), days: held.one ? held.one.days : held.days } : null), [held]);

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

  const main = partsOf(first + MIDDLE).month;
  const today = Math.floor(now / DAY);
  const lines = Math.max(1, Math.floor((high - TOP - 2) / LINE));
  const names = Array.from({ length: 7 }, (_, i) => NAMES[(i + starts) % 7]);
  return (
    <div ref={box} className="cal-month" onScroll={onScroll} onWheel={byHand} onPointerDown={byHand} onTouchStart={byHand} onKeyDown={onKeyDown} onClick={onPress}>
      <div className="cal-names" aria-hidden>{names.map((name) => <span key={name}>{name}</span>)}</div>
      <div style={{ position: 'relative', height: REACH * 2 * high }}>
        {size.height > 0 && Array.from({ length: weeks + 2 }, (_, i) => first + i * 7).map((week) => (
          <Week
            key={week} week={week} top={((week - base) / 7) * high} height={high} width={wide} lines={lines} events={byWeek.get(week)}
            today={today} main={main} chosen={chosen} hour12={hour12} onGo={onGo}
            held={moving && daysOf(moving)[0] < week + 7 && daysOf(moving)[1] >= week ? moving : null} left={moving?.uid ?? null}
          />
        ))}
      </div>
    </div>
  );
}

const NONE: readonly Placed[] = [];

// inside a canvas: one week of a month
function Week({ week, top, height, width, lines, events = NONE, today, main, chosen, hour12, held, left, onGo }: {
  week: DayNumber;
  top: number;
  height: number;
  width: number;
  lines: number;
  events?: readonly Placed[] | undefined;
  today: DayNumber;
  main: number;
  chosen: string | null;
  hour12: boolean;
  held: Placed | null;
  left: string | null;
  onGo: (day: DayNumber) => void;
}) {
  const { shown, more } = useMemo(() => fitBars(layBars(events, week, 7), 7, lines), [events, week, lines]);
  const over = held && layBars([held], week, 7)[0];
  const look = (one: Placed): Look => ({ chosen: chosen === one.uid, left: left === one.uid, held: false, hour12 });
  return (
    <div className="cal-week" role="group" aria-label={`Week ${weekNumber(week)}`} style={{ top, height }}>
      {Array.from({ length: 7 }, (_, i) => week + i).map((day, i) => {
        const { day: date, month } = partsOf(day);
        return (
          <div
            key={day} className="cal-cell" data-weekend={weekday(day) >= 5 || undefined} data-today={day === today || undefined} data-other={month !== main || undefined}
            data-over={over && over.from <= i && i < over.from + over.long || undefined} style={{ left: i * width, width }}
          >
            <button type="button" data-still className="cal-date" onClick={() => onGo(day)} aria-label={`${date} ${MONTHS[month - 1]}`}>{date === 1 ? `1 ${MONTHS[month - 1]?.slice(0, 3)}` : date}</button>
            {i === 6 && <span className="cal-week-number" aria-hidden>{weekNumber(week)}</span>}
            {more[i]! > 0 && <button type="button" data-still className="cal-more" style={{ top: TOP + (lines - 1) * LINE, left: 2, right: 2 }} onClick={() => onGo(day)} aria-label={`${more[i]} more on ${date} ${MONTHS[month - 1]}`}>{width > 80 ? `${more[i]} more` : `+${more[i]}`}</button>}
          </div>
        );
      })}
      {shown.map((bar) => (
        <Event
          key={bar.one.uid} one={bar.one} bar small before={bar.before} after={bar.after} look={look(bar.one)}
          style={{ left: bar.from * width + 3, width: bar.long * width - 7, top: TOP + bar.row * LINE, height: LINE - 2 }}
        />
      ))}
      {over && (
        <Event
          one={over.one} bar small before={over.before} after={over.after} look={{ chosen: true, left: false, held: true, hour12 }}
          style={{ left: over.from * width + 3, width: over.long * width - 7, top: TOP, height: LINE - 2 }}
        />
      )}
    </div>
  );
}

/** How full a day is, from 0 to 1: an hour is little, and eight are a lot. */
export function fullness(events: readonly Placed[]): Map<DayNumber, number> {
  const minutes = new Map<DayNumber, number>();
  for (const one of events) {
    if (one.light || one.seen.status === 'cancelled' || one.seen.answer === 'no') continue;
    const [from, to] = daysOf(one);
    for (let day = from; day <= Math.min(to, from + 400); day += 1) {
      const long = one.days ? 120 : (Math.min(one.to, (day + 1) * DAY) - Math.max(one.from, day * DAY)) / MINUTE;
      minutes.set(day, (minutes.get(day) ?? 0) + Math.max(30, long));
    }
  }
  return new Map([...minutes].map(([day, all]) => [day, Math.min(1, all / 480)]));
}

/** Twelve months, with how full each day is. */
// inside a canvas: how full each day of a year is
export function Year({ events, day: from, now, starts = 0, onGo, onMonth }: { events: readonly Placed[]; /** The day somebody came from. Its month is in sight. */ day: DayNumber; now: number; starts?: number; onGo: (day: DayNumber) => void; onMonth: (day: DayNumber) => void }) {
  const full = useMemo(() => fullness(events), [events]);
  const { year, month } = partsOf(from);
  const box = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => box.current?.children[month - 1]?.scrollIntoView({ block: 'nearest' }), [year, month]);
  const today = Math.floor(now / DAY);
  return (
    <div ref={box} className="cal-year">
      {MONTHS.map((name, i) => {
        const first = Date.UTC(year, i, 1) / DAY;
        const long = Date.UTC(year, i + 1, 1) / DAY - first;
        const empty = (weekday(first) - starts + 7) % 7;
        return (
          <section key={name} className="cal-small" aria-label={`${name} ${year}`}>
            <h3><button type="button" onClick={() => onMonth(first)}>{name}</button></h3>
            <div role="grid">
              {NAMES.map((_, day) => <span key={day} aria-hidden>{NAMES[(day + starts) % 7]?.slice(0, 1)}</span>)}
              {Array.from({ length: empty }, (_, day) => <span key={`e${day}`} aria-hidden />)}
              {Array.from({ length: long }, (_, day) => first + day).map((day) => (
                <button
                  key={day} type="button" role="gridcell" data-today={day === today || undefined} onClick={() => onGo(day)}
                  aria-label={`${partsOf(day).day} ${name}${full.has(day) ? ', has events' : ''}`} style={{ '--full': (full.get(day) ?? 0) * 0.28 } as React.CSSProperties}
                >{partsOf(day).day}</button>
              ))}
            </div>
          </section>
        );
      })}
    </div>
  );
}
