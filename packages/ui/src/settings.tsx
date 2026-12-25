// Many named values, in sections that fold, each changed right where it stands:
// what is in a file with settings. For something to fill in, use `Form`.

import { ChevronRight, CodeXml, Plus, X } from 'lucide-react';
import { type CSSProperties, type KeyboardEvent, memo, type ReactNode, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import './settings.css';
import { type Acts, More, readyAll } from './acts.tsx';
import { useWords } from './host.tsx';
import { lineAt, showLine, useLines } from './lines.ts';
import { openMenu, useMenuOn } from './menu.tsx';
import { PickTime } from './pick.tsx';
import type { At } from './types.ts';
import { PHONE, useMedia } from './width.ts';

/** One line of `Settings`: a value, a section, or the place for one more. */
export interface Setting {
  /** Stays the same while it is the same thing, also when others come before it. */
  id: string;
  /** What it is called. A number is its place in a list, from 1. */
  name: string | number;
  /** Gray, after the name. */
  aside?: string | undefined;
  /** The place of the section it is in among the rows, or -1. */
  above: number;
  level: number;
  /** `section` holds others, `add` takes one more for the list above it, and
   * `code` can only be changed somewhere else. `nothing` has no value yet. */
  holds: 'section' | 'add' | 'text' | 'long' | 'number' | 'bool' | 'date' | 'color' | 'nothing' | 'code';
  /** What it says. */
  value: string;
  /** For a section: whether it is open. For yes or no: which. */
  on?: boolean | undefined;
  /** Why it is `code`, in one sentence. */
  not?: string | undefined;
  /** It can be taken out of its list. */
  takes?: boolean | undefined;
}

export interface SettingsProps {
  /** What they belong to, for someone who cannot see it. */
  label: string;
  /** Those that are to be seen, one after the other. The ones in a section that
   * is folded are left out. */
  rows: readonly Setting[];
  /** Only to be read. The same lines, without anything to press. */
  locked?: boolean;
  onFold: (row: Setting, open: boolean) => void;
  /** Changes one, or says why not. A day comes as `2026-12-24`. */
  onSet: (row: Setting, to: string | boolean) => string | undefined;
  /** Adds one to the list a row with `add` is for, or says why not. */
  onAdd?: (row: Setting, text: string) => string | undefined;
  onTake?: (row: Setting) => string | undefined;
  /** Goes to where the rest can be changed. */
  onCode?: (row: Setting) => void;
  /** Undo and redo for all of it, from the keyboard. */
  onUndo?: () => void;
  onRedo?: () => void;
  /** What can be done to a value besides, in its menu. */
  acts?: Acts<Setting>;
  /** Above them, such as `Find` and a few `Act`. */
  bar?: ReactNode;
  /** In place of the lines, when there are none. */
  none?: ReactNode;
}

/** After a rest this long, what was typed counts. */
const REST = 600;
const NONE: Acts<Setting> = [];

/** About how high a line is. What is drawn is measured. */
function guess(row: Setting, phone: boolean): number {
  if (row.holds === 'section') return phone ? 54 : 42;
  if (row.holds === 'long') return Math.min(330, row.value.split('\n').length * (phone ? 23 : 20) + 20) + (phone ? 36 : 6);
  if (row.holds === 'code') return phone ? 106 : 70;
  if (!phone) return 44;
  return row.holds === 'bool' ? 54 : typeof row.name === 'number' || row.holds === 'add' ? 56 : 82;
}

/** Many named values, each with what fits it: a switch, a number, a text, a day,
 * a color. It fills the page and scrolls by itself, and 20,000 cost the same as
 * twenty. */
export function Settings({ label, rows, locked = false, bar, none, onUndo, onRedo, acts = NONE, ...does }: SettingsProps) {
  const phone = useMedia(PHONE);
  const scroller = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const heights = useRef(new Map<string, number>());
  const [measured, setMeasured] = useState(0);
  const [focused, setFocused] = useState<string | null>(null);
  useMemo(() => heights.current.clear(), [phone, locked]);
  const tops = useMemo(() => {
    const out = new Float64Array(rows.length + 1);
    rows.forEach((row, i) => { out[i + 1] = (out[i] ?? 0) + (heights.current.get(row.id) ?? guess(row, phone)); });
    return out;
  }, [rows, measured, phone]);
  const view = useLines(box, 40, tops);

  const sizes = useMemo(() => new ResizeObserver((all) => {
    let changed = false;
    for (const { target } of all) {
      const { offsetHeight, dataset } = target as HTMLElement;
      if (!dataset.value || offsetHeight === 0 || heights.current.get(dataset.value) === offsetHeight) continue;
      heights.current.set(dataset.value, offsetHeight);
      changed = true;
    }
    if (changed) setMeasured((n) => n + 1);
  }), []);
  useEffect(() => () => sizes.disconnect(), [sizes]);

  // The one somebody is in stays, or a phone would put its keyboard away.
  const shown = useMemo(() => {
    const out = rows.slice(view.from, view.to).map((row, i) => ({ row, at: view.from + i }));
    const at = focused === null ? -1 : rows.findIndex((row) => row.id === focused);
    const one = rows[at];
    if (one && (at < view.from || at >= view.to)) out.push({ row: one, at });
    return out;
  }, [rows, view, focused]);

  // The sections around the first line in sight.
  const [first, setFirst] = useState(0);
  useLayoutEffect(() => {
    const outer = scroller.current;
    if (!outer) return;
    const look = () => setFirst(outer.scrollTop < 8 ? -1 : lineAt(tops, outer.scrollTop + 30));
    look();
    outer.addEventListener('scroll', look, { passive: true });
    return () => outer.removeEventListener('scroll', look);
  }, [tops]);
  // A phone has room for the last ones, and those say the most.
  const around = sectionsOf(rows, first).slice(phone ? -3 : 0);

  // The same functions as long as the page is there, so that a line is only
  // drawn again when it changed.
  const latest = useRef(does);
  latest.current = does;
  const on = useMemo(() => ({
    fold: (row: Setting, open: boolean) => latest.current.onFold(row, open),
    set: (row: Setting, to: string | boolean) => latest.current.onSet(row, to),
    add: (row: Setting, text: string) => latest.current.onAdd?.(row, text),
    take: (row: Setting) => latest.current.onTake?.(row),
    code: (row: Setting) => latest.current.onCode?.(row),
  }), []);

  const press = (e: KeyboardEvent | globalThis.KeyboardEvent) => {
    if (!(e.metaKey || e.ctrlKey) || e.altKey || !['z', 'y'].includes(e.key.toLowerCase())) return;
    // What is not in the file yet is the browser's to undo.
    if (e.target instanceof HTMLElement && e.target.dataset.typed !== undefined) return;
    if (e.target instanceof HTMLInputElement && e.target.type === 'search') return;
    e.preventDefault();
    e.stopPropagation();
    (e.key.toLowerCase() === 'y' || e.shiftKey ? onRedo : onUndo)?.();
  };

  // After a press on a button that is gone or gray now, the keyboard is nowhere.
  const pressed = useRef(press);
  pressed.current = press;
  useEffect(() => {
    const listen = (e: globalThis.KeyboardEvent) => { if (e.target === document.body) pressed.current(e); };
    addEventListener('keydown', listen);
    return () => removeEventListener('keydown', listen);
  }, []);

  return (
    <div className="nb-values" onKeyDown={press}>
      {bar && <div className="nb-values-bar">{bar}</div>}
      <div style={{ position: 'relative', flex: 1, minHeight: 0, display: 'flex' }}>
        {around.length > 0 && (
          <nav className="nb-values-at" aria-label="Sections around this">
            {around.map(({ row, at }, i) => [
              i > 0 && <i key={`${row.id} >`} aria-hidden>›</i>,
              <button key={row.id} type="button" onClick={() => scroller.current?.scrollTo({ top: tops[at] ?? 0 })}>{row.name}</button>,
            ])}
          </nav>
        )}
        <div ref={scroller} className="nb-values-scroll" data-scroll data-head={36}>
          {rows.length === 0 ? none : (
            <div
              ref={box} className="nb-values-in" role="group" aria-label={label} style={{ height: tops[rows.length] ?? 0 }}
              onFocus={(e) => setFocused(e.target.closest<HTMLElement>('[data-value]')?.dataset.value ?? null)}
              onBlur={(e) => { if (!e.currentTarget.contains(e.relatedTarget)) setFocused(null); }}
            >
              {shown.map(({ row, at }) => <Line key={row.id} row={row} top={tops[at] ?? 0} within={row.above >= 0 ? nameOf(rows, row.above) : ''} locked={locked} acts={acts} on={on} sizes={sizes} />)}
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function sectionsOf(rows: readonly Setting[], at: number): { row: Setting; at: number }[] {
  const out: { row: Setting; at: number }[] = [];
  for (let now = rows[at]?.above ?? -1; now >= 0; now = rows[now]?.above ?? -1) {
    const row = rows[now];
    if (row) out.unshift({ row, at: now });
  }
  return out;
}

const nameOf = (rows: readonly Setting[], at: number): string => [...sectionsOf(rows, at).map(({ row }) => row.name), rows[at]?.name ?? ''].join(' › ');

interface Does {
  fold: (row: Setting, open: boolean) => void;
  set: (row: Setting, to: string | boolean) => string | undefined;
  add: (row: Setting, text: string) => string | undefined;
  take: (row: Setting) => string | undefined;
  code: (row: Setting) => void;
}

const same = (a: Setting, b: Setting): boolean => a === b || (Object.keys(b) as (keyof Setting)[]).every((key) => a[key] === b[key]) && Object.keys(a).length === Object.keys(b).length;

const Line = memo(function Line({ row, top, within, locked, acts, on, sizes }: { row: Setting; top: number; within: string; locked: boolean; acts: Acts<Setting>; on: Does; sizes: ResizeObserver }) {
  const el = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const it = el.current;
    if (!it) return;
    sizes.observe(it);
    return () => sizes.unobserve(it);
  }, [sizes]);
  const [wrong, setWrong] = useState<string>();
  const place = { '--level': Math.min(row.level, 8), transform: `translateY(${top}px)` } as CSSProperties;
  const full = within ? `${within} › ${row.name}` : String(row.name);
  const has = readyAll(acts, row).length > 0;
  const menu = (at: At) => openMenu({ at, about: String(row.name), acts, on: row });
  const { ended, on: holds } = useMenuOn(has ? menu : undefined);
  if (row.holds === 'section') {
    return (
      <div ref={el} className="nb-value" data-value={row.id} style={place} {...holds}>
        <button type="button" className="nb-value-head" aria-expanded={row.on === true} aria-label={full} onClick={() => !ended() && on.fold(row, row.on !== true)}>
          <ChevronRight size={16} aria-hidden /><b>{row.name}</b>{row.aside && <small>{row.aside}</small>}
        </button>
      </div>
    );
  }
  const item = typeof row.name === 'number';
  const is = (
    row.holds === 'add' ? <Add row={row} label={`Add to ${within}`} onAdd={(text) => tell(on.add(row, text))} />
      : locked ? <Said row={row} />
      : row.holds === 'bool' ? <span className="nb-value-on"><input type="checkbox" role="switch" className="nb-switch" aria-label={full} checked={row.on === true} onChange={() => tell(on.set(row, row.on !== true))} />{!/^(?:true|false)$/.test(row.value) && row.value}</span>
      : row.holds === 'date' ? <Day row={row} label={full} onSet={(to) => tell(on.set(row, to))} />
      : row.holds === 'code' ? <button type="button" className="nb-value-code" aria-label={`${full}, in the code`} onClick={() => on.code(row)}><span>{row.value || 'Empty'}</span><CodeXml size={16} aria-hidden /></button>
      : <Field key={row.holds} row={row} label={full} wrong={wrong !== undefined} onSet={(to, sure) => { const why = on.set(row, to); if (sure || !why) setWrong(why); return why; }} onRight={() => setWrong(undefined)} />
  );
  function tell(why: string | undefined): string | undefined {
    setWrong(why);
    return why;
  }
  return (
    <div ref={el} className="nb-value" data-value={row.id} style={place}>
      <div className="nb-value-line" data-beside={row.holds === 'bool' || undefined} data-item={item || row.holds === 'add' || undefined}>
        <span className="nb-value-name" data-place={item || undefined} title={String(row.name).length > 24 ? String(row.name) : undefined} {...holds}><b>{row.holds === 'add' ? '' : row.name}</b>{row.aside && <small>{row.aside}</small>}</span>
        <div className="nb-value-holds">
          {is}
          {(wrong ?? (row.holds === 'code' ? row.not : undefined)) && <small role={wrong ? 'alert' : undefined}>{wrong ?? row.not}</small>}
        </div>
        <span className="nb-value-end">
          {row.takes && !locked ? <button type="button" className="nb-act" data-kind="icon" data-takes aria-label={`Take out ${full}`} onClick={() => tell(on.take(row))}><X size={16} /></button> : has && row.holds !== 'add' && <More about={String(row.name)} onPress={menu} />}
        </span>
      </div>
    </div>
  );
}, (a, b) => same(a.row, b.row) && a.top === b.top && a.within === b.within && a.locked === b.locked && a.acts === b.acts);

/** The six digits a color is about, and what else is written with them. */
const COLOR = /^#(?:[\da-f]{3}|[\da-f]{6}|[\da-f]{8})$/i;
const six = (text: string): string => (text.length === 4 ? `#${[...text.slice(1)].map((digit) => digit + digit).join('')}` : text.slice(0, 7)).toLowerCase();
/** A new color, spelled like the one before. */
const like = (old: string, next: string): string => (/[A-F]/.test(old) ? next.toUpperCase() : next) + old.slice(7);

/** A text in a line, over several lines, a number, or a color. What is typed
 * counts after a rest, on Enter, and when somebody leaves. */
function Field({ row, label, wrong, onSet, onRight }: { row: Setting; label: string; wrong: boolean; onSet: (to: string, sure: boolean) => string | undefined; onRight: () => void }) {
  const [typed, setTyped] = useState<string | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const now = useRef({ typed, value: row.value, onSet });
  now.current = { typed: now.current.typed, value: row.value, onSet };
  const type = (text: string | null) => {
    now.current.typed = text;
    setTyped(text);
  };
  /** `sure` is whether they are done, and want to hear what is wrong. */
  const send = useCallback((sure: boolean) => {
    clearTimeout(timer.current);
    const { typed: text, value, onSet: set } = now.current;
    if (text === null) return;
    if (text === value || !set(text, sure)) type(null);
  }, []);
  const change = (text: string) => {
    type(text);
    onRight();
    clearTimeout(timer.current);
    timer.current = setTimeout(() => send(false), REST);
  };
  useEffect(() => {
    const leave = () => { if (document.visibilityState === 'hidden') send(false); };
    const go = () => send(false);
    document.addEventListener('visibilitychange', leave);
    addEventListener('pagehide', go);
    return () => {
      document.removeEventListener('visibilitychange', leave);
      removeEventListener('pagehide', go);
      send(false);
    };
  }, [send]);
  const shown = typed ?? row.value;
  const props = {
    value: shown, 'aria-label': label, 'aria-invalid': wrong || undefined, 'data-typed': typed !== null ? '' : undefined,
    spellCheck: false, autoComplete: 'off', autoCorrect: 'off', autoCapitalize: 'off',
    onChange: (e: { target: { value: string } }) => change(e.target.value),
    onBlur: () => send(true),
    onKeyDown: (e: KeyboardEvent) => {
      if (e.key === 'Escape' && typed !== null) {
        e.stopPropagation();
        clearTimeout(timer.current);
        type(null);
        onRight();
      } else if (e.key === 'Enter' && (row.holds !== 'long' || e.metaKey || e.ctrlKey) && !e.nativeEvent.isComposing) {
        e.preventDefault();
        send(true);
      }
    },
  };
  if (row.holds === 'long') return <span className="nb-value-field" data-wrong={wrong || undefined}><span className="nb-value-long" data-value={shown}><textarea {...props} rows={1} /></span></span>;
  return (
    <span className="nb-value-field" data-wrong={wrong || undefined} data-number={row.holds === 'number' || undefined}>
      {row.holds === 'color' && COLOR.test(shown) && <input type="color" aria-label={`${label}, as a color`} value={six(shown)} onChange={(e) => change(like(shown, e.target.value))} onBlur={() => send(true)} />}
      <input {...props} inputMode={row.holds === 'number' ? 'decimal' : undefined} enterKeyHint="done" placeholder={row.holds === 'nothing' ? 'Empty' : undefined} />
    </span>
  );
}

function Day({ row, label, onSet }: { row: Setting; label: string; onSet: (to: string) => void }) {
  const { date, fromDate } = useWords();
  return <PickTime label={label} value={fromDate(row.value)} onPick={(at) => { if (at !== null) onSet(date(at)); }} />;
}

/** The place for one more, at the end of a list. */
function Add({ row, label, onAdd }: { row: Setting; label: string; onAdd: (text: string) => string | undefined }) {
  const [text, setText] = useState('');
  const el = useRef<HTMLInputElement>(null);
  const add = () => {
    if (text === '' || onAdd(text)) return;
    setText('');
    // It moved down by one line, and somebody may have more to add.
    requestAnimationFrame(() => showLine(el.current?.closest<HTMLElement>('.nb-values-in') ?? null, Number(/translateY\(([\d.]+)/.exec(el.current?.closest<HTMLElement>('.nb-value')?.style.transform ?? '')?.[1] ?? 0), 60));
  };
  return (
    <span className="nb-value-field" data-add data-number={row.value === 'number' || undefined}>
      <input ref={el} value={text} aria-label={label} placeholder="Add" data-typed={text ? '' : undefined} inputMode={row.value === 'number' ? 'decimal' : undefined} spellCheck={false} autoComplete="off" autoCorrect="off" autoCapitalize="off" enterKeyHint="done" onChange={(e) => setText(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); add(); } }} />
      {text && <button type="button" className="nb-act" data-kind="icon" aria-label={label} onClick={add}><Plus size={16} /></button>}
    </span>
  );
}

/** What it says, for somebody who only reads. */
function Said({ row }: { row: Setting }) {
  if (row.holds === 'nothing' || row.value === '') return <span className="nb-value-said" data-nothing>{row.value || 'Empty'}</span>;
  if (row.holds === 'code') return <span className="nb-value-code"><span>{row.value}</span></span>;
  return <span className="nb-value-said">{row.holds === 'color' && COLOR.test(row.value) && <i style={{ background: row.value }} aria-hidden />}{row.value}</span>;
}
