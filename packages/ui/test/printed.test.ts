import assert from 'node:assert/strict';
import { test } from 'node:test';
import { inColors } from '../src/printed-colors.ts';

const shown = (text: string) => inColors(text).bits.map(({ text: some, ...look }) => [some, ...Object.entries(look).sort().flatMap(([name, value]) => (value ? [`${name} ${value}`] : []))].join('|'));

test('colors of a program become ours', () => {
  assert.deepEqual(shown('a \u001b[1;31mred\u001b[0m b'), ['a ', 'red|color red|strong true', ' b']);
  assert.deepEqual(shown('\u001b[92mok\u001b[39m \u001b[2mfaint\u001b[22m x'), ['ok|color green', ' ', 'faint|faint true', ' x']);
  // One of 256, and one by its parts. Their numbers are no colors by themselves.
  assert.deepEqual(shown('\u001b[38;5;31mx\u001b[48;2;31;32;33my'), ['x', 'y']);
  assert.deepEqual(shown('\u001b[mplain'), ['plain']);
});

test('a color goes on in the next piece', () => {
  const { look } = inColors('\u001b[34mblue');
  assert.equal(inColors('still', look).bits[0]?.color, 'blue');
});
