import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type Known, readQuick } from '../src/quick.ts';

/** Noon on Thursday, 24 December 2026. */
const NOW = new Date(2026, 11, 24, 12).getTime();
const KNOWN: Known = {
  now: NOW,
  people: [{ id: 'dana', name: 'Dana' }, { id: 'sam', name: 'Sam Okafor' }, { id: 'sami', name: 'Samira' }, { id: 'zoe', name: 'Zoë' }],
  choices: [{ field: 'priority', id: 'urgent', name: 'Urgent' }, { field: 'priority', id: 'high', name: 'High' }, { field: 'status', id: 'to_do', name: 'To do' }],
  labels: [{ field: 'tags', id: 'harbor', name: 'Harbor' }, { field: 'tags', id: 'big_boat', name: 'Big boat' }],
  dates: true,
  times: true,
};
const read = (text: string, known = KNOWN, not?: ReadonlySet<string>) => {
  const { title, marks } = readQuick(text, known, not);
  return [title, ...marks.map((one) => (one.is === 'date' ? `${one.day}${one.time === undefined ? '' : ` ${one.time / 60}`}` : one.id))];
};

test('a task with a day, a person and a priority', () => {
  assert.deepEqual(read('Call Noor tomorrow @dana !high'), ['Call Noor', '2026-12-25', 'dana', 'high']);
  assert.deepEqual(read('tomorrow 3pm Call Noor #harbor'), ['Call Noor', '2026-12-25 15', 'harbor']);
  assert.deepEqual(read('Paint the hull'), ['Paint the hull']);
});

test('the ways people write a day', () => {
  for (const [text, day] of [
    ['today', '2026-12-24'], ['the day after tomorrow', '2026-12-26'], ['day after tomorrow', '2026-12-26'], ['fri', '2026-12-25'], ['on Thursday', '2026-12-31'], ['next monday', '2026-12-28'],
    ['next week', '2026-12-31'], ['in 3 days', '2026-12-27'], ['in a month', '2027-01-24'], ['24 dec', '2026-12-24'],
    ['1 Jan', '2027-01-01'], ['Jan 1st, 2028', '2028-01-01'], ['1.2.', '2027-02-01'], ['24.12.2027', '2027-12-24'],
    ['2027-03-04', '2027-03-04'], ['tonight at 20:30', '2026-12-24 20.5'], ['9am', '2026-12-25 9'], ['at 13:00', '2026-12-24 13'],
  ] as const) {
    assert.deepEqual(read(`Row ${text}`), ['Row', day], text);
    assert.deepEqual(read(`${text} row`), ['row', day], text);
  }
  assert.deepEqual(readQuick('x in 1 month', { ...KNOWN, now: new Date(2027, 0, 31).getTime() }).marks[0], { is: 'date', from: 2, to: 12, day: '2027-02-28' });
});

test('words that only look like something stay in the name', () => {
  for (const text of ['Buy 2 marches', 'Maybe later', 'Fix sunset', 'Version 1.2.3', 'Mail dana@example.org', 'C# and !important things', 'Write chapter 24', '31 feb', 'Meet at 25:00', 'See /today/list', 'Ask @nobody #nothing', 'Really?!']) {
    assert.deepEqual(read(text), [text]);
  }
});

test('the last of two days is the one that is meant', () => {
  assert.deepEqual(read('Prepare the friday meeting tomorrow'), ['Prepare the friday meeting', '2026-12-25']);
});

test('people by a first name, a whole name and without marks', () => {
  assert.deepEqual(read('x @sam y'), ['x y', 'sam']);
  assert.deepEqual(read('x @Sam Okafor y'), ['x y', 'sam']);
  assert.deepEqual(read('x @samir @zoe'), ['x', 'sami', 'zoe']);
  assert.deepEqual(read('x @dana @dana'), ['x @dana', 'dana']);
  assert.deepEqual(read('x #big boat!'), ['x!', 'big_boat']);
  assert.deepEqual(read('x !h !u'), ['x !u', 'high']);
});

test('somebody can say no', () => {
  const [, ...marks] = read('Watch Friday @dana', KNOWN, new Set(['Friday']));
  assert.deepEqual(marks, ['dana']);
  assert.equal(read('Watch Friday @dana', KNOWN, new Set(['Friday']))[0], 'Watch Friday');
});

test('a table without a date or a time', () => {
  assert.deepEqual(read('Call tomorrow', { ...KNOWN, dates: false }), ['Call tomorrow']);
  assert.deepEqual(read('Call tomorrow 3pm', { ...KNOWN, times: false }), ['Call', '2026-12-25']);
});

test('long and odd texts are quick to read', () => {
  const start = process.cpuUsage();
  for (const text of ['in '.repeat(3000), '@'.repeat(5000), 'a '.repeat(5000), '1.'.repeat(5000), 'next '.repeat(2000) + 'mon']) readQuick(text, KNOWN);
  const used = process.cpuUsage(start).user / 1000;
  assert.ok(used < 500, `${used} ms`);
});
