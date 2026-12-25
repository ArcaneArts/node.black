// What is on the page of a file with settings: which lines there are, what they
// are called, and what changes them.

import type { New, Value } from '@node-black/settings';
import type { Setting } from '@node-black/ui';

/** This many lines are open at first, if they do not end in the middle of
 * something. */
const FIRST = 150;
/** Longer than this gets a box that grows. */
const LONG = 90;
/** What a group in a list is called by. Never something that could be a key. */
const CALLED = ['name', 'id', 'title', '@name', '@id', 'artifactId'];

const isIn = (one: Value | undefined): boolean => one?.what === 'group' || one?.what === 'list';

/** What is right in a value. */
export function inside(values: readonly Value[], at: number): number[] {
  const out: number[] = [];
  const end = values[at]?.next ?? 0;
  for (let i = at + 1; i < end; i = values[i]?.next ?? end) out.push(i);
  return out;
}

export const depthsOf = (values: readonly Value[]): number[] => {
  const out: number[] = [];
  values.forEach((one, i) => out.push(i === 0 ? 0 : (out[one.parent] ?? 0) + 1));
  return out;
};

/** How many levels are to be seen at first: as many as it stays easy to look
 * over. With one, every section is folded. */
export function openTo(values: readonly Value[]): number {
  const many: number[] = [];
  for (const depth of depthsOf(values)) many[depth] = (many[depth] ?? 0) + 1;
  let [lines, depth] = [many[1] ?? 0, 1];
  while (depth < many.length && lines + (many[depth + 1] ?? 0) <= FIRST) {
    lines += many[depth + 1] ?? 0;
    depth += 1;
  }
  return depth;
}

export const isDay = (text: string): boolean => {
  if (!/^\d{4}-\d\d-\d\d$/.test(text)) return false;
  const day = new Date(`${text}T00:00:00Z`);
  return !Number.isNaN(day.getTime()) && day.toISOString().startsWith(text);
};

