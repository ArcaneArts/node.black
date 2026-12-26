// The grid. Only the cells on the screen are drawn, so a hundred thousand rows
// cost the same as forty. One field, always in the same place in the page, has
// the keyboard: it types into cells, copies, pastes, and speaks to a screen
// reader. What is selected is drawn over the cells, so moving it draws no row.

import { byFinger, Canvas, count, say as tell, useWords } from '@node-black/ui';
import { ChevronRight, CornerDownRight, Maximize2 } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, memo, type PointerEvent, type ReactNode, type RefObject, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { dayIn, kept } from './adds.ts';
import { sayBlock } from './block.ts';
import { CellView, Pill } from './cell.tsx';
import { type Cell, choiceOf, filled, pasteCells, setCells, type Table } from './change.ts';
import type { Line, Lines } from './lines.ts';
import { chosen, DayList, type Found, FoundList, holdsSeveral, useFound } from './look-up.tsx';
import { type Column, type Field, numeric, type Row, typed, type Value } from './model.ts';
import type { RowStore } from './rows.ts';
import { isDate, listOf, type Names, say, sayDate, sayNumber, sayPlain, sayToEdit } from './say.ts';
import { block, isOne, move, near, one, type Room, type Selection, type Step, walk } from './select.ts';
import type { Steps } from './undo.ts';
import './table.css';

const [HEAD, SIDE, MORE] = [34, 44, 6];
/** Changes in one step. More than that is a job for "Change several". */
const MOST = 5000;

export interface GridProps {
  label: string;
  table: Table;
  columns: readonly Column[];
  /** How many columns stay in view. */
  frozen: number;
  height: number;
  lines: Lines;
  store: RowStore;
  names: Names;
  steps: Steps;
  people: readonly string[];
  now: number;
  may: boolean;
  /** The field the groups come from. */
  grouped: Field | undefined;
  onFold: (what: 'open' | 'shut', id: string) => void;
  onWidth: (field: string, width: number) => void;
  onOrder: (field: string, before: string | undefined) => void;
  onColumn: (field: Field, at: { x: number; y: number }) => void;
  onRows: (ids: readonly string[], at: { x: number; y: number }) => void;
  onRemove: (ids: readonly string[]) => void;
  /** A new row under this one. It is selected as soon as it is there. */
  onInsert: (after: string | undefined) => string | undefined;
  onOpen: (id: string) => void;
  adds: (group: number) => ReactNode;
  children?: ReactNode;
}

interface Seen { top: number; bottom: number; left: number; right: number }

// inside a canvas: one row of the grid
const RowLine = memo(function RowLine({ line, top, number, row, before, seen, first, gap, names, height, onFold, onOpen }: {
  line: Extract<Line, { is: 'row' }>;
  top: number;
  number: number;
  row: Row | undefined;
  /** The columns that stay in view, and those that are in sight. */
  before: readonly Column[];
  seen: readonly Column[];
  /** The number of the first one of those. */
  first: number;
  gap: number;
  names: Names;
  height: number;
  onFold: (what: 'open' | 'shut', id: string) => void;
  onOpen: (id: string) => void;
}) {
  let left = SIDE;
  const draw = ({ field, width }: Column, index: number, stays: boolean) => {
    const style: CSSProperties = stays ? { width, left } : { width };
    if (stays) left += width;
    const title = field.id === 'title';
    return (
      <div key={field.id} className="tb-cell" role="gridcell" aria-colindex={index + 1} data-stays={stays || undefined} data-right={numeric(field) || undefined} data-title={title || undefined} style={style}>
        {title && line.depth > 0 && <span className="tb-deep" style={{ '--deep': line.depth }} aria-hidden><CornerDownRight size={12} /></span>}
        {title && line.has > 0 && <button type="button" className="tb-fold" tabIndex={-1} aria-expanded={line.open} aria-label={`${count(line.has, 'subtask')}`} onClick={() => onFold('open', line.id)}><ChevronRight size={14} aria-hidden /></button>}
        {row ? <CellView field={field} row={row} names={names} /> : title && <span className="tb-wait" />}
        {title && row?.subtasks && row.subtasks.count > 0 && <small>{row.subtasks.done}/{row.subtasks.count}</small>}
        {title && <button type="button" className="tb-open" tabIndex={-1} aria-label="Open" title="Open  Space" onClick={() => onOpen(line.id)}><Maximize2 size={13} aria-hidden /></button>}
      </div>
    );
  };
  return (
    <div className="tb-row" role="row" aria-rowindex={number + 1} data-done={row?.done || undefined} style={{ top, height }}>
      <div className="tb-side" role="rowheader" data-stays>{number}</div>
      {before.map((column, i) => draw(column, i, true))}
      <div style={{ width: gap, flex: 'none' }} />
      {seen.map((column, i) => draw(column, first + i, false))}
    </div>
  );
});

