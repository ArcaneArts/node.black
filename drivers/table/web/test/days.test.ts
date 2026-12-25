import assert from 'node:assert/strict';
import { test } from 'node:test';
import { dateOf, monthOf, movedBy, onDays, plus, pulled, spanOf, turned } from '../src/days.ts';
import type { Field, Row } from '../src/model.ts';
import { wordsFor } from '../../../../packages/ui/src/words.ts';

const words = wordsFor({ now: () => 0, hour12: false });
const field = (id: string, more: Partial<Field> = {}): Field => ({ id, name: id, type: 'date', options: [], main: false, time: false, range: false, ...more }) as Field;
const DUE = field('due');
const row = (due: unknown, end?: unknown): Row => ({ id: 'r', values: { due, ...(end !== undefined && { due__end: end }) } });
const here = (y: number, m: number, d: number, h = 0) => new Date(y, m - 1, d, h).getTime();

test('a month is six weeks from a Monday', () => {
  const { first, days } = monthOf('2026-12-24');
  assert.deepEqual([first, days[0], days[1], days.at(-1), days.length], ['2026-12-01', '2026-11-30', '2026-12-01', '2027-01-10', 42]);
  assert.deepEqual([turned('2026-12-01', 1), turned('2026-01-01', -1), plus('2028-02-28', 1)], ['2027-01-01', '2025-12-01', '2028-02-29']);
});

test('a row is on every day it touches, and not on the one that begins when it ends', () => {
  const span = (one: Row) => { const it = spanOf(one, DUE, words); return it && [it.from, it.to]; };
  assert.deepEqual(span(row('2026-12-24')), ['2026-12-24', '2026-12-24']);
  assert.deepEqual(span(row('2026-12-24', '2026-12-26')), ['2026-12-24', '2026-12-26']);
  assert.deepEqual(span(row(here(2026, 12, 24, 20), here(2026, 12, 25))), ['2026-12-24', '2026-12-24']);
  assert.deepEqual(span(row(here(2026, 12, 24, 20), here(2026, 12, 25, 1))), ['2026-12-24', '2026-12-25']);
  assert.equal(span(row('soon')), undefined);
  assert.equal(span(row(null)), undefined);
  const days = monthOf('2026-12-01').days;
  const on = onDays([row('2026-12-24', '2026-12-26'), row('2026-11-01', '2026-11-30'), row('2026-12-24')].map((one) => spanOf(one, DUE, words)!), days);
  assert.deepEqual(['2026-11-30', '2026-12-24', '2026-12-26', '2026-12-27'].map((day) => on.get(day)?.length), [1, 2, 1, 0]);
  assert.equal(on.get('2026-12-24')?.[0]?.to, '2026-12-26', 'what lasts longer comes first');
});

test('moving keeps the length and the hour, also when the clocks change', () => {
  assert.equal(movedBy(row('2026-12-30'), DUE, 3), '2027-01-02');
  assert.deepEqual(movedBy(row('2026-12-24', '2026-12-26'), DUE, -1), { start: '2026-12-23', end: '2026-12-25' });
  for (const [m, d] of [[3, 7], [3, 28], [10, 24], [10, 31]] as const) assert.equal(movedBy(row(here(2026, m, d, 15)), DUE, 2), here(2026, m, d + 2, 15));
});

test('an end is pulled, and stops at the other one', () => {
  const one = row('2026-12-24', '2026-12-26');
  assert.deepEqual(pulled(one, DUE, 'end', 2), { start: '2026-12-24', end: '2026-12-28' });
  assert.deepEqual(pulled(one, DUE, 'start', 1), { start: '2026-12-25', end: '2026-12-26' });
  assert.deepEqual(pulled(one, DUE, 'end', -9), { start: '2026-12-24', end: '2026-12-24' });
  assert.deepEqual(pulled(row('2026-12-24'), DUE, 'end', 2), { start: '2026-12-24', end: '2026-12-26' });
});

test('a view goes by its own date, or by the one that counts', () => {
  const all = [field('made'), field('due', { main: true })];
  assert.deepEqual([dateOf(all, 'made')?.id, dateOf(all, undefined)?.id, dateOf(all, 'gone')?.id, dateOf([], 'x')], ['made', 'due', 'due', undefined]);
});
