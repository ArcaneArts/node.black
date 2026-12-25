import assert from 'node:assert/strict';
import { test } from 'node:test';
import { after, NOTHING_HELD, pressed, special, typed } from '../src/keys.ts';

const ctrl = { ...NOTHING_HELD, ctrl: 'once' } as const;
const alt = { ...NOTHING_HELD, alt: 'on' } as const;

test('control and alt count for the next key', () => {
  assert.equal(typed('c', ctrl), '\u0003');
  assert.equal(typed('C', ctrl), '\u0003');
  assert.equal(typed('[', ctrl), '\u001b');
  assert.equal(typed(' ', ctrl), '\u0000');
  assert.equal(typed('é', ctrl), 'é');
  assert.equal(typed('b', alt), '\u001bb');
  assert.equal(typed('c', { ctrl: 'once', alt: 'once' }), '\u001b\u0003');
  // A keyboard that suggests words sends one in one piece.
  assert.equal(typed('commit', ctrl), 'commit');
  assert.deepEqual(after({ ctrl: 'once', alt: 'on' }), { ctrl: 'no', alt: 'on' });
  assert.deepEqual([pressed('no'), pressed('once'), pressed('on')], ['once', 'on', 'no']);
});

test('special keys are what programs expect', () => {
  assert.equal(special('Up', NOTHING_HELD, false), '\u001b[A');
  assert.equal(special('Up', NOTHING_HELD, true), '\u001bOA');
  assert.equal(special('Left', ctrl, true), '\u001b[1;5D');
  assert.equal(special('PageUp', NOTHING_HELD, true), '\u001b[5~');
  assert.equal(special('Tab', alt, false), '\u001b[Z');
});