export function Grid(props: GridProps) {
  const { label, table, columns, height, lines, store, names, steps, people, may, grouped, onFold, onOpen } = props;
  const frozen = Math.max(1, Math.min(props.frozen, columns.length));
  const box = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const under = useRef<HTMLDivElement>(null);
  const list = useId();
  const words = useWords();
  const [now, setNow] = useState<Selection>(() => one(near(0, 1, room(lines, columns, 1)) ?? 0, 0));
  const [here, setHere] = useState(false);
  /** What is being typed. `over` when typing began on top of what was there:
   * then the arrow keys go on to the next cell, as in any spreadsheet. */
  const [typing, setTyping] = useState<{ text: string; over: boolean } | null>(null);
  const [marked, setMarked] = useState(0);
  const [fill, setFill] = useState<number | null>(null);
  const [resized, setResized] = useState<{ field: string; width: number } | null>(null);
  const [moved, setMoved] = useState<{ field: string; to: number } | null>(null);
  const [seen, setSeen] = useState<Seen>({ top: 0, bottom: 40, left: 0, right: 12 });
  /** How wide the part is that can be seen. */
  const [space, setSpace] = useState(0);
  /** A row that is on its way, to be selected once it is there. */
  const wanted = useRef<{ id: string; column: number } | null>(null);

  // On a phone a wide name would leave no room for anything beside it.
  const most = space > 0 && space < 600 ? Math.round(space * 0.52) : Infinity;
  const wide = useMemo(() => columns.map((column, i) => (column.field.id === resized?.field ? { ...column, width: resized.width } : i < frozen && column.width > most ? { ...column, width: most } : column)), [columns, resized, frozen, most]);
  const starts = useMemo(() => wide.reduce((all, { width }) => [...all, (all.at(-1) ?? 0) + width], [SIDE]), [wide]);
  const [stay, whole] = [starts[frozen] ?? SIDE, starts[wide.length] ?? SIDE];

  const look = useCallback(() => {
    const at = box.current;
    if (!at) return;
    setSpace(at.clientWidth);
    const top = Math.max(0, Math.floor(at.scrollTop / height) - MORE);
    // Also past the end: a line that is added there must be drawn at once, or the
    // field under it is gone for a moment, and the keyboard with it.
    const bottom = Math.ceil((at.scrollTop + at.clientHeight) / height) + MORE;
    let left = frozen;
    while (left < wide.length && (starts[left + 1] ?? 0) < at.scrollLeft + stay) left += 1;
    let right = left;
    while (right < wide.length && (starts[right] ?? 0) < at.scrollLeft + at.clientWidth) right += 1;
    setSeen((was) => (was.top === top && was.bottom === bottom && was.left === left && was.right === right ? was : { top, bottom, left, right }));
  }, [height, frozen, wide.length, starts, stay]);
  useLayoutEffect(look, [look, lines]);
  useEffect(() => {
    const watch = new ResizeObserver(look);
    if (box.current) watch.observe(box.current);
    return () => watch.disconnect();
  }, [look]);

  // The same lists as long as nothing moved sideways, or every row is drawn again.
  const staying = useMemo(() => wide.slice(0, frozen), [wide, frozen]);
  const passing = useMemo(() => wide.slice(seen.left, seen.right), [wide, seen.left, seen.right]);
  const visible = lines.all.slice(seen.top, seen.bottom);
  const ids = visible.flatMap((line) => (line.is === 'row' ? [line.id] : []));
  const asked = ids.join(' ');
  useEffect(() => {
    // While somebody races through the list, only where they stop is asked for.
    const timer = setTimeout(() => store.see(asked === '' ? [] : asked.split(' ')), 40);
    return () => clearTimeout(timer);
  }, [store, asked]);

  const page = Math.max(1, Math.floor((box.current?.clientHeight ?? 600) / height) - 2);
  const place = room(lines, columns, page);
  const idAt = (line: number): string | undefined => { const it = lines.all[line]; return it?.is === 'row' ? it.id : undefined; };
  const rowAt = (line: number): Row | undefined => { const id = idAt(line); return id === undefined ? undefined : store.row(id); };
  const active = columns[now.from.column]?.field;
  const row = rowAt(now.from.line);
  const area = block(now);

  /** The rows of the block, from top to bottom. */
  const rowsIn = (top: number, bottom: number): string[] => {
    const all: string[] = [];
    for (let line = top; line <= bottom; line += 1) { const id = idAt(line); if (id !== undefined) all.push(id); }
    return all;
  };

  // The list may have changed under the selection. It stays on its row.
  const held = useRef<string | undefined>(undefined);
  useLayoutEffect(() => {
    const next = wanted.current;
    const to = next ? lines.at.get(next.id) : held.current === undefined ? undefined : lines.at.get(held.current);
    if (next && to !== undefined) {
      wanted.current = null;
      setNow(one(to, next.column));
      reveal(to, next.column);
    } else if (to !== undefined && to !== now.from.line && isOne(now)) setNow(one(to, now.from.column));
    else if (!place.cells(now.from.line)) setNow(one(near(Math.min(now.from.line, lines.all.length - 1), -1, place) ?? 0, Math.min(now.from.column, columns.length - 1)));
    // Only when the lines are others. A selection that moved is followed below.
  }, [lines]);
  useEffect(() => { held.current = idAt(now.from.line); }, [now]);
  // Whoever types one task after the other keeps the field in sight. It moves
  // down with every line that is drawn, so this waits for the line and not for
  // a moment that may be too early.
  useLayoutEffect(() => {
    const [at, on] = [box.current, document.activeElement?.closest<HTMLElement>('.tb-add')];
    if (!at || !on || !at.contains(on)) return;
    const end = HEAD + on.offsetTop + height + 8;
    if (end > at.scrollTop + at.clientHeight) at.scrollTop = end - at.clientHeight;
  }, [lines, height]);

  const reveal = (line: number, column: number) => {
    const at = box.current;
    if (!at) return;
    const top = line * height;
    if (top < at.scrollTop) at.scrollTop = top;
    else if (top + height + HEAD > at.scrollTop + at.clientHeight) at.scrollTop = top + height + HEAD - at.clientHeight + 4;
    if (column < frozen) return;
    const [left = 0, right = 0] = [starts[column], starts[column + 1]];
    if (left < at.scrollLeft + stay) at.scrollLeft = left - stay;
    else if (right > at.scrollLeft + at.clientWidth) at.scrollLeft = Math.min(left - stay, right - at.clientWidth + 8);
  };
  const select = (next: Selection, shows = true) => {
    setNow(next);
    if (shows) reveal(next.to.line === now.to.line && next.to.column === now.to.column ? next.from.line : next.to.line, next.to.column);
  };

  // The field stands over its cell, also while the grid is scrolled.
  const put = useCallback(() => {
    const [at, own] = [box.current, field.current];
    if (!at || !own) return;
    const { line, column } = now.from;
    const left = (starts[column] ?? 0) - (column < frozen ? 0 : at.scrollLeft);
    const top = HEAD + line * height - at.scrollTop;
    const width = Math.min(Math.max(wide[column]?.width ?? 0, typing ? 160 : 0), at.clientWidth - 8);
    Object.assign(own.style, { left: `${Math.max(0, Math.min(left, at.clientWidth - width))}px`, top: `${Math.max(0, Math.min(top, at.clientHeight - height))}px`, width: `${width}px`, minHeight: `${height}px` });
    const list = under.current;
    if (!list) return;
    const below = top + height + 4;
    const up = below + list.offsetHeight > at.clientHeight && top > list.offsetHeight;
    Object.assign(list.style, { left: `${Math.max(4, Math.min(left, at.clientWidth - list.offsetWidth - 4))}px`, top: `${up ? top - list.offsetHeight - 4 : below}px` });
  }, [now, starts, height, frozen, wide, typing]);
  useLayoutEffect(put);

  // Changing a cell.
  const several = active !== undefined && holdsSeveral(active);
  const value = active && row ? row.values[active.id] : undefined;
  const picked = active && chosen(active) ? listOf(value) : [];
  const found = useFound(table.ref, typing && active && chosen(active) ? active : undefined, typing?.text ?? '', people, names);
  const typedDay = typing && active?.type === 'date' ? dayIn(active, typing.text, props.now) : undefined;
  const understood = typedDay === undefined ? undefined : (words.fromDate(typedDay.day) ?? undefined);

  // A day, a number or an address is mostly written anew, so typing replaces it.
  // In a text people go on where it ends.
  const opened = typing !== null && !typing.over;
  useLayoutEffect(() => {
    if (opened && active && !['text', 'long_text'].includes(active.type)) field.current?.select();
  }, [opened]);

  const change = (cells: readonly Cell[]) => { if (cells.length > 0) steps.do(() => setCells(table, cells)); };
  const why = !may ? 'You can read this table. Changing it needs Write.' : undefined;
  const begin = (text: string | null) => {
    if (!active || !row) return;
    if (why) return void tell(why);
    if (!typed(active)) return void tell(`${active.name} is worked out, so it cannot be typed.`);
    if (active.type === 'files') return void tell('Files are added in the row itself.');
    if (active.type === 'checkbox') return change([{ row: row.id, field: active, value: value !== true }]);
    setMarked(0);
    setTyping({ text: text ?? (chosen(active) ? '' : sayToEdit(active, row, names)), over: text !== null });
  };
  const stop = () => { setTyping(null); if (field.current) field.current.value = ''; field.current?.focus({ preventScroll: true }); };
  /** Keeps what was typed. False if there was nothing to keep. */
  const keep = (given?: Value) => {
    if (!typing || !active || !row) return;
    let next: Value = given ?? typing.text;
    if (given === undefined && chosen(active)) {
      const one = found[marked];
      // Nothing typed and nothing marked with the arrows changes nothing.
      if (typing.text.trim() === '' && (marked === 0 || !one)) return stop();
      // Nothing in the list fits, or the list is not there yet for somebody who
      // types fast. The driver reads names too, and says so if there is none.
      next = one ? toggled(one) : several && picked.length > 0 ? [...picked, typing.text.trim()] : typing.text.trim();
    }
    if (given === undefined && typing.text === sayToEdit(active, row, names) && !chosen(active)) return stop();
    if (given === undefined && typedDay) next = typedDay.value;
    change([{ row: row.id, field: active, value: next }]);
    stop();
  };
  /** Pressing one that is chosen already takes it out. Typing its name does not:
   * whoever types a name wants it to be there. */
  const toggled = (found: Found): Value => {
    if (!several) return found.id || found.name;
    const next = found.id || found.name;
    if (picked.includes(next) && typing && typing.text.trim() !== '') return [...picked];
    return picked.includes(next) ? picked.filter((id) => id !== next) : [...picked, next];
  };
  const pick = (one: Found) => {
    if (!active || !row) return;
    change([{ row: row.id, field: active, value: toggled(one) }]);
    // Several are picked one after the other.
    if (several) { setTyping({ text: '', over: false }); field.current?.focus({ preventScroll: true }); } else stop();
  };

  const clear = () => {
    if (why) return void tell(why);
    const cells = rowsIn(area.top, area.bottom).slice(0, MOST).flatMap((id): Cell[] => columns.slice(area.left, area.right + 1).filter(({ field }) => typed(field) && field.id !== 'done').map(({ field }) => ({ row: id, field, value: null })));
    change(cells);
  };
  /** What fills other cells with the same: with both ends of a range. */
  const whatIn = (id: string, field: Field): Value => {
    const from = store.row(id)?.values;
    const end = from?.[`${field.id}__end`];
    return end === undefined ? (from?.[field.id] ?? null) : { start: from?.[field.id], end };
  };
  const fillDown = (to: number) => {
    if (why) return void tell(why);
    const own = rowsIn(area.top, area.bottom);
    const down = to > area.bottom;
    const more = down ? rowsIn(area.bottom + 1, to) : rowsIn(to, area.top - 1).reverse();
    if (more.length > MOST) return void tell(`${count(MOST, 'row')} at once at most.`);
    change(columns.slice(area.left, area.right + 1).filter(({ field }) => typed(field)).flatMap(({ field }) => {
      const from = own.map((id) => whatIn(id, field));
      const values = filled(down ? from : from.toReversed(), more.length);
      return more.map((row, i): Cell => ({ row, field, value: values[i] ?? null }));
    }));
    setNow({ from: now.from, to: { line: to, column: now.to.column } });
    select({ from: { line: down ? area.top : area.bottom, column: area.left }, to: { line: to, column: area.right } }, false);
  };
  /** Command+D: the first row of the block, or the cell above it. */
  const repeat = () => {
    if (why) return void tell(why);
    const all = rowsIn(area.top, area.bottom);
    const above = isOne(now) || area.top === area.bottom ? near(area.top - 1, -1, place) : undefined;
    const from = above !== undefined && above < area.top ? idAt(above) : all[0];
    const to = above !== undefined ? all : all.slice(1);
    if (from === undefined || to.length === 0) return;
    change(columns.slice(area.left, area.right + 1).filter(({ field }) => typed(field)).flatMap(({ field }) => to.slice(0, MOST).map((row): Cell => ({ row, field, value: whatIn(row === from ? row : from, field) }))));
  };

  const copied = (): string | undefined => {
    const all = rowsIn(area.top, area.bottom);
    // Far down, some of them may never have been in sight.
    if (all.some((id) => !store.row(id))) { store.see(all.slice(0, MOST)); tell('These rows are still on their way. Copy again in a moment.'); return undefined; }
    return sayBlock(all.map((id) => columns.slice(area.left, area.right + 1).map(({ field }) => { const row = store.row(id); return row ? sayPlain(field, row, names) : ''; })));
  };
  const paste = (text: string) => {
    if (why) return void tell(why);
    const rows: string[] = [];
    const many = text.replace(/\r?\n$/, '').split('\n').length;
    const fits = isOne(now) ? Math.max(1, many) : Math.max(many, area.bottom - area.top + 1);
    for (let line = area.top; line < lines.all.length && rows.length < fits; line += 1) {
      const it = lines.all[line];
      // Into the rows below, and never on into the next group.
      if (it?.is === 'row') rows.push(it.id);
      else if (rows.length > 0) break;
    }
    const across = Math.max(isOne(now) ? 1 : area.right - area.left + 1, (text.split('\n')[0] ?? '').split('\t').length);
    const fields = columns.slice(area.left, area.left + across).map(({ field }) => field);
    const it = steps.do(() => pasteCells(table, { text, fields, rows, fill: !isOne(now) }));
    void it.done?.then((answer) => {
      const reply = (answer as { reply?: { changed?: number; added?: string[]; refused_count?: number; refused?: { why: string }[] } } | undefined)?.reply;
      if (!reply) return;
      const [left, first] = [reply.refused_count ?? 0, reply.refused?.[0]?.why];
      if (left > 0) tell(`${count(left, 'cell')} did not fit: ${first ?? ''}`, it.undo);
      else if ((reply.added?.length ?? 0) > 0) tell(`Pasted, with ${count(reply.added!.length, 'new row')}`, it.undo);
    }, () => {});
    select({ from: { line: area.top, column: area.left }, to: { line: Math.max(area.top, lines.at.get(rows.at(-1) ?? '') ?? area.top), column: Math.min(columns.length - 1, area.left + across - 1) } }, false);
  };

  const keys = (e: KeyboardEvent) => {
    // While Japanese or Chinese is put together, every key belongs to that.
    if (e.nativeEvent.isComposing) return;
    const mod = e.metaKey || e.ctrlKey;
    const done = () => { e.preventDefault(); e.stopPropagation(); };
    const go = (key: 'enter' | 'tab') => select(walk(now, key, e.shiftKey, place));
    if (typing) {
      const listed = active !== undefined && chosen(active);
      if (e.key === 'Escape') { done(); stop(); }
      else if (e.key === 'Enter' && (e.altKey || (e.shiftKey && active?.type === 'long_text'))) { done(); setTyping({ ...typing, text: `${typing.text}\n` }); }
      else if (e.key === 'Enter' && listed && several && found[marked] && (typing.text !== '' || marked > 0)) { done(); pick(found[marked]!); }
      else if (e.key === 'Enter') { done(); keep(); go('enter'); }
      else if (e.key === 'Tab') { done(); keep(); go('tab'); }
      else if (listed && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) { done(); setMarked((at) => Math.max(0, Math.min(Math.min(found.length, 60) - 1, at + (e.key === 'ArrowDown' ? 1 : -1)))); }
      else if (typing.over && !mod && /^Arrow/.test(e.key)) { done(); keep(); select(move(now, e.key.slice(5).toLowerCase() as Step, false, place)); }
      return;
    }
    const arrow = /^Arrow(\w+)$/.exec(e.key)?.[1]?.toLowerCase() as 'up' | 'down' | 'left' | 'right' | undefined;
    if (arrow && !e.altKey) {
      done();
      const far = { up: 'top', down: 'bottom', left: 'home', right: 'end' } as const;
      const line = lines.all[now.from.line];
      // On a task with subtasks, Command and right opens it, as in any tree.
      if (mod && !e.shiftKey && now.from.column === 0 && line?.is === 'row' && line.has > 0 && (arrow === 'right') !== line.open && (arrow === 'left' || arrow === 'right')) return onFold('open', line.id);
      return select(move(now, mod ? far[arrow] : arrow, e.shiftKey, place));
    }
    const jump: Partial<Record<string, Step>> = { Home: mod ? 'top' : 'home', End: mod ? 'bottom' : 'end', PageUp: 'page_up', PageDown: 'page_down' };
    const step = jump[e.key];
    if (step) { done(); return select(move(now, step, e.shiftKey, place)); }
    const low = e.key.toLowerCase();
    if (e.key === 'Tab') {
      // At the edge Tab leaves the grid, or nobody gets out with the keyboard.
      if (isOne(now) && (e.shiftKey ? now.from.column === 0 && now.from.line === near(0, 1, place) : now.from.column === columns.length - 1)) return;
      done();
      go('tab');
    } else if (e.key === 'Enter' && mod) {
      // That one belongs to the page: it leads to the field for a new task.
    } else if (e.key === 'Enter' && e.shiftKey) {
      done();
      if (why) return void tell(why);
      const id = props.onInsert(idAt(now.from.line));
      if (id !== undefined) wanted.current = { id, column: 0 };
    } else if (e.key === 'Enter') { done(); if (isOne(now)) begin(null); else go('enter'); }
    else if (e.key === 'F2') { done(); begin(null); }
    // Space switches a box, and everywhere else it opens the row.
    else if (e.key === ' ' && active?.type === 'checkbox') { done(); begin(null); }
    else if (e.key === ' ' && !mod) { done(); if (row) onOpen(row.id); }
    else if (e.key === 'Escape') { if (!isOne(now)) { done(); setNow(one(now.from.line, now.from.column)); } }
    else if (mod && e.key === 'Backspace') { done(); if (why) tell(why); else props.onRemove(rowsIn(area.top, area.bottom)); }
    // Somebody types into a cell that stays closed to them.
    else if (why && !mod && !e.altKey && e.key.length === 1) { done(); tell(why); }
    else if (e.key === 'Backspace' || e.key === 'Delete') { done(); clear(); }
    else if (mod && low === 'a') { done(); setNow({ from: { line: near(0, 1, place) ?? 0, column: 0 }, to: { line: near(lines.all.length - 1, -1, place) ?? 0, column: columns.length - 1 } }); }
    else if (mod && low === 'd') { done(); repeat(); }
    else if (mod && (low === 'z' || low === 'y')) { done(); if (low === 'y' || e.shiftKey) steps.redo(); else steps.undo(); }
    else if (e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) { done(); const at = field.current?.getBoundingClientRect(); if (at) props.onRows(rowsIn(area.top, area.bottom), { x: at.left + 12, y: at.bottom }); }
  };

  // The mouse and the finger.
  const cellAt = (e: { clientX: number; clientY: number }): { line: number; column: number } => {
    const at = box.current!;
    const spot = at.getBoundingClientRect();
    const x = e.clientX - spot.left;
    const inside = x < stay ? x : x + at.scrollLeft;
    let column = 0;
    while (column < wide.length - 1 && (starts[column + 1] ?? 0) <= inside) column += 1;
    return { line: Math.max(0, Math.min(lines.all.length - 1, Math.floor((e.clientY - spot.top - HEAD + at.scrollTop) / height))), column };
  };
  /** Follows the pointer until it is let go, and scrolls at the edges. */
  const drag = (e: PointerEvent, over: (at: { clientX: number; clientY: number }) => void, end?: () => void) => {
    const at = box.current!;
    let last = { clientX: e.clientX, clientY: e.clientY };
    let frame = 0;
    const roll = () => {
      const spot = at.getBoundingClientRect();
      const [down, right] = [last.clientY > spot.bottom - 24 ? 1 : last.clientY < spot.top + HEAD ? -1 : 0, last.clientX > spot.right - 24 ? 1 : last.clientX < spot.left + stay && at.scrollLeft > 0 && e.clientX > spot.left + stay ? -1 : 0];
      if (down || right) { at.scrollBy(right * 14, down * 14); over(last); }
      frame = requestAnimationFrame(roll);
    };
    const moves = (to: globalThis.PointerEvent) => { last = { clientX: to.clientX, clientY: to.clientY }; over(last); };
    const ends = () => { cancelAnimationFrame(frame); removeEventListener('pointermove', moves); removeEventListener('pointerup', ends); removeEventListener('pointercancel', ends); end?.(); };
    addEventListener('pointermove', moves);
    addEventListener('pointerup', ends);
    addEventListener('pointercancel', ends);
    frame = requestAnimationFrame(roll);
  };
  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0 || (e.target as Element).closest('button, input, a, [data-own]')) return;
    const spot = box.current!.getBoundingClientRect();
    // On the scroll bar, or past the last cell.
    if (e.clientX - spot.left > box.current!.clientWidth || e.clientY - spot.top > box.current!.clientHeight) return;
    const at = cellAt(e);
    if (!place.cells(at.line)) return;
    if (typing) keep();
    if (e.pointerType !== 'mouse') return;
    e.preventDefault();
    field.current?.focus({ preventScroll: true });
    const side = e.clientX - spot.left < SIDE;
    const last = columns.length - 1;
    const start = side ? { line: at.line, column: 0 } : at;
    const from = e.shiftKey ? now.from : start;
    const to = (line: number, column: number) => setNow({ from, to: { line: near(line, line < from.line ? 1 : -1, place) ?? from.line, column: side ? last : column } });
    to(at.line, at.column);
    drag(e, (over) => { const next = cellAt(over); to(next.line, next.column); });
  };
  const tap = (e: React.MouseEvent) => {
    if (!byFinger() || (e.target as Element).closest('button, input, a, [data-own]')) return;
    const at = cellAt(e);
    if (!place.cells(at.line)) return;
    // The first tap selects, the second one on the same cell changes it.
    if (isOne(now) && now.from.line === at.line && now.from.column === at.column) { field.current?.focus({ preventScroll: true }); begin(null); } else setNow(one(at.line, at.column));
  };

  const dragFill = (e: PointerEvent) => {
    e.preventDefault();
    e.stopPropagation();
    let to: number | null = null;
    drag(e, (over) => {
      const { line } = cellAt(over);
      to = line >= area.top && line <= area.bottom ? null : (near(line, line > area.bottom ? -1 : 1, place) ?? null);
      setFill(to);
    }, () => { setFill(null); if (to !== null) fillDown(to); });
  };
  const dragWidth = (e: PointerEvent, { field, width }: Column) => {
    e.preventDefault();
    e.stopPropagation();
    let next = width;
    drag(e, (over) => { next = Math.max(56, Math.min(900, Math.round(width + over.clientX - e.clientX))); setResized({ field: field.id, width: next }); }, () => { if (next !== width) props.onWidth(field.id, next); setResized(null); });
  };
  const dragColumn = (e: PointerEvent, index: number) => {
    if (e.button !== 0 || e.pointerType !== 'mouse') return;
    const { field } = columns[index]!;
    let to: number | null = null;
    drag(e, (over) => {
      if (field.id === 'title' || !may || (to === null && Math.abs(over.clientX - e.clientX) < 6)) return;
      const { column } = cellAt(over);
      const spot = box.current!.getBoundingClientRect();
      const middle = ((starts[column] ?? 0) + (starts[column + 1] ?? 0)) / 2 - (column < frozen ? 0 : box.current!.scrollLeft) + spot.left;
      to = Math.max(1, over.clientX > middle ? column + 1 : column);
      setMoved({ field: field.id, to });
    }, () => {
      setMoved(null);
      if (to === null) props.onColumn(field, { x: e.clientX, y: box.current!.getBoundingClientRect().top + HEAD });
      else if (to !== index && to !== index + 1) props.onOrder(field.id, columns[to]?.field.id);
    });
  };

  /** Where a block is, in the part that stays or in the part that moves. */
  const frame = (stays: boolean, top: number, bottom: number, left: number, right: number): Place | undefined => {
    const [from, to] = stays ? [left, Math.min(right, frozen - 1)] : [Math.max(left, frozen), right];
    if (from > to) return undefined;
    return { top: top * height, height: (bottom - top + 1) * height, left: starts[from] ?? 0, width: (starts[to + 1] ?? 0) - (starts[from] ?? 0) };
  };
  const overlay = (stays: boolean) => {
    if (!place.cells(now.from.line)) return null;
    return (
      <Selected
        block={isOne(now) ? undefined : frame(stays, area.top, area.bottom, area.left, area.right)}
        cell={frame(stays, now.from.line, now.from.line, now.from.column, now.from.column)} here={here}
        grows={fill === null ? undefined : frame(stays, Math.min(fill, area.bottom + 1), Math.max(fill, area.top - 1), area.left, area.right)}
        corner={may && here && !typing && (stays ? area.right < frozen : area.right >= frozen) ? frame(stays, area.top, area.bottom, area.left, area.right) : undefined}
        onFill={dragFill}
      />
    );
  };

  const line = lines.all[now.from.line];
  const about = active && row ? `${active.name}: ${say(active, row, names) || 'empty'}. ${active.id === 'title' ? '' : String(row.values.title ?? '')}` : line?.is === 'row' ? 'On its way' : label;
  const picksAt = moved ? { left: (starts[moved.to] ?? 0) - 1 } : undefined;
  let number = 0;
  if (lines.groups.length > 0) for (let i = 0; i < seen.top; i += 1) number += lines.all[i]?.is === 'row' ? 1 : 0;
  else number = seen.top;

  return (
    <Canvas reason="A grid of cells that are selected, typed into, filled and pasted into, of any length" label={label} tall>
      <div className="tb" style={{ '--line': `${height}px`, '--space': `${space}px` }}>
        <div
          className="tb-scroll" ref={box} role="grid" aria-label={label} aria-rowcount={lines.at.size + 1} aria-colcount={columns.length} aria-multiselectable
          data-scroll onScroll={() => { look(); put(); }} onPointerDown={down} onClick={tap}
          onDoubleClick={(e) => { if (!(e.target as Element).closest('button, input, a, [data-own], .tb-head')) begin(null); }}
          onContextMenu={(e) => {
            const at = cellAt(e);
            if ((e.target as Element).closest('.tb-head') || !place.cells(at.line)) return;
            // The page around it has a menu as well.
            e.preventDefault();
            e.stopPropagation();
            // The menu gives the keyboard back to whoever had it.
            field.current?.focus({ preventScroll: true });
            const inside = at.line >= area.top && at.line <= area.bottom;
            if (!inside) setNow(one(at.line, at.column));
            props.onRows(inside ? rowsIn(area.top, area.bottom) : rowsIn(at.line, at.line), { x: e.clientX, y: e.clientY });
          }}
        >
          <div className="tb-head" role="row" style={{ width: whole + 60, height: HEAD }}>
            <div className="tb-side" data-stays />
            {wide.map((column, i) => (i >= frozen && (i < seen.left || i >= seen.right) ? null : (
              <div
                key={column.field.id} className="tb-name" role="columnheader" aria-colindex={i + 1} data-stays={i < frozen || undefined} data-right={numeric(column.field) || undefined} title={column.field.note || undefined} data-moves={moved?.field === column.field.id || undefined}
                style={i < frozen ? { width: column.width, left: starts[i] } : { width: column.width, marginLeft: i === seen.left ? (starts[i] ?? 0) - stay : undefined }}
                onPointerDown={(e) => dragColumn(e, i)}
              >
                <button type="button" tabIndex={-1} onClick={(e) => { if (e.detail === 0 || byFinger()) { const at = e.currentTarget.getBoundingClientRect(); props.onColumn(column.field, { x: at.left, y: at.bottom }); } }}>{column.field.name}</button>
                {may && <i data-own aria-hidden onPointerDown={(e) => dragWidth(e, column)} />}
              </div>
            )))}
            {props.children !== undefined && <div className="tb-more" data-own>{props.children}</div>}
            {picksAt && <div className="tb-drop" style={picksAt} />}
          </div>
          <div className="tb-body" style={{ width: whole + 60, height: lines.all.length * height + 24 }}>
            <div className="tb-over">{overlay(true)}</div>
            {overlay(false)}
            {visible.map((line, i) => {
              const top = (seen.top + i) * height;
              if (line.is === 'group') return <GroupLine key={`g${line.group}`} line={line} top={top} height={height} lines={lines} columns={wide} starts={starts} grouped={grouped} names={names} onFold={onFold} />;
              if (line.is === 'add') return <div key={`a${line.group}`} className="tb-add" data-own style={{ top, height }}>{props.adds(line.group)}</div>;
              number += 1;
              return <RowLine key={line.id} line={line} top={top} height={height} number={number} row={store.row(line.id)} before={staying} seen={passing} first={seen.left} gap={(starts[seen.left] ?? stay) - stay} names={names} onFold={onFold} onOpen={onOpen} />;
            })}
          </div>
        </div>
        <textarea
          ref={field} className="tb-type" data-on={typing !== null || undefined} data-right={(active && numeric(active)) || undefined} rows={1} aria-label={typing ? active?.name : about} spellCheck={typing !== null && (active?.type === 'text' || active?.type === 'long_text')} autoComplete="off"
          value={typing?.text ?? ''} readOnly={!typing && why !== undefined}
          {...(typing && active && chosen(active) && { role: 'combobox', 'aria-expanded': true, 'aria-controls': list, 'aria-activedescendant': found[marked] ? `${list}-${marked}` : undefined })}
          onChange={(e) => { if (typing) { setMarked(0); setTyping({ ...typing, text: e.target.value }); } else begin(e.target.value); }}
          onKeyDown={keys} onFocus={() => setHere(true)}
          onBlur={() => { setHere(false); if (typing && active && !chosen(active)) keepQuietly(field, keep); else setTyping(null); }}
          onCopy={(e) => { if (typing) return; e.preventDefault(); const text = copied(); if (text !== undefined) e.clipboardData.setData('text/plain', text); }}
          onCut={(e) => { if (typing) return; e.preventDefault(); const text = copied(); if (text !== undefined) { e.clipboardData.setData('text/plain', text); clear(); } }}
          onPaste={(e) => { if (typing) return; e.preventDefault(); const text = e.clipboardData.getData('text/plain'); if (text !== '') paste(text); }}
        />
        <div className="nb-hidden" role="status">{here && !typing ? about : ''}</div>
        {typing && active && (chosen(active) || active.type === 'date') && (
          <div className="tb-under nb-glass" ref={under} data-own onPointerDown={(e) => e.preventDefault()}>
            {chosen(active)
              ? <FoundList id={list} field={active} found={found} at={marked} value={picked} onAt={setMarked} onPick={pick} />
              : <DayList value={understood ?? (typeof value === 'number' ? value : typeof value === 'string' ? words.fromDate(value) : null)} understood={understood} onPick={(day) => keep(kept(active, day, typeof value === 'number' ? Math.round((value - words.midnight(value)) / 60_000) : 9 * 60))} />}
          </div>
        )}
      </div>
    </Canvas>
  );
}

