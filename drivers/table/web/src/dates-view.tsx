// A view by date: as a month, and as a line of days with a bar for each row.
// Both ask only for the rows in the days on the screen.

import { type Entry, useAsk } from '@node-black/client';
import { Act, Canvas, Dialog, Loading, Nothing, show, useWords } from '@node-black/ui';
import { ChevronLeft, ChevronRight, Plus } from 'lucide-react';
import { type PointerEvent, useEffect, useMemo, useRef, useState } from 'react';
import { smallOf } from './card.ts';
import { setCells, type Table } from './change.ts';
import { between, dateOf, monthOf, movable, movedBy, onDays, plus, pulled, type Span, spanOf, touching, turned } from './days.ts';
import type { Column, Field, Looked, Value, View } from './model.ts';
import { QuickAdd } from './quick-add.tsx';
import type { Steps } from './undo.ts';
import './table.css';

export interface DatesProps {
  label: string;
  table: Table;
  fields: readonly Field[];
  columns: readonly Column[];
  view: View | undefined;
  search: string;
  steps: Steps;
  people: readonly { id: string; name: string }[];
  now: number;
  may: boolean;
  phone: boolean;
  onOpen: (id: string) => void;
  onAdd: (values: Record<string, Value>) => void;
}
const NONE: readonly Span[] = [];

/** The rows that touch these days. What was there stays until the next is. */
function useSpans({ table, view, search }: DatesProps, field: Field | undefined, from: string, to: string): { spans: readonly Span[]; loading: boolean; more: boolean } {
  const words = useWords();
  const { data, loading } = useAsk('call', field ? { ref: table.ref as Entry['ref'], action: 'look', input: { ...(view && { view: view.id }), ...(search && { search }), filter: touching(field, from, to), limit: 1000 } } : null);
  const looked = data?.reply as Looked | undefined;
  const last = useRef<readonly Span[]>(NONE);
  const spans = useMemo(() => (looked && field ? (looked.rows ?? []).flatMap((row) => spanOf(row, field, words) ?? []) : undefined), [looked, field, words]);
  if (spans) last.current = spans;
  return { spans: spans ?? last.current, loading: loading && !spans, more: (looked?.count ?? 0) > 1000 };
}

/** Follows a pointer from a row, and says how far it went. A click stays one. */
function useDrag(onDrop: (id: string, what: What, by: number) => void) {
  const [held, setHeld] = useState<{ id: string; what: What; by: number } | null>(null);
  const moved = useRef(false);
  const start = (e: PointerEvent, id: string, what: What, days: (at: { clientX: number; clientY: number }) => number) => {
    if (e.button !== 0 || e.pointerType !== 'mouse') return;
    e.preventDefault();
    e.stopPropagation();
    moved.current = false;
    let by = 0;
    const move = (to: globalThis.PointerEvent) => {
      if (!moved.current && Math.hypot(to.clientX - e.clientX, to.clientY - e.clientY) < 5) return;
      moved.current = true;
      by = days(to);
      setHeld({ id, what, by });
    };
    const stop = (keep: boolean) => () => { removeEventListener('pointermove', move); removeEventListener('pointerup', drop); removeEventListener('pointercancel', cancel); removeEventListener('keydown', escape); setHeld(null); if (keep && by !== 0) onDrop(id, what, by); };
    const [drop, cancel] = [stop(true), stop(false)];
    const escape = (key: KeyboardEvent) => { if (key.key === 'Escape') { by = 0; cancel(); } };
    addEventListener('pointermove', move);
    addEventListener('pointerup', drop);
    addEventListener('pointercancel', cancel);
    addEventListener('keydown', escape);
  };
  return { held, start, wasDrag: () => moved.current };
}
type What = 'all' | 'start' | 'end';

function useMoves({ table, steps }: DatesProps, field: Field | undefined, spans: readonly Span[]) {
  return (id: string, what: What, by: number) => {
    const row = spans.find((one) => one.row.id === id)?.row;
    if (!row || !field || by === 0) return;
    steps.do(() => setCells(table, [{ row: id, field, value: what === 'all' ? movedBy(row, field, by) : pulled(row, field, what, by) }]));
  };
}

/** Asks for a row on a day, unless the line says another one. */
const addOn = ({ fields, people, now, onAdd }: DatesProps, field: Field, day: string, title: string) => show((close) => (
  <Dialog title={title} onClose={close}>
    <QuickAdd starts fields={fields} people={people} now={now} onAdd={(values) => onAdd({ [field.id]: field.time ? new Date(`${day}T09:00`).getTime() : day, ...values })} onLeave={close} />
  </Dialog>
));

const NoDate = () => <Nothing title="Nothing to go by">This table has no column with a date. Add one, and its rows show up here.</Nothing>;