/** What fits a value best. */
export function holdsOf({ what, text, locked }: Value): Setting['holds'] {
  if (locked || what === 'code') return 'code';
  if (what === 'bool' || what === 'number' || what === 'nothing') return what;
  if (isDay(text)) return 'date';
  if (/^#(?:[\da-f]{3}|[\da-f]{6}|[\da-f]{8})$/i.test(text)) return 'color';
  return text.includes('\n') || text.length > LONG ? 'long' : 'text';
}

/** Longer texts nearly always end with a line break. Nobody wants to see an empty
 * line for it, or to lose it by accident. */
const endsLine = (one: Pick<Value, 'what' | 'text'>): boolean => one.what === 'text' && one.text.endsWith('\n');

const YES = /^(?:true|yes|on)$/i;

const nameOf = (values: readonly Value[], at: number): string | number => {
  const one = values[at];
  if (!one) return '';
  if (typeof one.key === 'string') return one.key;
  if (one.what !== 'group') return one.key + 1;
  const called = inside(values, at).map((child) => values[child]).find((child) => typeof child?.key === 'string' && CALLED.includes(child.key) && child.what === 'text' && child.text !== '');
  return called && called.text.length <= 60 && !called.text.includes('\n') ? called.text : one.key + 1;
};

export interface Asked {
  values: readonly Value[];
  ids: readonly string[];
  /** Whether a section is open. */
  isOpen: (id: string, depth: number) => boolean;
  /** Only what has this in its name or in what it says. */
  find: string;
  /** Whether somebody may change something. */
  can: boolean;
}

export interface Rows {
  rows: Setting[];
  /** How many were found, if somebody looks for something. */
  found: number;
}

/** The lines to show, one after the other. */
export function rowsOf({ values, ids, isOpen, find, can }: Asked): Rows {
  const rows: Setting[] = [];
  const words = find.trim().toLowerCase();
  const hits = words ? hitsOf(values, words) : null;
  const add = (at: number, level: number, above: number, all: boolean) => {
    const one = values[at];
    if (!one || (hits && !all && !hits.kept.has(at))) return;
    if (!isIn(one)) {
      rows.push(leaf(values, ids, at, level, above));
      return;
    }
    // `tool › poetry` is one line, where nothing else is in `tool`.
    let [last, name, whole] = [at, nameOf(values, at), all || (hits?.named.has(at) ?? false)];
    for (;;) {
      const now = values[last];
      const child = values[last + 1];
      if (now?.what !== 'group' || !child || child.what !== 'group' || child.next !== now.next || typeof child.key !== 'string' || typeof now.key !== 'string') break;
      last += 1;
      name = `${name} › ${child.key}`;
      whole ||= hits?.named.has(last) ?? false;
    }
    const it = values[last];
    const id = ids[last] ?? '';
    const many = inside(values, last);
    const open = hits !== null || isOpen(id, level + 1);
    const place = rows.length;
    const asides = [it?.nth ? String(it.nth) : '', it?.what === 'list' || !open ? String(many.length) : '', sharedNote(values, at)];
    rows.push({ id, name, aside: asides.filter(Boolean).join(', ') || undefined, level, above, holds: 'section', value: '', on: open });
    if (!open) return;
    for (const child of many) add(child, level + 1, place, whole);
    if (it?.simple && can && !hits) rows.push({ id: `${id} +`, name: many.length + 1, level: level + 1, above: place, holds: 'add', value: values[many.at(-1) ?? -1]?.what ?? '' });
  };
  const root = values[0];
  if (!root) return { rows, found: 0 };
  if (!isIn(root)) {
    // One value, or nothing at all.
    if (root.what !== 'nothing' || root.text !== '') rows.push({ ...leaf(values, ids, 0, 0, -1), name: 'Value' });
    return { rows, found: 0 };
  }
  for (const child of inside(values, 0)) add(child, 0, -1, false);
  if (root.simple && can && !hits) rows.push({ id: `${ids[0]} +`, name: inside(values, 0).length + 1, level: 0, above: -1, holds: 'add', value: values.at(-1)?.what ?? '' });
  return { rows, found: hits?.many ?? 0 };
}

const sharedNote = (values: readonly Value[], at: number): string => (values[at]?.shared && !values[values[at]?.parent ?? 0]?.shared ? 'used in other places too' : '');

function leaf(values: readonly Value[], ids: readonly string[], at: number, level: number, above: number): Setting {
  const one = values[at] as Value;
  const holds = holdsOf(one);
  const asides = [one.nth && !values[one.parent]?.simple ? String(one.nth) : '', sharedNote(values, at)];
  return {
    id: ids[at] ?? '', name: nameOf(values, at), aside: asides.filter(Boolean).join(', ') || undefined, level, above, holds,
    value: holds === 'nothing' ? '' : endsLine(one) ? one.text.slice(0, -1) : one.text,
    on: holds === 'bool' ? YES.test(one.text) : undefined,
    not: one.locked || undefined,
    takes: values[one.parent]?.simple || undefined,
  };
}

function hitsOf(values: readonly Value[], words: string): { kept: Set<number>; named: Set<number>; many: number } {
  const [kept, named] = [new Set<number>(), new Set<number>()];
  let many = 0;
  values.forEach((one, at) => {
    if (at === 0) return;
    const name = String(nameOf(values, at)).toLowerCase().includes(words);
    if (!name && !(one.what !== 'group' && one.what !== 'list' && one.text.toLowerCase().includes(words))) return;
    many += 1;
    if (name) named.add(at);
    for (let now = at; now !== 0 && !kept.has(now); now = values[now]?.parent ?? 0) kept.add(now);
  });
  return { kept, named, many };
}

/** What somebody means with what they typed or pressed. */
export function meant({ what, text }: Pick<Value, 'what' | 'text'>, to: string | boolean): New {
  if (typeof to === 'boolean') return { kind: 'bool', on: to };
  if (what === 'text') return { kind: 'text', text: endsLine({ what, text }) && to !== '' ? `${to}\n` : to };
  return { kind: what === 'number' || what === 'date' ? 'written' : 'typed', text: to };
}
