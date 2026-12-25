// A view as a list: one line for each row, with a circle that ticks it off.
// It draws only what is in sight, like the grid, and it is what a phone shows
// first.

import { Canvas, count, Faces, Tag, useWords } from '@node-black/ui';
import { Check, ChevronRight } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { type Small, smallOf } from './card.ts';
import { Pill } from './cell.tsx';
import { choiceOf } from './change.ts';
import type { Lines } from './lines.ts';
import type { Column, Field, Row } from './model.ts';
import type { RowStore } from './rows.ts';
import { isDate, isPeople, type Names, sayDate } from './say.ts';
import './table.css';

const MORE = 8;

export function ListView({ label, lines, store, columns, grouped, names, now, may, ticks, phone, onTick, onOpen, onFold, onRows, adds }: {
  label: string;
  lines: Lines;
  store: RowStore;
  columns: readonly Column[];
  grouped: Field | undefined;
  names: Names;
  now: number;
  may: boolean;
  /** There is a status, so something can be done. */
  ticks: boolean;
  phone: boolean;
  onTick: (id: string, done: boolean) => void;
  onOpen: (id: string) => void;
  onFold: (what: 'open' | 'shut', id: string) => void;
  onRows: (ids: readonly string[], at: { x: number; y: number }) => void;
  adds: (group: number) => ReactNode;
}) {
  const words = useWords();
  const box = useRef<HTMLDivElement>(null);
  const height = phone ? 58 : 40;
  const [seen, setSeen] = useState({ top: 0, bottom: 30 });
  /** The line that has the keyboard. */
  const [at, setAt] = useState<string | null>(null);
  const look = useCallback(() => {
    const el = box.current;
    if (!el) return;
    const [top, bottom] = [Math.max(0, Math.floor(el.scrollTop / height) - MORE), Math.ceil((el.scrollTop + el.clientHeight) / height) + MORE];
    setSeen((was) => (was.top === top && was.bottom === bottom ? was : { top, bottom }));
  }, [height]);
  useLayoutEffect(look, [look, lines]);
  useEffect(() => {
    const watch = new ResizeObserver(look);
    if (box.current) watch.observe(box.current);
    return () => watch.disconnect();
  }, [look]);
  const visible = lines.all.slice(seen.top, seen.bottom);
  const asked = visible.flatMap((line) => (line.is === 'row' ? [line.id] : [])).join(' ');
  useEffect(() => {
    const timer = setTimeout(() => store.see(asked === '' ? [] : asked.split(' ')), 40);
    return () => clearTimeout(timer);
  }, [store, asked]);
  // Whoever adds one after the other keeps the field in sight.
  useLayoutEffect(() => {
    const [el, on] = [box.current, document.activeElement?.closest<HTMLElement>('.tb-add')];
    if (el && on && el.contains(on) && on.offsetTop + height + 8 > el.scrollTop + el.clientHeight) el.scrollTop = on.offsetTop + height + 8 - el.clientHeight;
  }, [lines, height]);

  const rows = useMemo(() => lines.all.flatMap((line) => (line.is === 'row' ? [line.id] : [])), [lines]);
  const first = at !== null && lines.at.has(at) ? at : rows[0];
  const go = (id: string | undefined) => {
    if (id === undefined) return;
    setAt(id);
    const [el, line] = [box.current, lines.at.get(id) ?? 0];
    if (el) el.scrollTop = Math.min(line * height, Math.max(el.scrollTop, (line + 1) * height - el.clientHeight));
    // At once, if it is drawn: whoever presses down and Space quickly must not
    // tick off the line before. One that is far away is drawn first.
    const focus = () => { const line = box.current?.querySelector<HTMLElement>(`[data-row="${CSS.escape(id)}"]`); line?.focus({ preventScroll: true }); return line !== null && line !== undefined; };
    if (!focus()) requestAnimationFrame(focus);
  };

  return (
    <Canvas reason="A list of any length, where a line is ticked off, unfolded and added to" label={label} tall>
      <div
        className="tb-list" ref={box} role="list" aria-label={label} data-scroll onScroll={look}
        onKeyDown={(e) => {
          const line = (e.target as Element).closest<HTMLElement>('[data-row]')?.dataset.row;
          if (line === undefined || e.target !== e.currentTarget.querySelector(`[data-row="${CSS.escape(line)}"]`)) return;
          const i = rows.indexOf(line);
          const own = lines.all[lines.at.get(line) ?? -1];
          if (e.key === 'ArrowDown') go(rows[i + 1]);
          else if (e.key === 'ArrowUp') go(rows[i - 1]);
          else if (e.key === 'Home') go(rows[0]);
          else if (e.key === 'End') go(rows.at(-1));
          else if (e.key === 'Enter') onOpen(line);
          else if (e.key === ' ' && ticks && may) onTick(line, store.row(line)?.done !== true);
          else if ((e.key === 'ArrowRight' || e.key === 'ArrowLeft') && own?.is === 'row' && own.has > 0 && own.open === (e.key === 'ArrowLeft')) onFold('open', line);
          else return;
          e.preventDefault();
          e.stopPropagation();
        }}
      >
        <div style={{ height: lines.all.length * height + 24, position: 'relative' }}>
          {visible.map((line, i) => {
            const style = { top: (seen.top + i) * height, height };
            if (line.is === 'add') return <div key={`a${line.group}`} className="tb-add" style={style}>{adds(line.group)}</div>;
            if (line.is === 'group') {
              const group = lines.groups[line.group];
              if (!group) return null;
              const choice = grouped && choiceOf(grouped, group.value);
              const none = group.value === null || group.value === undefined;
              const name = none ? `No ${grouped?.name.toLowerCase() ?? 'group'}` : grouped && isDate(grouped) ? sayDate(group.value, names.words) : grouped && isPeople(grouped) ? names.person(String(group.value)) : group.name;
              return (
                <button key={`g${line.group}`} type="button" className="tb-list-group" style={style} aria-expanded={line.open} onClick={() => onFold('shut', group.name)}>
                  <ChevronRight size={14} aria-hidden /><Pill name={name} tint={choice?.tint} group={grouped?.type === 'status' ? (choice?.group ?? '') : ''} /><small>{group.count.toLocaleString('en')}</small>
                </button>
              );
            }
            const row = store.row(line.id);
            return <ListLine key={line.id} id={line.id} depth={line.depth} has={line.has} open={line.open} row={row} small={row && smallOf(row, columns, words, now, grouped?.id)} style={style} first={line.id === first} ticks={ticks} may={may} phone={phone} onTick={onTick} onOpen={onOpen} onFold={onFold} onRows={onRows} />;
          })}
        </div>
      </div>
    </Canvas>
  );
}