export function CalendarView(props: DatesProps) {
  const { label, fields, columns, view, now, may, phone, onOpen } = props;
  const words = useWords();
  const field = dateOf(fields, view?.fields.date);
  const today = words.date(now);
  const [first, setFirst] = useState(() => monthOf(today).first);
  const { days } = useMemo(() => monthOf(first), [first]);
  const { spans, loading } = useSpans(props, field, days[0]!, days.at(-1)!);
  const on = useMemo(() => onDays(spans, days), [spans, days]);
  const moves = useMoves(props, field, spans);
  const { held, start, wasDrag } = useDrag(moves);
  const box = useRef<HTMLDivElement>(null);
  if (!field) return <NoDate />;
  const most = phone ? 3 : 4;
  const dayUnder = ({ clientX, clientY }: { clientX: number; clientY: number }) => document.elementsFromPoint(clientX, clientY).find((one): one is HTMLElement => one instanceof HTMLElement && one.dataset.day !== undefined)?.dataset.day;
  const name = words.day(words.fromDate(first) ?? now).split(' ').slice(1).join(' ');
  return (
    <Canvas reason="A month where rows stand on their days and are dragged to others" label={label} tall>
      <div className="tb-month" ref={box}>
        <header>
          <h2 aria-live="polite">{`${name}${/\d/.test(name) ? '' : ` ${first.slice(0, 4)}`}`}</h2>
          {loading && <small>…</small>}
          <Act quiet do={{ label: 'The month before', icon: ChevronLeft, does: () => setFirst(turned(first, -1)) }} />
          <Act do={{ label: 'Today', does: () => setFirst(monthOf(today).first) }} />
          <Act quiet do={{ label: 'The next month', icon: ChevronRight, does: () => setFirst(turned(first, 1)) }} />
        </header>
        <div className="tb-weekdays" aria-hidden>{['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'].map((one) => <span key={one}>{phone ? one[0] : one}</span>)}</div>
        <div className="tb-weeks">
          {days.map((day, i) => {
            const all = on.get(day) ?? NONE;
            const at = words.fromDate(day) ?? 0;
            const list = () => show((close) => (
              <Dialog title={words.heading(at)} onClose={close}>
                <Canvas reason="Everything on one day" label={words.weekday(at)}><div className="tb-day-list">{all.map((span) => <button key={span.row.id} type="button" onClick={() => { close(); onOpen(span.row.id); }}>{String(span.row.values.title ?? '') || 'No name'}</button>)}</div></Canvas>
              </Dialog>
            ));
            return (
              <div key={day} className="tb-day" data-day={day} data-other={day.slice(0, 7) !== first.slice(0, 7) || undefined} data-today={day === today || undefined} data-weekend={i % 7 >= 5 || undefined} role="group" aria-label={`${words.weekday(at)}, ${all.length}`} onClick={() => { if (phone && all.length > 0) list(); }}>
                <span>{day.endsWith('-01') ? words.day(at).split(' ').slice(0, 2).join(' ') : Number(day.slice(8))}</span>
                {may && movable(field, may) && !phone && <button type="button" className="tb-day-add" aria-label={`Add on ${words.weekday(at)}`} onClick={() => addOn(props, field, day, words.heading(at))}><Plus size={13} aria-hidden /></button>}
                {all.slice(0, all.length > most ? most - 1 : most).map((span) => {
                  const small = smallOf(span.row, columns, words, now, field.id);
                  const tint = small.tags.find((one) => one.tint)?.tint;
                  return (
                    <button
                      key={span.row.id} type="button" className="tb-chip" tabIndex={phone ? -1 : 0} data-done={span.row.done || undefined} data-held={held?.id === span.row.id || undefined} data-from={span.from < day || undefined} data-to={span.to > day || undefined} title={small.name}
                      style={tint && { '--tint': `var(--tint-${tint})` }}
                      onPointerDown={(e) => { if (movable(field, may)) start(e, span.row.id, 'all', (to) => { const under = dayUnder(to); return under === undefined ? 0 : between(day, under); }); }}
                      onClick={(e) => { if (phone) return; e.stopPropagation(); if (!wasDrag()) onOpen(span.row.id); }}
                      onKeyDown={(e) => {
                        const by = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
                        if (by === undefined || !e.shiftKey || !movable(field, may)) return;
                        e.preventDefault();
                        moves(span.row.id, 'all', by);
                      }}
                    >
                      {/* Its name once in each week, and a bar across the days after that. */}
                      {span.from === day || i % 7 === 0 ? <>{tint && <i aria-hidden />}{span.at !== undefined && span.from === day && <small>{words.clock(span.at)}</small>}<span>{small.name}</span></> : <span className="nb-hidden">{small.name}</span>}
                    </button>
                  );
                })}
                {all.length > most && <button type="button" className="tb-day-more" onClick={(e) => { e.stopPropagation(); list(); }}>{`${all.length - most + 1} more`}</button>}
                {held && held.by !== 0 && spans.some((one) => one.row.id === held.id && day >= plus(one.from, held.by) && day <= plus(one.to, held.by)) && <em aria-hidden />}
              </div>
            );
          })}
        </div>
      </div>
    </Canvas>
  );
}

/** Days before and after today that the line shows at first, and what it grows
 * by when somebody comes near an end. */
