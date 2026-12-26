// The days on a phone: one week that a finger pushes along, and that folds out
// into its month.

import { type Shade, type Tint, tintColor } from '@node-black/ui';
import { type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { DAY, type DayNumber, partsOf, weekOf } from '../days.ts';
import './grid.css';

/** Half a year to either side. Picking a day in the month goes further. */
const REACH = 26;
const NAMES = ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

// inside a canvas: a week that folds out into its month
export function Strip({ day, today, marks, onPick, month }: {
  day: DayNumber;
  today: DayNumber;
  marks: ReadonlyMap<DayNumber, readonly (Tint | Shade)[]>;
  onPick: (day: DayNumber) => void;
  /** The whole month. It gets what folds it in again. */
  month: (shut: () => void) => ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const row = useRef<HTMLDivElement>(null);
  const [base, setBase] = useState(() => weekOf(day) - REACH * 7);
  const week = weekOf(day);
  const quiet = useRef<ReturnType<typeof setTimeout>>(undefined);
  const settled = useRef<DayNumber | null>(null);

  useEffect(() => {
    if (week < base || week > base + REACH * 14) setBase(week - REACH * 7);
  }, [week, base]);
  useLayoutEffect(() => {
    const el = row.current;
    if (!el || settled.current === week) return;
    el.scrollTo({ left: ((week - base) / 7) * el.clientWidth, behavior: settled.current === null ? 'instant' : 'smooth' });
    settled.current = week;
  }, [week, base, open]);
  useEffect(() => () => clearTimeout(quiet.current), []);

  return (
    <>
      {open ? month(() => setOpen(false)) : (
        <div
          ref={row} className="cal-strip"
          onScroll={() => {
            clearTimeout(quiet.current);
            quiet.current = setTimeout(() => {
              const el = row.current;
              if (!el || el.clientWidth === 0) return;
              const there = base + Math.round(el.scrollLeft / el.clientWidth) * 7;
              if (there === week) return;
              // The same weekday, a week further.
              settled.current = there;
              onPick(day + there - week);
            }, 120);
          }}
        >
          {Array.from({ length: REACH * 2 + 1 }, (_, i) => base + i * 7).map((monday) => (
            <div key={monday}>
              {Array.from({ length: 7 }, (_, i) => monday + i).map((one, i) => (
                <button
                  key={one} type="button" data-today={one === today || undefined} data-chosen={one === day || undefined} aria-current={one === day ? 'date' : undefined}
                  aria-label={new Date(one * DAY).toLocaleDateString('en-GB', { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' })}
                  tabIndex={monday === week ? 0 : -1} onClick={() => onPick(one)}
                >
                  <small>{NAMES[i]}</small><b>{partsOf(one).day}</b>
                  <i>{marks.get(one)?.slice(0, 3).map((tint) => <u key={tintColor(tint)} style={{ background: tintColor(tint) }} />)}</i>
                </button>
              ))}
            </div>
          ))}
        </div>
      )}
      <button
        type="button" className="cal-handle" aria-expanded={open} aria-label={open ? 'Show one week' : 'Show the month'}
        onClick={() => { settled.current = null; setOpen((was) => !was); }}
      ><i /></button>
    </>
  );
}
