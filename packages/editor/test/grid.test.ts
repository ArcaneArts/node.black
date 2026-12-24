import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addColumn, addRow, type Change, fill, type Grid, gridOf, moveColumn, moveRow, removeColumn, removeRow, setAlign, setCell, written } from '../src/markdown/grid.ts';

const grid = (source: string): Grid => {
  const found = gridOf(source);
  assert.ok(found);
  return found;
};
const after = (source: string, change: (grid: Grid) => Change[]) =>
  change(grid(source)).toSorted((a, b) => b.from - a.from).reduce((text, { from, to, insert }) => text.slice(0, from) + insert + text.slice(to), source);

const LINED = '| Boat  | People |\n| :---- | -----: |\n| Small |      4 |';
const TIGHT = 'a|b\n-|-\nc|d\\|e';

test('a table is read as rows of cells', () => {
  assert.deepEqual(grid(LINED).rows.map((row) => row.cells.map((cell) => cell.text)), [['Boat', 'People'], ['Small', '4']]);
  assert.deepEqual(grid(LINED).align, ['left', 'right']);
  assert.deepEqual(grid(TIGHT).rows.map((row) => row.cells.map((cell) => cell.text)), [['a', 'b'], ['c', 'd\\|e']]);
  assert.deepEqual(grid('| a |  | c |\n|-|-|-|\n> | d |').rows.map((row) => row.cells.map((cell) => cell.text)), [['a', '', 'c'], ['d']]);
});

test('a new word in a cell changes only that cell, and keeps lined up columns lined up', () => {
  assert.equal(after(LINED, (one) => setCell(one, 1, 0, 'Big')), '| Boat  | People |\n| :---- | -----: |\n| Big   |      4 |');
  assert.equal(after(LINED, (one) => setCell(one, 1, 1, '12')), '| Boat  | People |\n| :---- | -----: |\n| Small |     12 |');
  assert.equal(after(LINED, (one) => setCell(one, 1, 0, 'Enormous')), '| Boat  | People |\n| :---- | -----: |\n| Enormous |      4 |');
  assert.equal(after(TIGHT, (one) => setCell(one, 1, 0, 'cc')), 'a|b\n-|-\ncc|d\\|e');
  assert.equal(after('|a|b|\n|-|-|\n|c|', (one) => setCell(one, 1, 1, 'x')), '|a|b|\n|-|-|\n|c| x |');
  assert.equal(after('| a |\n| - |\n|   |', (one) => setCell(one, 1, 0, 'x')), '| a |\n| - |\n| x |');
});

test('rows and columns come, go and move', () => {
  assert.equal(after(LINED, (one) => addRow(one, 1)), `${LINED}\n|       |        |`);
  assert.equal(after(LINED, (one) => removeRow(one, 1)), '| Boat  | People |\n| :---- | -----: |');
  assert.equal(after(LINED, (one) => removeRow(one, 0)), '| Small |      4 |\n| :---- | -----: |');
  assert.equal(after(LINED, (one) => moveRow(one, 0, 1)), '| Small |      4 |\n| :---- | -----: |\n| Boat  | People |');
  assert.equal(after(LINED, (one) => addColumn(one, 1)), '| Boat  |     | People |\n| :---- | --- | -----: |\n| Small |     |      4 |');
  assert.equal(after(LINED, (one) => addColumn(one, 2)), '| Boat  | People |     |\n| :---- | -----: | --- |\n| Small |      4 |     |');
  assert.equal(after(LINED, (one) => removeColumn(one, 0)), '| People |\n| -----: |\n|      4 |');
  assert.equal(after(TIGHT, (one) => removeColumn(one, 1)), 'a\n-\nc');
  assert.equal(after(LINED, (one) => moveColumn(one, 0, 1)), '| People | Boat  |\n| -----: | :---- |\n|      4 | Small |');
  assert.equal(after(LINED, (one) => setAlign(one, 0, 'center')), '| Boat  | People |\n| :---: | -----: |\n| Small |      4 |');
  assert.equal(after(LINED, (one) => setAlign(one, 1, null)), '| Boat  | People |\n| :---- | ------ |\n| Small |      4 |');
});

test('cells from a spreadsheet make room for themselves', () => {
  assert.equal(after('| a |\n| - |\n| b |', (one) => fill(one, 1, 0, [['1', '2'], ['3', '4']])), '| a   |     |\n| --- | --- |\n| 1   | 2   |\n| 3   | 4   |');
  assert.equal(written([['a', 'b'], ['1', '']]), '| a   | b   |\n| --- | --- |\n| 1   |     |');
});
