import assert from 'node:assert/strict';
import { test } from 'node:test';
import { count, listed, quoted, readClock, size, wordsFor } from '../src/words.ts';

const NOW = Date.UTC(2026, 11, 24, 10, 40);
const HOUR = 3_600_000;
const utc = wordsFor({ now: () => NOW, timeZone: 'UTC', hour12: false });

test('says how long ago something was', () => {
  const said = [0, 3 / 60, 59 / 60, 5, 23.9, 24.5, 34, 35, 6 * 24, 8 * 24, 400 * 24].map((hours) => utc.ago(NOW - hours * HOUR));
  assert.deepEqual(said, ['just now', '3 min ago', '59 min ago', '5 h ago', '23 h ago', 'yesterday', 'yesterday', '2 days ago', '6 days ago', '16 Dec', '19 Nov 2025']);
});

test('says when something will be', () => {
  assert.deepEqual([0.5, 5, 30, 72].map((hours) => utc.ago(NOW + hours * HOUR)), ['in 30 min', 'in 5 h', 'tomorrow', 'in 3 days']);
});

test('reads the clock of the place someone is in', () => {
  const berlin = wordsFor({ now: () => NOW, timeZone: 'Europe/Berlin', hour12: false });
  assert.equal(berlin.clock(NOW), '11:40');
  assert.equal(berlin.heading(Date.UTC(2026, 11, 24, 23, 30)), 'Tomorrow');
  assert.equal(utc.heading(Date.UTC(2026, 11, 24, 23, 30)), 'Today');
  assert.equal(wordsFor({ now: () => NOW, timeZone: 'UTC', hour12: true }).clock(NOW + 5 * HOUR), '3:40 pm');
  assert.equal(utc.clock(Date.UTC(2026, 11, 24, 0, 5)), '0:05');
});

test('finds midnight on the days the clocks change', () => {
  const berlin = wordsFor({ now: () => NOW, timeZone: 'Europe/Berlin', hour12: false });
  // 29 March 2026 has 23 hours there, and 25 October has 25.
  for (const [day, midnight] of [[Date.UTC(2026, 2, 29), Date.UTC(2026, 2, 28, 23)], [Date.UTC(2026, 9, 25), Date.UTC(2026, 9, 24, 22)]] as const) {
    for (let hour = 0; hour < 21; hour++) assert.equal(berlin.midnight(day + hour * HOUR), midnight, `${hour} hours in`);
  }
  assert.equal(utc.midnight(NOW), Date.UTC(2026, 11, 24));
  assert.equal(berlin.midnight(midnightOf(NOW)), midnightOf(NOW));
});
const midnightOf = (at: number) => wordsFor({ now: () => NOW, timeZone: 'Europe/Berlin' }).midnight(at);

test('a day without a time is the same day everywhere', () => {
  for (const timeZone of ['UTC', 'Europe/Berlin', 'America/Los_Angeles', 'Pacific/Kiritimati', 'Pacific/Pago_Pago']) {
    const words = wordsFor({ now: () => NOW, timeZone, hour12: false });
    for (const date of ['2026-12-24', '2026-03-29', '2026-11-01', '2024-02-29']) {
      const at = words.fromDate(date);
      assert.ok(at !== null, `${date} in ${timeZone}`);
      assert.equal(words.date(at), date, timeZone);
      assert.equal(words.midnight(at), at, `${date} in ${timeZone} starts at midnight`);
    }
  }
  assert.deepEqual(['2026-13-01', 'soon', '2026-02-30', ''].map(utc.fromDate), [null, null, null, null]);
});

test('reads a time however it was typed', () => {
  const typed: [string, number | null][] = [['9', 540], ['9:30', 570], ['930', 570], ['15.30', 930], ['3pm', 900], ['3:30 PM', 930], ['12am', 0], ['12pm', 720], ['0:05', 5], ['25', null], ['9:75', null], ['13pm', null], ['soon', null], ['', null]];
  for (const [text, minutes] of typed) assert.equal(readClock(text), minutes, `"${text}"`);
});

test('says sizes, counts and names', () => {
  assert.deepEqual([0, 999, 1000, 8_400_000, 9_960_000, 41_200_000_000].map(size), ['0 B', '999 B', '1.0 KB', '8.4 MB', '10 MB', '41 GB']);
  assert.deepEqual([count(1, 'thing'), count(50_000, 'thing'), count(2, 'reply', 'replies')], ['1 thing', '50,000 things', '2 replies']);
  assert.equal(listed(['Dana', 'Sam']), 'Dana and Sam');
  assert.equal(listed(['a', 'b', 'c', 'd', 'e'], { most: 4 }), 'a, b, and 3 others');
  assert.equal(listed(['Dana', 'Lee'], { or: true }), 'Dana or Lee');
});

test('quotes a path so a shell reads it as one word', () => {
  assert.equal(quoted('/projects/api'), '/projects/api');
  assert.equal(quoted('/projects/a "b" $c'), '"/projects/a \\"b\\" \\$c"');
});