const [BEFORE, AFTER, GROWS] = [21, 90, 60];
const LINE = 38;

export function TimelineView(props: DatesProps) {
  const { label, fields, columns, view, now, may, phone, onOpen } = props;
  const words = useWords();
  const field = dateOf(fields, view?.fields.date);
  const today = words.date(now);
  const [range, setRange] = useState(() => ({ from: plus(today, -BEFORE), to: plus(today, AFTER) }));
  const { spans, loading, more } = useSpans(props, field, range.from, range.to);
  const { held, start, wasDrag } = useDrag(useMoves(props, field, spans));
  const box = useRef<HTMLDivElement>(null);
  const [wide, side] = phone ? [30, 128] : [34, 240];
  const days = useMemo(() => Array.from({ length: between(range.from, range.to) + 1 }, (_, i) => plus(range.from, i)), [range]);
  // Begins with today near the left edge.
  useEffect(() => { if (box.current) box.current.scrollLeft = (BEFORE - 3) * wide; }, [wide]);
  if (!field) return <NoDate />;
  const rows = spans.toSorted((a, b) => (a.from < b.from ? -1 : a.from > b.from ? 1 : 0));
  const grow = () => {
    const el = box.current;
    if (!el) return;
    if (el.scrollLeft + el.clientWidth > el.scrollWidth - 300) setRange((was) => ({ ...was, to: plus(was.to, GROWS) }));
    else if (el.scrollLeft < 120) {
      setRange((was) => ({ ...was, from: plus(was.from, -GROWS) }));
      // What is in sight stays where it is while days come in before it.
      requestAnimationFrame(() => { el.scrollLeft += GROWS * wide; });
    }
  };
  return (
    <Canvas reason="A line of days with a bar for each row, which is moved and stretched" label={label} tall>
      <div className="tb-time" ref={box} data-scroll onScroll={grow} style={{ '--wide': `${wide}px`, '--side': `${side}px` }}>
        <div className="tb-time-in" style={{ width: side + days.length * wide, minHeight: '100%' }}>
          <div className="tb-time-head">
            <div />
            {days.map((day) => { const [, d] = [day, Number(day.slice(8))]; return <span key={day} data-today={day === today || undefined} data-weekend={[0, 6].includes(new Date(`${day}T00:00:00Z`).getUTCDay()) || undefined}>{(d === 1 || day === days[0]) && <b>{words.day(words.fromDate(day) ?? 0).split(' ').slice(1).join(' ')}</b>}{d}</span>; })}
          </div>
          <i className="tb-time-now" style={{ left: side + between(range.from, today) * wide + wide / 2 }} aria-hidden />
          {rows.map((span) => {
            const small = smallOf(span.row, columns, words, now, field.id);
            const tint = small.tags.find((one) => one.tint)?.tint;
            const own = held?.id === span.row.id ? held : null;
            const [a, b] = [between(range.from, span.from) + (own && own.what !== 'end' ? own.by : 0), between(range.from, span.to) + (own && own.what !== 'start' ? own.by : 0)];
            const [from, to] = [Math.min(a, own?.what === 'start' ? b : a), Math.max(b, own?.what === 'end' ? a : b)];
            const days = (e: PointerEvent) => (at: { clientX: number }) => Math.round((at.clientX - e.clientX) / wide);
            return (
              <div key={span.row.id} className="tb-time-row" style={{ height: LINE }}>
                <button type="button" onClick={() => onOpen(span.row.id)} data-done={span.row.done || undefined}>{small.name}</button>
                <div
                  className="tb-bar-of" role="button" tabIndex={0} aria-label={`${small.name}, ${words.day(words.fromDate(span.from) ?? 0)}${span.to === span.from ? '' : ` to ${words.day(words.fromDate(span.to) ?? 0)}`}`} data-held={own !== null || undefined} data-done={span.row.done || undefined}
                  style={{ left: side + Math.max(0, from) * wide + 2, width: (Math.min(to, between(range.from, range.to)) - Math.max(0, from) + 1) * wide - 4, ...(tint && { '--tint': `var(--tint-${tint})` }) }}
                  onPointerDown={(e) => { if (movable(field, may)) start(e, span.row.id, 'all', days(e)); }}
                  onClick={() => { if (!wasDrag()) onOpen(span.row.id); }} onKeyDown={(e) => { if (e.key === 'Enter') onOpen(span.row.id); }}
                >
                  {tint && <i aria-hidden />}
                  {may && field.range && !phone && <><b data-side="start" onPointerDown={(e) => start(e, span.row.id, 'start', days(e))} /><b data-side="end" onPointerDown={(e) => start(e, span.row.id, 'end', days(e))} /></>}
                </div>
              </div>
            );
          })}
          {loading && rows.length === 0 && <Loading />}
          {!loading && rows.length === 0 && <p className="tb-time-none">Nothing in these days</p>}
          {more && <p className="tb-time-none">Only the first 1,000 are shown. A filter helps.</p>}
        </div>
      </div>
    </Canvas>
  );
}