interface Place { top: number; height: number; left: number; width: number }

// inside a canvas: what is selected, drawn over the cells
function Selected({ block, cell, here, grows, corner, onFill }: { block: Place | undefined; cell: Place | undefined; here: boolean; grows: Place | undefined; corner: Place | undefined; onFill: (e: PointerEvent) => void }) {
  return (
    <>
      {block && <div className="tb-block" style={{ ...block }} />}
      {cell && <div className="tb-active" data-here={here || undefined} style={{ ...cell }} />}
      {grows && <div className="tb-grows" style={{ ...grows }} />}
      {corner && <div className="tb-handle" data-own onPointerDown={onFill} style={{ top: corner.top + corner.height - 5, left: corner.left + corner.width - 5 }} />}
    </>
  );
}

/** Another place got the keyboard. What was typed is kept, and the keyboard
 * stays where it went. */
function keepQuietly(field: RefObject<HTMLTextAreaElement | null>, keep: () => void): void {
  const to = document.activeElement;
  keep();
  if (to instanceof HTMLElement && to !== field.current && to !== document.body) to.focus({ preventScroll: true });
}

const room = (lines: Lines, columns: readonly Column[], page: number): Room => ({ lines: lines.all.length, columns: columns.length, cells: (line) => lines.all[line]?.is === 'row', page });

