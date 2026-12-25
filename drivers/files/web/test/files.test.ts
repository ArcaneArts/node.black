import assert from 'node:assert/strict';
import { test } from 'node:test';
import { placeOf } from '../src/places.ts';
import { columnsIn, columnsOf, HIGH, lettersOf, rowsIn, scrollFor, sheetOf } from '../src/sheet.ts';
import { smallOf, whatIs, writtenAs } from '../src/what.ts';

test('a name says what a file is, whatever its letters', () => {
  assert.deepEqual(['a.PNG', 'launch brief.md', 'x.tar.gz', 'Makefile', '.gitignore', 'notes', 'main.rs', 'png', 'song.flac', 'lease 2026.pdf', 'Offer.DOCX', 'costs.xlsx', 'letter.eml', 'index.html', 'default.nix', 'Inter.woff2', 'sails.zip', 'note.rtf'].map(whatIs), ['picture', 'page', 'archive', 'code', 'code', 'other', 'code', 'other', 'sound', 'pdf', 'reading', 'grid', 'reading', 'web', 'code', 'font', 'archive', 'reading']);
  assert.deepEqual(['a.csv', 'a.HTML', 'tides.ipynb', 'costs.xlsx', 'csv'].map(writtenAs), ['plain', 'code', 'code', undefined, undefined]);
});

test('a list asks for small pictures, and only where there are any', () => {
  const asked = (name: string, rev: number | null = 3) => smallOf({ name, rev }, ({ below = 'all of it' } = {}) => below);
  assert.deepEqual(['a.JPG', 'b.png', 'map.svg', 'c.avif', 'from a phone.heic', 'plan.md', 'png'].map(asked), ['small.jpg', 'small.jpg', 'all of it', 'all of it', undefined, undefined, undefined]);
  // In a repository, which has no small copies.
  assert.deepEqual([asked('a.png', null), asked('a.heic', null)], ['all of it', undefined]);
});

test('a column is named like in every other program, and is as wide as it needs', () => {
  assert.deepEqual([0, 25, 26, 51, 52, 701, 702].map(lettersOf), ['A', 'Z', 'AA', 'AZ', 'BA', 'ZZ', 'AAA']);
  const sheet = sheetOf(JSON.stringify({ sheets: [], head: true, columns: 3, total: 3, cut: false, rows: [['Boat', 'Price', 'Note'], ['Tern', '€ 1,204.50', 'x'.repeat(900)], ['Gull', '(12)']] }));
  const columns = columnsOf(sheet!);
  assert.deepEqual(columns.map((one) => [one.name, one.numbers]), [['Boat', false], ['Price', true], ['Note', false]]);
  assert.deepEqual(columns.map((one) => one.width), [64, 111, 340]);
  assert.deepEqual([columnsIn(columns, 0, 100), columnsIn(columns, 70, 100), columnsIn(columns, 9000, 90)], [[0, 2], [1, 2], [0, 0]]);
  assert.equal(sheetOf('no table'), undefined);
});

test('both ends of a table can be reached, however long it is', () => {
  for (const count of [3, 1000, 5_000_000]) {
    const { height } = rowsIn(count, 0, 600);
    const start = rowsIn(count, 0, 600);
    const end = rowsIn(count, Math.max(0, height - 600), 600);
    assert.deepEqual([start.first, start.top, end.end], [0, 0, count]);
    // The last row ends where the height ends.
    assert.ok(Math.abs(end.top + (end.end - end.first) * HIGH - height) < 1, `${count}`);
    // Going to a row brings it into view, and one in view moves nothing.
    for (const row of [0, Math.floor(count / 2), count - 1]) {
      const at = scrollFor(count, row, 0, 600);
      const seen = rowsIn(count, at, 600);
      assert.ok(seen.first <= row && row < seen.end, `${row} of ${count}`);
      assert.ok(Math.abs(scrollFor(count, row, at, 600) - at) < 1);
    }
  }
});

test('a list asks for small pictures, and only where there are any', () => {
  const asked = (name: string, rev: number | null = 3) => smallOf({ name, rev }, ({ below = 'all of it' } = {}) => below);
  assert.deepEqual(['a.JPG', 'b.png', 'map.svg', 'c.avif', 'from a phone.heic', 'plan.md', 'png'].map(asked), ['small.jpg', 'small.jpg', 'all of it', 'all of it', undefined, undefined, undefined]);
  // In a repository, which has no small copies.
  assert.deepEqual([asked('a.png', null), asked('a.heic', null)], ['all of it', undefined]);
});

test('a place that another program wrote is left alone unless it makes sense', () => {
  assert.deepEqual(placeOf({ place: { x: 0.5, y: 1 } }), { x: 0.5, y: 1 });
  assert.deepEqual(placeOf({ place: { quote: 'about 140', line: 'x' } }), { quote: 'about 140', line: 'x' });
  for (const place of [null, 'here', { x: 3, y: 0 }, { x: 0.1 }, { page: 4 }, { x: Number.NaN, y: 0 }]) assert.equal(placeOf({ place }), null);
});
