import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Entry } from '@node-black/client';
import { addMonths, DAY, fromDate, HOUR, monthOf, toDate, toLocal, weekday, weekNumber, weekOf, zoneClock } from '../src/days.ts';
import { place, type Placed } from '../src/events.ts';
import { fitBars, layBars, layDay, opensAt } from '../src/layout.ts';

const calendar = { ref: 'node:k29x' } as Partial<Entry> as Entry;
const today = fromDate('2026-12-24');
const amsterdam = zoneClock('Europe/Amsterdam');

/** From one hour of a day to another, which may be on a later day. */
const at = (id: string, from: number, to: number, day = today): Placed => ({
  uid: id, title: id, from: day * DAY + from * HOUR, to: day * DAY + to * HOUR, days: false, tint: 'blue', light: false, calendar, moves: true,
  seen: { id, title: id, start: 0, end: 0, busy: true },
});

/** The same every time. */
function chance(seed: number) {
  let n = seed + 1;
  return (most: number) => {
    n = (Math.imul(n, 1_103_515_245) + 12_345) >>> 0;
    return (n >>> 8) % most;
  };
}

test('days and weeks', () => {
  assert.equal(toDate(today), '2026-12-24');
  assert.equal(weekday(today), 3);
  assert.equal(toDate(weekOf(today)), '2026-12-21');
  assert.equal(toDate(weekOf(today, 6)), '2026-12-20');
  assert.deepEqual(['2026-12-28', '2027-01-03', '2027-01-04', '2021-01-03'].map((d) => weekNumber(fromDate(d))), [53, 53, 1, 53]);
  assert.equal(toDate(addMonths(fromDate('2026-12-31'), 2)), '2027-02-01');
  assert.equal(toDate(monthOf(fromDate('1969-07-20'))), '1969-07-01');
});

test('clocks in a zone, also when they change', () => {
  const said = (clock: string) => new Date(amsterdam.toMoment(Date.parse(`${clock}Z`))).toISOString();
  assert.equal(said('2026-12-24T09:30'), '2026-12-24T08:30:00.000Z');
  // The same choices as the driver makes.
  assert.equal(said('2026-03-29T02:30'), '2026-03-29T01:30:00.000Z');
  assert.equal(said('2026-10-25T02:30'), '2026-10-25T00:30:00.000Z');
  assert.equal(toLocal(amsterdam.toClock(Date.parse('2026-03-29T01:30:00Z'))), '2026-03-29T03:30');
  for (const name of ['Europe/Amsterdam', 'America/New_York', 'Australia/Lord_Howe', 'Asia/Kathmandu', 'America/Santiago']) {
    const zone = zoneClock(name);
    for (let moment = Date.parse('2026-01-01T00:00Z'); moment < Date.parse('2027-01-01T00:00Z'); moment += 7 * HOUR) {
      const again = zone.toMoment(zone.toClock(moment));
      assert.ok(again === moment || moment - again <= HOUR && moment > again, `${name} ${new Date(moment).toISOString()}`);
    }
  }
});

test('what does not overlap takes the whole width', () => {
  const blocks = layDay([at('b', 11, 12), at('a', 9, 10), at('c', 10, 11)], today);
  assert.deepEqual(blocks.map((b) => [b.one.uid, b.left, b.width]), [['a', 0, 1], ['c', 0, 1], ['b', 0, 1]]);
});

test('what overlaps stands side by side, and uses the room there is', () => {
  const blocks = layDay([at('long', 9, 13), at('x', 9, 10), at('y', 9, 10), at('late', 11, 12), at('alone', 15, 16)], today);
  const of = Object.fromEntries(blocks.map((b) => [b.one.uid, [Math.round(b.left * 3), Math.round(b.width * 3)]]));
  assert.deepEqual(of, { long: [0, 1], x: [1, 1], y: [2, 1], late: [1, 2], alone: [0, 3] });
});

test('nothing ever covers anything, whatever the day looks like', () => {
  for (let seed = 0; seed < 400; seed += 1) {
    const next = chance(seed);
    const all = Array.from({ length: 1 + next(25) }, (_, i) => {
      const from = next(96) / 4 - 2;
      return at(`e${i}`, from, from + next(20) / 4);
    });
    const blocks = layDay(all, today);
    for (const a of blocks) {
      assert.ok(a.left >= 0 && a.left + a.width <= 1.000001 && a.bottom <= 1440 && a.top >= 0 && a.bottom > a.top);
      for (const b of blocks) {
        if (a === b || a.bottom <= b.top || b.bottom <= a.top) continue;
        assert.ok(a.left + a.width <= b.left + 1e-9 || b.left + b.width <= a.left + 1e-9, `${seed}: ${a.one.uid} covers ${b.one.uid}`);
      }
    }
    const turned = layDay([...all].reverse(), today);
    assert.deepEqual(turned, blocks, 'the order they arrive in shows');
  }
});

test('bars over days keep their line and never cross', () => {
  for (let seed = 0; seed < 300; seed += 1) {
    const next = chance(seed);
    const all = Array.from({ length: next(18) }, (_, i) => {
      const from = next(12) - 3;
      return at(`e${i}`, 0, 24 * (1 + next(6)), today + from);
    });
    const bars = layBars(all, today, 7);
    const taken = new Set<string>();
    for (const bar of bars) {
      for (let day = bar.from; day < bar.from + bar.long; day += 1) {
        assert.ok(day >= 0 && day < 7);
        assert.ok(!taken.has(`${bar.row}/${day}`), `${seed}: two on one line`);
        taken.add(`${bar.row}/${day}`);
      }
    }
    // What does not fit is counted, and nothing is both shown and counted.
    const { shown, more } = fitBars(bars, 7, 3);
    for (let day = 0; day < 7; day += 1) {
      const on = (list: typeof bars) => list.filter((bar) => bar.from <= day && day < bar.from + bar.long);
      assert.equal(on(shown).length + more[day]!, on(bars).length);
      assert.ok(on(shown).every((bar) => bar.row < (more[day]! > 0 ? 2 : 3)));
    }
  }
});

test('something that ends at midnight is not on the next day', () => {
  assert.equal(layDay([at('party', 20, 24)], today + 1).length, 0);
  assert.equal(layBars([at('party', 20, 24)], today + 1, 1).length, 0);
  const night = layDay([at('night', 23, 31)], today + 1);
  assert.deepEqual([night[0]!.top, night[0]!.bottom, night[0]!.before], [0, 420, true]);
});

test('whole days are the same days everywhere', () => {
  const seen = { id: 'x', title: 'Fair', start: '2026-12-24', end: '2026-12-26', busy: false };
  for (const name of ['Pacific/Kiritimati', 'America/Los_Angeles']) {
    const one = place(seen, calendar, 'teal', zoneClock(name), true);
    assert.deepEqual([one.from / DAY, one.to / DAY], [today, today + 3]);
  }
});

test('days open at the hour before now, and at night with the morning', () => {
  const top = (hours: number, day = today - 3) => opensAt(today * DAY + hours * HOUR, day, 7);
  assert.deepEqual([0.5, 5.9, 6, 10, 23].map((hours) => top(hours)), [7.5, 7.5, 4.5, 8.5, 21.5]);
  // The weeks before and after this one.
  assert.deepEqual([top(15, today + 1), top(15, today - 7)], [7.5, 7.5]);
});
