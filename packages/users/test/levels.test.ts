// The same rules as the core has, for what is inside of a place somebody was given.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { Level, Share } from '@node-black/client';
import { atMost, type Standing, standsAt, standsIn } from '../src/levels.ts';

const share = (level: Level, more: Partial<Share> = {}): Share => ({ level, only_here: false, until: null, ...more });
const folder = (id: string, limited = false) => ({ ref: `node:${id}` as const, holds_nodes: true, limited });
const file = (id: string) => ({ ref: `node:${id}` as const, holds_nodes: false, limited: false });
const around = (one: Share, name = 'projects'): Standing & { name: string } => ({ ...standsAt(one), name });
const says = ({ level, from }: Standing) => `${level ?? 'closed'} ${from === 'here' ? 'here' : `from ${from.name}`}`;
const NONE = new Map<string, Share>();

test('what is in a place goes with it, and says where it comes from', () => {
  const a = standsIn(folder('a'), around(share('write')), NONE);
  assert.equal(says(a), 'write from projects');
  // However deep, it is the name of the place that was given.
  assert.equal(says(standsIn(file('b'), { ...a, name: 'a' }, NONE)), 'write from projects');
});

test('more that was given further in counts, and less does not take anything away', () => {
  const given = new Map([['node:more', share('admin')], ['node:less', share('read')]]);
  assert.equal(says(standsIn(folder('more'), around(share('write')), given)), 'admin here');
  assert.equal(says(standsIn(folder('less'), around(share('write')), given)), 'write from projects');
});

test('a folder with a list of its own lets only Admins in from above', () => {
  assert.equal(says(standsIn(folder('legal', true), around(share('write')), NONE)), 'closed from projects');
  assert.equal(says(standsIn(folder('legal', true), around(share('admin')), NONE)), 'admin from projects');
  assert.equal(says(standsIn(folder('legal', true), around(share('write')), new Map([['node:legal', share('read')]]))), 'read here');
  // Nothing comes through what is closed.
  const closed = standsIn(folder('legal', true), around(share('write')), NONE);
  assert.equal(says(standsIn(folder('deeper'), { ...closed, name: 'legal' }, NONE)), 'closed from projects');
});

test('only this folder means what is straight in it, and no folder', () => {
  const only = around(share('read', { only_here: true }));
  assert.equal(says(standsIn(file('plan'), only, NONE)), 'read from projects');
  assert.equal(says(standsIn(folder('invoices'), only, NONE)), 'closed from projects');
});

test('it ends in the folders in it as well, when it ends', () => {
  assert.equal(standsIn(file('plan'), around(share('read', { until: 5 })), NONE).until, 5);
  assert.equal(standsIn(folder('legal', true), around(share('read', { until: 5 })), NONE).until, null);
});

test('an AI on an account has at most what that has, and never Admin', () => {
  assert.deepEqual([atMost('admin', { level: 'write' }), atMost('admin', { level: 'admin' }), atMost('write', { level: 'read' }), atMost('read', { level: 'write' }), atMost(null, { level: 'write' }), atMost('admin', undefined)], ['write', 'write', 'read', 'read', null, 'admin']);
});
