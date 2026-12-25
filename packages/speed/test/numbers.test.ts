import assert from 'node:assert/strict';
import { test } from 'node:test';
import { at, over, type Row, shown, table } from '../src/numbers.ts';
import { page } from '../src/page.ts';

const row = (more: Partial<Row>): Row => ({ what: 'Open it', size: '10 files', who: 'Dana', limit: 'press', times: [], ...more });

test('the usual time and the slowest one in a hundred', () => {
  const times = Array.from({ length: 200 }, (_, n) => 200 - n);
  assert.equal(at(times, 0.5), 100);
  assert.equal(at(times, 0.99), 198);
  // Of a few, the slowest is the slowest there was.
  assert.equal(at([5, 1, 9], 0.99), 9);
  assert.equal(at([], 0.5), undefined);
});

test('times are shown the way people say them', () => {
  assert.deepEqual([0.42, 12.4, 999, 1234, 65_400].map(shown), ['0.4 ms', '12 ms', '999 ms', '1.2 s', '65 s']);
});

test('what is too slow says so, and what failed is not left out', () => {
  assert.equal(over(row({ times: [50] })), 0.5);
  assert.equal(over(row({ times: [500], limit: 'open' })), 0.5);
  const all = table([row({ times: [450] }), row({ times: [150] }), row({ times: [9] }), row({ failed: 'no | access' })]);
  assert.match(all, /450 ms \| 450 ms \| of 1 \| \*\*much too slow\*\*/);
  assert.match(all, /150 ms \| of 1 \| too slow/);
  assert.match(all, /9\.0 ms \| of 1 \| {2}\|/);
  assert.match(all, /failed: no \/ access/);
});

test('a page has one line for everybody, and says what is too slow', () => {
  const linux = [row({ times: [10], first: 50 }), row({ who: 'Vera', times: [300] }), row({ what: 'Fifty people: search', who: 'All of them', times: [5] })];
  const lines = page([linux, [row({ times: [20] })]]).split('\n');
  assert.equal(lines.length, 4);
  assert.equal(lines[2], '| Open it | 10 files | 10 ms / 10 ms / 50 ms | **300 ms / 300 ms** |  | 20 ms / 20 ms |  |  |');
  assert.match(lines[3] ?? '', /Fifty people: search \| 10 files \| 5\.0 ms/);
});