// inside a canvas: one line of the list
export function ListLine({ id, depth, has, open, row, small, about, style, first, ticks, may, phone, onTick, onOpen, onFold, onRows }: {
  id: string; depth: number; has: number; open: boolean; row: Row | undefined; small: Small | undefined; /** Said after its day, such as the table it is in. */ about?: string; style: { top?: number; height: number }; first: boolean; ticks: boolean; may: boolean; phone: boolean;
  onTick: (id: string, done: boolean) => void; onOpen: (id: string) => void; onFold: (what: 'open' | 'shut', id: string) => void; onRows: (ids: readonly string[], at: { x: number; y: number }) => void;
}) {
  const done = row?.done === true;
  const note = [small?.when, small?.subtasks, about].filter((one) => one !== undefined).join(', ');
  return (
    <div role="listitem" className="tb-line-of" style={{ ...style, '--deep': depth }} data-done={done || undefined} onContextMenu={(e) => { e.preventDefault(); e.stopPropagation(); onRows([id], { x: e.clientX, y: e.clientY }); }}>
      {ticks && <button type="button" className="tb-tick" role="checkbox" tabIndex={-1} aria-checked={done} aria-label={`Done: ${small?.name ?? ''}`} disabled={!may} onClick={() => onTick(id, !done)}>{done && <Check size={12} strokeWidth={3} aria-hidden />}</button>}
      <button type="button" className="tb-line-name" data-row={id} tabIndex={first ? 0 : -1} onClick={() => onOpen(id)}>
        {small ? <span>{small.name}</span> : <span className="tb-wait" />}
        {phone && note && <small data-late={small?.late || undefined}>{note}</small>}
      </button>
      {has > 0 && <button type="button" className="tb-fold" tabIndex={-1} aria-expanded={open} aria-label={count(has, 'subtask')} onClick={() => onFold('open', id)}><ChevronRight size={14} aria-hidden /></button>}
      {!phone && small && <span className="tb-line-tags">{small.tags.map((one) => <Tag key={one.name} tint={one.tint}>{one.name}</Tag>)}</span>}
      {small && small.who.length > 0 && <Faces who={small.who} size="small" />}
      {!phone && <small className="tb-line-when" data-late={small?.late || undefined}>{note}</small>}
    </div>
  );
}
