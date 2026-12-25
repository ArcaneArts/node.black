import type { Entry, NodeRecord } from '@node-black/client';
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { DAY, HOUR, toLocal, zoneClock } from '../src/days.ts';
import { colored, daysOf, isLong, named, place, row } from '../src/events.ts';

const table = { ref: 'node:plan', name: 'plan' } as unknown as Entry;
const HOME = 'node:plan#row/r1';
const zone = zoneClock('Europe/Amsterdam');
const record = (fields: Record<string, unknown>) => ({ kind: 'row', id: 'r1', fields }) as unknown as NodeRecord;

test('a row with a day is drawn lightly, for the whole day, and opens where it lives', () => {
  const one = row(record({ what: 'Paint', on: '2026-12-24' }), HOME, { title: 'what', start: 'on' }, table, 'pink', zone);
  assert.ok(one);
  assert.deepEqual([one.title, one.days, one.light, one.moves, one.home], ['Paint', true, true, false, HOME]);
  assert.equal(toLocal(one.from), '2026-12-24T00:00');
  assert.equal(one.to - one.from, DAY);
});

test('a task with a time is on the clock of whoever looks, and says when it is done', () => {
  const due = Date.UTC(2026, 11, 24, 9);
  const one = row(record({ title: 'Call', due, ready: true }), HOME, { title: 'title', due: 'due', done: 'ready' }, table, 'pink', zone);
  assert.deepEqual([one && toLocal(one.from), one?.done, one?.days], ['2026-12-24T10:00', true, false]);
});

test('a row without a date, or with nonsense in it, is not in the calendar', () => {
  assert.equal(row(record({ what: 'Someday' }), HOME, { title: 'what', start: 'on' }, table, 'pink', zone), null);
  assert.equal(row(record({ what: 'Odd', on: 'soon' }), HOME, { title: 'what', start: 'on' }, table, 'pink', zone), null);
});

test('what ends at midnight is not on the next day, and a night in which clocks go back has no minus', () => {
  const at = (start: number, end: number) => place({ id: 'a', title: 'A', start, end, busy: true }, table, 'blue', zone, true);
  const evening = at(Date.UTC(2026, 11, 24, 20), Date.UTC(2026, 11, 24, 23));
  assert.deepEqual(daysOf(evening).map((day) => day * DAY), [Date.UTC(2026, 11, 24), Date.UTC(2026, 11, 24)]);
  const back = at(Date.UTC(2026, 9, 25, 0, 30), Date.UTC(2026, 9, 25, 1, 10));
  assert.ok(back.to >= back.from);
  assert.equal(isLong(at(Date.UTC(2026, 11, 24, 8), Date.UTC(2026, 11, 24, 8) + 25 * HOUR)), true);
});

test('calendars with the same name say where they are, and no more than it takes', () => {
  const at = (ref: string, name: string, ...above: string[]) => ({ ref, name, above: above.map((one) => ({ ref: `node:${one}`, name: one.split('.').at(-1) ?? one })) }) as unknown as Entry;
  const names = (...all: Entry[]) => named(all, 'sam').map((one) => one.name);
  assert.deepEqual(names(at('node:1', 'calendar', 'top', 'users', 'sam'), at('node:2', 'calendar', 'top', 'company'), at('node:3', 'boats', 'top')), ['yours / calendar', 'company / calendar', 'boats']);
  // Only the last folder is the same, so the one before it helps.
  assert.deepEqual(names(at('node:1', 'Plan', 'top', 'web', 'a.docs'), at('node:2', 'plan', 'top', 'shop', 'b.docs')), ['web / docs / Plan', 'shop / docs / plan']);
  assert.deepEqual(names(at('node:1', 'calendar'), at('node:2', 'calendar', 'top')), ['shared with you / calendar', 'top / calendar']);
});

test('a calendar keeps its color when others come and go by name', () => {
  const at = (ref: string, made: number) => ({ ref: `node:${ref}`, made }) as Pick<Entry, 'ref' | 'made'>;
  const colors = ['red', 'green', 'blue', 'pink'];
  const before = colored([at('home', 1), at('boats', 2), at('launch', 3)], colors);
  assert.equal(new Set(before.values()).size, 3, 'each has its own');
  const after = colored([at('newest', 4), at('launch', 3), at('boats', 2), at('home', 1)], colors);
  for (const [ref, color] of before) assert.equal(after.get(ref), color);
  assert.equal(new Set(after.values()).size, 4);
  assert.equal(colored([at('a', 1), at('b', 2), at('c', 3), at('d', 4), at('e', 5)], colors).size, 5, 'more calendars than colors');
});
