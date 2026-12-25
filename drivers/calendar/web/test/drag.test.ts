import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Entry } from '@node-black/client';
import { DAY, fromDate, HOUR, MINUTE } from '../src/days.ts';
import type { Placed } from '../src/events.ts';
import { drag, nudge, type Spot } from '../src/grid/drag.ts';

const thursday = fromDate('2026-12-24');
const spot = (hour: number | null, day = thursday): Spot => ({ day, minute: hour === null ? null : hour * 60 });
const event = (from: number, to: number, days = false): Placed => ({
  uid: 'a', title: 'A', from: thursday * DAY + from * HOUR, to: thursday * DAY + to * HOUR, days, tint: 'blue', light: false, moves: true, calendar: {} as Entry,
  seen: { id: 'a', title: 'A', start: 0, end: 0, busy: true },
});
/** Hours since Thursday began. */
const hours = ({ from, to, days }: { from: number; to: number; days: boolean }) => [(from - thursday * DAY) / HOUR, (to - thursday * DAY) / HOUR, days];

test('making something covers what the pointer passed, both ways', () => {
  assert.deepEqual(hours(drag('make', null, spot(9.1), spot(10.6))), [9, 10.75, false]);
  assert.deepEqual(hours(drag('make', null, spot(10.6), spot(9.1))), [9, 10.75, false]);
  assert.deepEqual(hours(drag('make', null, spot(9.1), spot(9.12))), [9, 9.25, false]);
  // Over midnight, and over whole days.
  assert.deepEqual(hours(drag('make', null, spot(22), spot(2, thursday + 1))), [22, 26, false]);
  assert.deepEqual(hours(drag('make', null, spot(null, thursday + 2), spot(null))), [0, 72, true]);
});

test('moving keeps the length and holds it where it was taken', () => {
  const one = event(9, 10.5);
  assert.deepEqual(hours(drag('move', one, spot(10), spot(12, thursday + 1))), [35, 36.5, false]);
  assert.deepEqual(hours(drag('move', one, spot(10), spot(10.1))), [9, 10.5, false]);
  // Something at an odd time lands on a quarter.
  assert.deepEqual(hours(drag('move', event(9 + 5 / 60, 10), spot(9.5), spot(10.5))), [10, 10 + 55 / 60, false]);
});

test('up to the whole days and down again', () => {
  assert.deepEqual(hours(drag('move', event(9, 10), spot(9.5), spot(null, thursday + 1))), [24, 48, true]);
  assert.deepEqual(hours(drag('move', event(0, 48, true), spot(null), spot(14.1, thursday + 1))), [38, 39, false]);
  assert.deepEqual(hours(drag('move', event(0, 48, true), spot(null, thursday + 1), spot(null, thursday + 3))), [48, 96, true]);
});

test('stretching never turns something inside out', () => {
  const one = event(9, 10);
  assert.deepEqual(hours(drag('end', one, spot(10), spot(11.4))), [9, 11.5, false]);
  assert.deepEqual(hours(drag('end', one, spot(10), spot(3))), [9, 9.25, false]);
  assert.deepEqual(hours(drag('end', one, spot(10), spot(2, thursday + 1))), [9, 26, false]);
  assert.deepEqual(hours(drag('start', one, spot(9), spot(20))), [9.75, 10, false]);
  assert.deepEqual(hours(drag('end', event(0, 24, true), spot(null), spot(null, thursday + 2))), [0, 72, true]);
  assert.deepEqual(hours(drag('end', event(0, 24, true), spot(null), spot(null, thursday - 2))), [0, 24, true]);
});

test('the arrow keys do the same without a pointer', () => {
  const key = (name: string, shiftKey = false) => ({ key: name, altKey: true, shiftKey });
  assert.deepEqual(hours(nudge(key('ArrowDown'), event(9, 10))!), [9.25, 10.25, false]);
  assert.deepEqual(hours(nudge(key('ArrowRight'), event(9, 10))!), [33, 34, false]);
  assert.deepEqual(hours(nudge(key('ArrowDown', true), event(9, 10))!), [9, 10.25, false]);
  assert.equal(nudge(key('ArrowUp', true), event(9, 9.25)), null);
  assert.equal(nudge(key('ArrowDown'), event(0, 24, true)), null);
  assert.equal(nudge({ key: 'ArrowDown', altKey: false, shiftKey: false }, event(9, 10)), null);
  assert.equal(nudge(key('ArrowDown'), { ...event(9, 10), moves: false }), null);
  assert.equal(MINUTE * 60, HOUR);
});
