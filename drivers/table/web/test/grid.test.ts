import assert from 'node:assert/strict';
import { test } from 'node:test';
import { linesOf } from '../src/lines.ts';
import { block, move, one, type Room, type Selection, walk } from '../src/select.ts';

const NONE = new Set<string>();
const drawn = (lines: ReturnType<typeof linesOf>) => lines.all.map((line) => (line.is === 'row' ? `${'  '.repeat(line.depth)}${line.id}${line.has ? (line.open ? ' v' : ' >') : ''}` : line.is === 'group' ? `[${lines.groups[line.group]?.name}]` : '+'));

test('subtasks stand under their task once it is open', () => {
  const looked = { order: ['a', 'b'], under: { a: ['a1', 'a2'], a1: ['deep'] } };
  assert.deepEqual(drawn(linesOf(looked, NONE, NONE, true)), ['a >', 'b', '+']);
  const lines = linesOf(looked, new Set(['a', 'a1']), NONE, false);
  assert.deepEqual(drawn(lines), ['a v', '  a1 v', '    deep', '  a2', 'b']);
  assert.equal(lines.at.get('b'), 4);
});

test('groups have their rows, also those that are folded or empty', () => {
  const group = (name: string, rows: number) => ({ value: name, name, count: rows + 5, rows });
  const looked = { order: ['a', 'b', 'c'], groups: [group('To do', 2), group('Doing', 0), group('Done', 1)] };
  assert.deepEqual(drawn(linesOf(looked, NONE, NONE, true)), ['[To do]', 'a', 'b', '+', '[Doing]', '+', '[Done]', 'c', '+']);
  assert.deepEqual(drawn(linesOf(looked, NONE, new Set(['To do']), false)), ['[To do]', '[Doing]', '[Done]', 'c']);
});

test('a row that is inside itself does not hang the screen', () => {
  assert.deepEqual(drawn(linesOf({ order: ['a'], under: { a: ['b'], b: ['a'] } }, new Set(['a', 'b']), NONE, false)), ['a v', '  b v']);
});

test('a hundred thousand rows in no time', () => {
  const order = Array.from({ length: 100_000 }, (_, i) => `row${i}`);
  // Processor time, because the clock says little on a busy computer.
  const start = process.cpuUsage();
  const lines = linesOf({ order }, NONE, NONE, true);
  const used = process.cpuUsage(start).user / 1000;
  assert.equal(lines.at.get('row99999'), 99_999);
  assert.ok(used < 300, `${used} ms`);
});

/** Ten lines and four columns. Lines 0 and 5 are the heads of groups. */
const ROOM: Room = { lines: 10, columns: 4, cells: (line) => line !== 0 && line !== 5, page: 4 };
const at = ({ from, to }: Selection) => `${from.line}:${from.column}${from.line === to.line && from.column === to.column ? '' : `-${to.line}:${to.column}`}`;

test('arrows step over what is no row, and stop at the edges', () => {
  const go = (from: Selection, ...steps: Parameters<typeof move>[1][]) => at(steps.reduce((now, step) => move(now, step, false, ROOM), from));
  assert.equal(go(one(4, 1), 'down'), '6:1');
  assert.equal(go(one(6, 1), 'up'), '4:1');
  assert.equal(go(one(1, 0), 'up', 'left'), '1:0');
  assert.equal(go(one(9, 3), 'down', 'right'), '9:3');
  assert.equal(go(one(4, 1), 'top', 'home'), '1:0');
  assert.equal(go(one(4, 1), 'bottom', 'end'), '9:3');
  assert.equal(go(one(9, 1), 'page_up'), '6:1');
  assert.equal(go(one(1, 1), 'page_down'), '4:1');
});

test('with Shift the block grows from where it began', () => {
  const grown = move(move(one(4, 1), 'down', true, ROOM), 'right', true, ROOM);
  assert.equal(at(grown), '4:1-6:2');
  assert.deepEqual(block(move(grown, 'top', true, ROOM)), { top: 1, bottom: 4, left: 1, right: 2 });
  assert.equal(at(move(grown, 'down', false, ROOM)), '6:1');
});

test('Enter and Tab go around in a block, and on from a single cell', () => {
  assert.equal(at(walk(one(4, 1), 'enter', false, ROOM)), '6:1');
  assert.equal(at(walk(one(4, 1), 'tab', true, ROOM)), '4:0');
  const around = (key: 'enter' | 'tab', back = false) => {
    let now: Selection = { from: { line: 4, column: 1 }, to: { line: 6, column: 2 } };
    return Array.from({ length: 4 }, () => {
      now = walk(now, key, back, ROOM);
      assert.deepEqual(block(now), { top: 4, bottom: 6, left: 1, right: 2 }, 'the block stays');
      return `${now.from.line}:${now.from.column}`;
    });
  };
  assert.deepEqual(around('enter'), ['6:1', '4:2', '6:2', '4:1']);
  assert.deepEqual(around('tab'), ['4:2', '6:1', '6:2', '4:1']);
  assert.deepEqual(around('tab', true), ['6:2', '6:1', '4:2', '4:1']);
});
