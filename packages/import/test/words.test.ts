import assert from 'node:assert/strict';
import { test } from 'node:test';
import type { ImportPart } from '@node-black/client';
import { serviceIn, serviceOf } from '../src/known.ts';
import { chosen, howFar, listed } from '../src/words.ts';

const part = (id: string, closed = false): ImportPart => ({ id, name: id, kind: 'channel', closed, on: true, holds: [], done: 0, total: 5, made: null });

test('what a file is from, by its names', () => {
  assert.equal(serviceIn(['channels.json', 'users.json', 'general']), 'Slack');
  assert.equal(serviceIn(['dms.json', 'org_users.json']), 'Slack');
  assert.equal(serviceIn(['users.json', 'a.txt']), null);
  assert.equal(serviceIn([]), null);
});

test('what a file is from, by how it begins', () => {
  assert.equal(serviceOf('{"id":"1","name":"Boat show","labelNames":{}}'), 'Trello');
  assert.equal(serviceOf('{"name":"package"}'), null);
  assert.equal(serviceOf('["labelNames"]'), null);
  assert.equal(serviceOf(''), null);
});

test('counts in words', () => {
  assert.equal(listed([{ what: 'channels', count: 12 }, { what: 'messages', count: 4310 }, { what: 'people', count: 38 }]), '12 channels, 4,310 messages and 38 people');
  assert.equal(listed([{ what: 'cards', count: 8 }]), '8 cards');
  assert.equal(listed([]), '');
  assert.equal(howFar({ done: 1200, total: 4310, holds: [{ what: 'people', count: 38 }, { what: 'messages', count: 4310 }] }), '1,200 of 4,310 messages');
});

test('what is closed only comes along if somebody says so', () => {
  const parts = [part('a'), part('b'), part('secret', true)];
  assert.deepEqual(chosen(parts, new Set(), false).map((one) => one.id), ['a', 'b']);
  assert.deepEqual(chosen(parts, new Set(['a']), true).map((one) => one.id), ['b', 'secret']);
});
