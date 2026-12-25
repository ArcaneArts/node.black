import assert from 'node:assert/strict';
import { test } from 'node:test';
import { homeOf, postOf } from '../src/post.ts';

const file = (method: string, uid: string) => `BEGIN:VCALENDAR\r\nVERSION:2.0\r\n${method}BEGIN:VEVENT\r\nUID:${uid}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n`;

test('what a file from a notice is about', () => {
  assert.deepEqual(postOf(file('METHOD:REQUEST\r\n', 'e1.k29x@nbk')), { method: 'REQUEST', uid: 'e1.k29x@nbk' });
  assert.deepEqual(postOf(file('METHOD:REPLY\r\n', 'a-very-long-name-that-has-to-be-folded\r\n -over.k29x@nbk')), { method: 'REPLY', uid: 'a-very-long-name-that-has-to-be-folded-over.k29x@nbk' });
  assert.equal(postOf(file('', 'e1.k29x@nbk')), null, 'a calendar, and no invitation');
  assert.equal(postOf('METHOD:REQUEST\nUID:e1\n'), null);
});

test('only an event of ours has a calendar here', () => {
  assert.deepEqual(homeOf('e1.k29x@nbk'), { event: 'e1', calendar: 'node:k29x' });
  assert.deepEqual(homeOf('e1_from_20261224.k29x@nbk'), { event: 'e1', calendar: 'node:k29x' });
  assert.equal(homeOf('1@harbor.example'), null);
});
