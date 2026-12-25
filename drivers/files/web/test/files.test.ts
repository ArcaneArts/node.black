import assert from 'node:assert/strict';
import { test } from 'node:test';
import { placeOf } from '../src/places.ts';
import { whatIs } from '../src/what.ts';

test('a name says what a file is, whatever its letters', () => {
  assert.deepEqual(['a.PNG', 'launch brief.md', 'x.tar.gz', 'Makefile', '.gitignore', 'notes', 'main.rs', 'png', 'song.flac', 'lease 2026.pdf', 'Offer.DOCX', 'costs.xlsx', 'letter.eml', 'index.html', 'default.nix'].map(whatIs), ['picture', 'page', 'reading', 'code', 'code', 'other', 'code', 'other', 'sound', 'pdf', 'reading', 'reading', 'reading', 'web', 'code']);
});

test('a place that another program wrote is left alone unless it makes sense', () => {
  assert.deepEqual(placeOf({ place: { x: 0.5, y: 1 } }), { x: 0.5, y: 1 });
  assert.deepEqual(placeOf({ place: { quote: 'about 140', line: 'x' } }), { quote: 'about 140', line: 'x' });
  for (const place of [null, 'here', { x: 3, y: 0 }, { x: 0.1 }, { page: 4 }, { x: Number.NaN, y: 0 }]) assert.equal(placeOf({ place }), null);
});