// inside a canvas: the head of a group, with its sums under the columns
function GroupLine({ line, top, height, lines, columns, starts, grouped, names, onFold }: { line: Extract<Line, { is: 'group' }>; top: number; height: number; lines: Lines; columns: readonly Column[]; starts: readonly number[]; grouped: Field | undefined; names: Names; onFold: (what: 'open' | 'shut', id: string) => void }) {
  const group = lines.groups[line.group];
  if (!group) return null;
  const choice = grouped ? choiceOf(grouped, group.value) : undefined;
  const none = group.value === null || group.value === undefined;
  const called = none ? `No ${grouped?.name.toLowerCase() ?? 'group'}` : grouped && isDate(grouped) ? sayDate(group.value, names.words) : group.name;
  return (
    <div className="tb-group" role="row" style={{ top, height }}>
      <button type="button" tabIndex={-1} aria-expanded={line.open} onClick={() => onFold('shut', group.name)}>
        <ChevronRight size={14} aria-hidden />
        <Pill name={called} tint={choice?.tint} group={grouped?.type === 'status' ? (choice?.group ?? '') : ''} />
        <small>{group.count.toLocaleString('en')}</small>
      </button>
      {columns.map(({ field, width }, i) => {
        const sum = group.totals?.[field.id];
        return typeof sum === 'number' ? <span key={field.id} style={{ left: starts[i], width }}>{sayNumber(field, sum)}</span> : null;
      })}
    </div>
  );
}
